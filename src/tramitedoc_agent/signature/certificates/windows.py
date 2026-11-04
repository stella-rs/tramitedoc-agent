"""Windows Certificate Store (MY store) listing and CNG/CAPI signing.

Mirrors Go's internal/signature/certificates/windows.go.
Only runs on Windows; importing on other OSes raises ImportError for ctypes.WinDLL.
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes
import os
import platform
import threading
import time
from datetime import datetime, timezone
from typing import TYPE_CHECKING

from cryptography import x509 as cx509
from cryptography.hazmat.primitives.asymmetric import rsa

from ...models import Certificate
from ...logger import get_logger
from ..derutil import extract_dni_from_cn, extract_dni_from_raw, extract_dni_from_serial
from .common import is_signature_cert as _is_signature_cert

if TYPE_CHECKING:
    pass

log = get_logger()

# ---------------------------------------------------------------------------
# Windows API constants
# ---------------------------------------------------------------------------
CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG = 0x00010000
CRYPT_ACQUIRE_SILENT_FLAG = 0x00000040
NCRYPT_PAD_PKCS1_FLAG = 0x00000002
CERT_NCRYPT_KEY_SPEC = 0xFFFFFFFF
AT_KEYEXCHANGE = 1
AT_SIGNATURE = 2
HP_HASHVAL = 2
PP_SIGNATURE_PIN = 33
PP_KEYEXCHANGE_PIN = 32


class _CERT_CONTEXT(ctypes.Structure):
    _fields_ = [
        ("dwCertEncodingType", ctypes.wintypes.DWORD),
        ("pbCertEncoded", ctypes.POINTER(ctypes.c_ubyte)),
        ("cbCertEncoded", ctypes.wintypes.DWORD),
        ("pCertInfo", ctypes.c_void_p),
        ("hCertStore", ctypes.c_void_p),
    ]


def _load_libs():
    crypt32 = ctypes.WinDLL("crypt32.dll")
    ncrypt = ctypes.WinDLL("ncrypt.dll")
    advapi32 = ctypes.WinDLL("advapi32.dll")

    # crypt32.dll
    crypt32.CertOpenSystemStoreW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p]
    crypt32.CertOpenSystemStoreW.restype = ctypes.c_void_p
    crypt32.CertEnumCertificatesInStore.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    crypt32.CertEnumCertificatesInStore.restype = ctypes.c_void_p
    crypt32.CertCloseStore.argtypes = [ctypes.c_void_p, ctypes.wintypes.DWORD]
    crypt32.CertCloseStore.restype = ctypes.wintypes.BOOL
    crypt32.CryptAcquireCertificatePrivateKey.argtypes = [
        ctypes.c_void_p, ctypes.wintypes.DWORD, ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.wintypes.DWORD),
        ctypes.POINTER(ctypes.wintypes.BOOL)
    ]
    crypt32.CryptAcquireCertificatePrivateKey.restype = ctypes.wintypes.BOOL

    # ncrypt.dll
    ncrypt.NCryptFreeObject.argtypes = [ctypes.c_void_p]
    ncrypt.NCryptFreeObject.restype = ctypes.wintypes.DWORD
    ncrypt.NCryptSetProperty.argtypes = [
        ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_void_p,
        ctypes.wintypes.DWORD, ctypes.wintypes.DWORD
    ]
    ncrypt.NCryptSetProperty.restype = ctypes.wintypes.DWORD
    ncrypt.NCryptSignHash.argtypes = [
        ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.wintypes.DWORD,
        ctypes.c_void_p, ctypes.wintypes.DWORD, ctypes.POINTER(ctypes.wintypes.DWORD),
        ctypes.wintypes.DWORD
    ]
    ncrypt.NCryptSignHash.restype = ctypes.wintypes.DWORD

    # advapi32.dll
    advapi32.CryptReleaseContext.argtypes = [ctypes.c_void_p, ctypes.wintypes.DWORD]
    advapi32.CryptReleaseContext.restype = ctypes.wintypes.BOOL
    advapi32.CryptCreateHash.argtypes = [
        ctypes.c_void_p, ctypes.wintypes.UINT, ctypes.c_void_p,
        ctypes.wintypes.DWORD, ctypes.POINTER(ctypes.c_void_p)
    ]
    advapi32.CryptCreateHash.restype = ctypes.wintypes.BOOL
    advapi32.CryptSetHashParam.argtypes = [
        ctypes.c_void_p, ctypes.wintypes.DWORD, ctypes.c_void_p, ctypes.wintypes.DWORD
    ]
    advapi32.CryptSetHashParam.restype = ctypes.wintypes.BOOL
    advapi32.CryptSignHashW.argtypes = [
        ctypes.c_void_p, ctypes.wintypes.DWORD, ctypes.c_wchar_p,
        ctypes.wintypes.DWORD, ctypes.c_void_p, ctypes.POINTER(ctypes.wintypes.DWORD)
    ]
    advapi32.CryptSignHashW.restype = ctypes.wintypes.BOOL
    advapi32.CryptDestroyHash.argtypes = [ctypes.c_void_p]
    advapi32.CryptDestroyHash.restype = ctypes.wintypes.BOOL

    return crypt32, ncrypt, advapi32


def _open_my_store(crypt32):
    handle = crypt32.CertOpenSystemStoreW(None, "MY")
    if not handle:
        raise RuntimeError("No se pudo abrir el almacén de certificados MY")
    return handle


def _iter_store(crypt32, store_handle):
    """Yield (der_bytes, cert_context_ptr) for every cert in store."""
    prev = None
    while True:
        ctx_ptr = crypt32.CertEnumCertificatesInStore(store_handle, prev)
        if not ctx_ptr:
            break
        
        # Use a local copy for safety
        ctx = ctypes.cast(ctx_ptr, ctypes.POINTER(_CERT_CONTEXT)).contents
        
        # Safely copy the encoded certificate bytes
        if ctx.pbCertEncoded and ctx.cbCertEncoded > 0:
            der = ctypes.string_at(ctx.pbCertEncoded, ctx.cbCertEncoded)
            yield der, ctx_ptr
        
        prev = ctx_ptr


def _extract_dni(cert: cx509.Certificate, der: bytes) -> str:
    try:
        sn = cert.subject.get_attributes_for_oid(cx509.NameOID.SERIAL_NUMBER)[0].value
        dni = extract_dni_from_serial(sn)
        if dni:
            return dni
    except (IndexError, Exception):
        pass
    try:
        cn = cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value
        dni = extract_dni_from_cn(cn)
        if dni:
            return dni
    except (IndexError, Exception):
        pass
    return extract_dni_from_raw(der)


def _cert_to_model(cert: cx509.Certificate, der: bytes) -> Certificate:
    now = datetime.now(tz=timezone.utc)
    dni = _extract_dni(cert, der)
    try:
        cn = cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value
    except (IndexError, Exception):
        cn = cert.subject.rfc4514_string()
    serial_hex = format(cert.serial_number, "x")
    cert_id = f"{dni}-{serial_hex}" if dni else serial_hex

    nb = cert.not_valid_before_utc
    na = cert.not_valid_after_utc

    return Certificate(
        id=cert_id,
        subject=cert.subject.rfc4514_string(),
        issuer=cert.issuer.rfc4514_string(),
        serial_number=serial_hex,
        not_before=nb,
        not_after=na,
        common_name=cn,
        is_valid=nb <= now <= na,
        source="windows-capi-my-store",
        dni=dni,
    )


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------

def list_certificates_windows(can: str = "", tsl_url: str = "") -> list[Certificate]:
    from ..tsl import is_issued_by_trusted_ca

    log.info("Leyendo certificados del almacén Windows (MY store)...")
    crypt32, _, _ = _load_libs()
    store = _open_my_store(crypt32)

    # Pass 1: collect all parseable certs before closing the store
    store_certs: list[tuple[cx509.Certificate, bytes]] = []
    try:
        for der, _ in _iter_store(crypt32, store):
            try:
                store_certs.append((cx509.load_der_x509_certificate(der), der))
            except Exception:
                continue
    finally:
        crypt32.CertCloseStore(store, 0)

    log.info(f"MY store: {len(store_certs)} certificados totales")

    # Pass 2: filter end-entity signing certs
    results: list[Certificate] = []
    tsl_skip = sig_skip = 0

    for cert, der in store_certs:
        if tsl_url and not is_issued_by_trusted_ca(cert, tsl_url):
            log.info(f"[TSL skip] Emisor no en TSL: {cert.issuer.rfc4514_string()}")
            tsl_skip += 1
            continue

        if not _is_signature_cert(cert):
            try:
                cn = cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value
            except Exception:
                cn = "<sin CN>"
            log.info(f"[SIG skip] no es cert de firma: {cn}")
            sig_skip += 1
            continue

        model = _cert_to_model(cert, der)
        if can and model.dni and model.dni.lower() != can.lower():
            continue
        results.append(model)
        log.info(f"Certificado encontrado: {model.common_name}")

    log.info(f"Filtrado: {tsl_skip} rechazados TSL, {sig_skip} rechazados tipo de firma")
    return results


def get_certificate_by_id_windows(cert_id: str) -> cx509.Certificate:
    crypt32, _, _ = _load_libs()
    store = _open_my_store(crypt32)
    try:
        for der, _ in _iter_store(crypt32, store):
            try:
                cert = cx509.load_der_x509_certificate(der)
                model = _cert_to_model(cert, der)
                if model.id == cert_id or model.serial_number == cert_id or model.common_name == cert_id:
                    return cert
            except Exception:
                continue
    finally:
        crypt32.CertCloseStore(store, 0)
    raise KeyError(f"Certificado no encontrado: {cert_id}")


# ---------------------------------------------------------------------------
# CNG/CAPI signing
# ---------------------------------------------------------------------------

def _visible_top_level_hwnds(user32) -> set:
    hwnds: set = set()
    WNDENUMPROC = ctypes.WINFUNCTYPE(
        ctypes.wintypes.BOOL, ctypes.wintypes.HWND, ctypes.wintypes.LPARAM
    )

    def _collect(hwnd, _lparam):
        if user32.IsWindowVisible(hwnd):
            hwnds.add(hwnd)
        return True

    user32.EnumWindows(WNDENUMPROC(_collect), 0)
    return hwnds


def _pump_foreground(stop_event: threading.Event, pid: int) -> None:
    """Background watcher that grants foreground rights to the PIN/credential
    dialog while a blocking Windows API call may be showing it.

    The smart-card/CSP PIN dialog is usually NOT owned by our own process —
    Windows hosts it in a separate broker/middleware process (confirmed by
    logs: a distinct pid shows up) — so filtering by our own PID never
    matches it. We diff against a snapshot of windows that existed before
    the operation started and react to anything new.

    IMPORTANT: we only touch each newly-seen window/process ONCE. Earlier
    versions of this repeatedly called ShowWindow/SetForegroundWindow/
    AttachThreadInput on it every poll tick, which fought with the dialog's
    own window setup (it was still being constructed — empty title on
    detection) and caused the sign to fail outright with NTE_PERM
    (0x80090010). Granting the *owning process* foreground rights via
    ``AllowSetForegroundWindow(target_pid)`` and nudging it once is much
    less invasive than us hijacking its window directly.
    """
    user32 = ctypes.windll.user32
    known_hwnds = _visible_top_level_hwnds(user32)
    handled_pids = {pid}

    WNDENUMPROC = ctypes.WINFUNCTYPE(
        ctypes.wintypes.BOOL, ctypes.wintypes.HWND, ctypes.wintypes.LPARAM
    )

    def _enum_proc(hwnd, _lparam):
        if not user32.IsWindowVisible(hwnd) or hwnd in known_hwnds:
            return True
        known_hwnds.add(hwnd)

        window_pid = ctypes.wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(window_pid))
        if window_pid.value in handled_pids:
            return True
        handled_pids.add(window_pid.value)

        try:
            user32.AllowSetForegroundWindow(window_pid.value)
        except Exception:
            pass
        try:
            # AllowSetForegroundWindow alone loses the race: the dialog
            # already tried (and failed) to activate itself before we grant
            # it permission. Simulating a real ALT keypress on our own
            # thread resets Windows' foreground-lock heuristic — a process
            # that just processed real input is allowed to call
            # SetForegroundWindow on *any* window, regardless of who owns
            # it or whether AllowSetForegroundWindow was ever called.
            VK_MENU = 0x12
            KEYEVENTF_KEYUP = 0x0002
            user32.keybd_event(VK_MENU, 0, 0, 0)
            user32.keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, 0)
            user32.SetForegroundWindow(hwnd)
            user32.BringWindowToTop(hwnd)
        except Exception:
            pass
        return True

    callback = WNDENUMPROC(_enum_proc)
    deadline = time.monotonic() + 20.0
    while not stop_event.is_set() and time.monotonic() < deadline:
        try:
            user32.AllowSetForegroundWindow(-1)  # ASFW_ANY
            user32.EnumWindows(callback, 0)
        except Exception:
            pass
        stop_event.wait(0.15)


def sign_hash_cng(pin: str, digest: bytes, cert_id: str) -> bytes:
    """Sign a pre-computed SHA-256 hash using Windows CNG or CAPI."""
    log.info(f"Windows: iniciando firma para certID: {cert_id}")
    crypt32, ncrypt, advapi32 = _load_libs()

    # El agente corre en segundo plano (Task Scheduler, sin ventana propia).
    # CryptAcquireCertificatePrivateKey / NCryptSignHash pueden mostrar el
    # diálogo nativo de PIN de forma síncrona en este mismo hilo, y Windows
    # por defecto no deja que esa ventana robe el foco: solo parpadea en la
    # barra de tareas. Este watcher corre en paralelo forzando el foco mientras
    # dure la operación.
    stop_event = threading.Event()
    watcher = threading.Thread(
        target=_pump_foreground, args=(stop_event, os.getpid()), daemon=True
    )
    watcher.start()

    try:
        return _sign_hash_cng_inner(crypt32, ncrypt, advapi32, pin, digest, cert_id)
    finally:
        stop_event.set()
        watcher.join(timeout=1.0)


def _sign_hash_cng_inner(crypt32, ncrypt, advapi32, pin: str, digest: bytes, cert_id: str) -> bytes:
    store = _open_my_store(crypt32)

    target_ctx = None
    try:
        for der, ctx_ptr in _iter_store(crypt32, store):
            try:
                cert = cx509.load_der_x509_certificate(der)
                model = _cert_to_model(cert, der)
                if model.id == cert_id or model.serial_number == cert_id or model.common_name == cert_id:
                    target_ctx = ctx_ptr
                    break
            except Exception:
                continue
    finally:
        if target_ctx is None:
            crypt32.CertCloseStore(store, 0)

    if target_ctx is None:
        raise RuntimeError(f"Certificado no encontrado para firmar: {cert_id}")

    key_handle = ctypes.c_void_p()
    key_spec = ctypes.wintypes.DWORD()
    caller_free = ctypes.wintypes.BOOL()
    acquired = False

    for flag in (
        0x00040000,
        CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG,
        CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG | CRYPT_ACQUIRE_SILENT_FLAG,
    ):
        ret = crypt32.CryptAcquireCertificatePrivateKey(
            target_ctx, flag, None,
            ctypes.byref(key_handle),
            ctypes.byref(key_spec),
            ctypes.byref(caller_free),
        )
        if ret:
            acquired = True
            log.info(f"Llave adquirida con flag=0x{flag:X} keySpec={key_spec.value}")
            break

    crypt32.CertCloseStore(store, 0)

    if not acquired:
        raise RuntimeError("No se pudo obtener la llave privada")

    try:
        if key_spec.value == CERT_NCRYPT_KEY_SPEC:
            return _sign_cng(ncrypt, key_handle, pin, digest)
        if key_spec.value in (AT_KEYEXCHANGE, AT_SIGNATURE):
            return _sign_capi(advapi32, key_handle, key_spec.value, pin, digest)
    finally:
        if caller_free.value:
            if key_spec.value == CERT_NCRYPT_KEY_SPEC:
                ncrypt.NCryptFreeObject(key_handle)
            else:
                advapi32.CryptReleaseContext(key_handle, 0)

    raise RuntimeError(f"keySpec no soportado: {key_spec.value}")


def _sign_cng(ncrypt, key_handle, pin: str, digest: bytes) -> bytes:
    log.info("Utilizando motor CNG...")
    if pin:
        pin_buf = ctypes.create_unicode_buffer(pin)
        prop_name = ctypes.c_wchar_p("SmartCardPin")
        ncrypt.NCryptSetProperty(
            key_handle, prop_name, pin_buf,
            ctypes.sizeof(pin_buf), 0,
        )

    class _BCRYPT_PKCS1_PADDING_INFO(ctypes.Structure):
        _fields_ = [("pszAlgId", ctypes.c_wchar_p)]

    padding = _BCRYPT_PKCS1_PADDING_INFO(pszAlgId="SHA256")
    sig_buf = ctypes.create_string_buffer(512)
    sig_len = ctypes.wintypes.DWORD()

    ret = ncrypt.NCryptSignHash(
        key_handle,
        ctypes.byref(padding),
        digest, len(digest),
        sig_buf, ctypes.sizeof(sig_buf),
        ctypes.byref(sig_len),
        NCRYPT_PAD_PKCS1_FLAG,
    )
    if ret != 0:
        raise RuntimeError(f"NCryptSignHash falló: 0x{ret:08X}")
    log.info(f"Firma CNG exitosa: {sig_len.value} bytes")
    return bytes(sig_buf.raw[: sig_len.value])


def _sign_capi(advapi32, key_handle, key_spec: int, pin: str, digest: bytes) -> bytes:
    log.info("Motor CAPI Legacy...")
    if pin:
        pin_bytes = pin.encode("ascii") + b"\x00"
        pin_param = PP_SIGNATURE_PIN if key_spec == AT_SIGNATURE else PP_KEYEXCHANGE_PIN
        advapi32.CryptSetProvParam(key_handle, pin_param, pin_bytes, 0)

    h_hash = ctypes.c_void_p()
    for alg in (0x0000800C, 0x00008004, 0x00008008):  # SHA256, SHA1, MD5
        if advapi32.CryptCreateHash(key_handle, alg, None, 0, ctypes.byref(h_hash)):
            log.info(f"CryptCreateHash OK con alg=0x{alg:X}")
            break

    if not h_hash.value:
        raise RuntimeError("Ningún algoritmo CAPI soportado por este proveedor")

    try:
        hash_buf = (ctypes.c_ubyte * len(digest))(*digest)
        if not advapi32.CryptSetHashParam(h_hash, HP_HASHVAL, hash_buf, 0):
            raise RuntimeError("CryptSetHashParam falló")

        sig_len = ctypes.wintypes.DWORD()
        advapi32.CryptSignHashW(h_hash, key_spec, None, 0, None, ctypes.byref(sig_len))
        sig_buf = ctypes.create_string_buffer(sig_len.value)
        if not advapi32.CryptSignHashW(h_hash, key_spec, None, 0, sig_buf, ctypes.byref(sig_len)):
            raise RuntimeError("CryptSignHash falló")

        log.info(f"Firma CAPI exitosa: {sig_len.value} bytes")
        return bytes(sig_buf.raw[: sig_len.value])
    finally:
        advapi32.CryptDestroyHash(h_hash)
