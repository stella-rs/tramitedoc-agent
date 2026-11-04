"""PDF signing with pyHanko.

Mirrors Go's internal/signature/pdf/sign.go.

Flow:
1. Get cert from native store / DNIe
2. Calculate stamp bounds
3. Build a vector TextStampStyle (embedded TTF → crisp text at any zoom/DPI)
4. For each page: sign incrementally with the stamp as signature appearance
"""
from __future__ import annotations

import hashlib
import io
import os
import platform
from datetime import datetime, timezone

from pyhanko.pdf_utils.incremental_writer import IncrementalPdfFileWriter
from pyhanko.pdf_utils.reader import PdfFileReader
from pyhanko.sign import fields as pdf_fields
from pyhanko.sign import signers
from pyhanko.sign.fields import SigFieldSpec, SigSeedSubFilter
from pyhanko.sign.signers.pdf_signer import PdfSignatureMetadata, PdfSigner
from pyhanko.sign.timestamps import HTTPTimeStamper
from pyhanko.stamp import TextStampStyle
from pyhanko_certvalidator import ValidationContext
from pyhanko_certvalidator.registry import SimpleCertificateStore
from asn1crypto import x509 as asn1_x509

from ..config import CONTACT_EMAIL, DEFAULT_LOCATION
from ..models import SignRequest
from ..logger import get_logger

# pyHanko raises "Failed to parse XMP XML" when a PDF has malformed XMP metadata.
# Monkey-patch MetadataStream.xmp to return an empty list instead of crashing.
def _patch_xmp_parser() -> None:
    try:
        from pyhanko.pdf_utils.metadata import xmp_xml
        from io import BytesIO
        _orig_xmp = xmp_xml.MetadataStream.xmp.fget  # type: ignore[attr-defined]

        def _safe_xmp(self):
            try:
                return _orig_xmp(self)
            except Exception:
                self._xmp = []
                return self._xmp

        xmp_xml.MetadataStream.xmp = property(_safe_xmp)  # type: ignore[assignment]
    except Exception:
        pass

_patch_xmp_parser()
from .derutil import extract_dni_from_cn
from .stamper.models import StampData, StampBounds
from .stamper.pages import resolve_pages
from .stamper.renderer import render_stamp_png
from .stamper.injector import calculate_bounds, get_page_count
from .stamper.vector_stamp import build_vector_stamp_style

log = get_logger()

_OS = platform.system()


# ---------------------------------------------------------------------------
# Platform-specific signer backends
# ---------------------------------------------------------------------------

class _WindowsSigner(signers.Signer):
    """pyHanko Signer that delegates to Windows CNG/CAPI."""

    def __init__(self, cert_der: bytes, cert_id: str, pin: str) -> None:
        self._cert_der = cert_der
        self._cert_id = cert_id
        self._pin = pin
        signing_cert = asn1_x509.Certificate.load(cert_der)
        super().__init__(
            signing_cert=signing_cert,
            cert_registry=SimpleCertificateStore()
        )

    async def async_sign_raw(
        self, data: bytes, digest_algorithm: str, dry_run: bool = False
    ) -> bytes:
        if dry_run:
            return bytes(512)
        from .certificates.windows import sign_hash_cng
        algo = digest_algorithm.lower().replace("-", "")
        digest = hashlib.new(algo, data).digest()
        return sign_hash_cng(self._pin, digest, self._cert_id)


class _DnieSigner(signers.Signer):
    """pyHanko Signer that delegates to DNIe smartcard (Unix/macOS)."""

    def __init__(self, cert_der: bytes, pin: str) -> None:
        self._cert_der = cert_der
        self._pin = pin
        signing_cert = asn1_x509.Certificate.load(cert_der)
        super().__init__(
            signing_cert=signing_cert,
            cert_registry=SimpleCertificateStore()
        )

    async def async_sign_raw(
        self, data: bytes, digest_algorithm: str, dry_run: bool = False
    ) -> bytes:
        if dry_run:
            return bytes(512)
        from .dnie.signer import sign_hash_native
        algo = digest_algorithm.lower().replace("-", "")
        digest = hashlib.new(algo, data).digest()
        return sign_hash_native(self._pin, digest)


class _MacKeychainSigner(signers.Signer):
    """pyHanko Signer that delegates to a macOS Keychain identity (Security.framework).

    Unlike DNIe, macOS handles authorization itself (its own native prompt —
    login password or Touch ID), so there's no PIN to pass through here.
    """

    def __init__(self, cert_der: bytes, cert_id: str) -> None:
        self._cert_id = cert_id
        signing_cert = asn1_x509.Certificate.load(cert_der)
        super().__init__(
            signing_cert=signing_cert,
            cert_registry=SimpleCertificateStore()
        )

    async def async_sign_raw(
        self, data: bytes, digest_algorithm: str, dry_run: bool = False
    ) -> bytes:
        if dry_run:
            return bytes(512)
        from .certificates.macos import sign_message_keychain
        return sign_message_keychain(data, digest_algorithm, self._cert_id)


class _PfxSigner(signers.Signer):
    """pyHanko Signer backed by an in-memory private key loaded from a .pfx file."""

    def __init__(self, private_key, cert_der: bytes) -> None:
        self._private_key = private_key
        signing_cert = asn1_x509.Certificate.load(cert_der)
        super().__init__(
            signing_cert=signing_cert,
            cert_registry=SimpleCertificateStore(),
        )

    async def async_sign_raw(
        self, data: bytes, digest_algorithm: str, dry_run: bool = False
    ) -> bytes:
        if dry_run:
            return bytes(512)
        return _sign_with_private_key(self._private_key, data, digest_algorithm)


def _sign_with_private_key(private_key, data: bytes, digest_algorithm: str) -> bytes:
    from cryptography.hazmat.primitives.asymmetric import padding as asym_padding
    from cryptography.hazmat.primitives import hashes as crypto_hashes
    from cryptography.hazmat.primitives.asymmetric.rsa import RSAPrivateKey
    from cryptography.hazmat.primitives.asymmetric.ec import EllipticCurvePrivateKey, ECDSA

    algo_name = digest_algorithm.upper().replace("-", "")
    hash_cls = getattr(crypto_hashes, algo_name, None) or crypto_hashes.SHA256
    hash_algo = hash_cls()

    if isinstance(private_key, RSAPrivateKey):
        return private_key.sign(data, asym_padding.PKCS1v15(), hash_algo)
    elif isinstance(private_key, EllipticCurvePrivateKey):
        return private_key.sign(data, ECDSA(hash_algo))
    else:
        raise RuntimeError(f"Tipo de clave no soportado: {type(private_key).__name__}")


def _download_and_load_pfx(pfx_url: str, pfx_password: str):
    """Download .pfx from URL and load it. Returns (private_key, cert) from cryptography.x509."""
    import urllib.parse
    import urllib.request
    from cryptography.hazmat.primitives.serialization import pkcs12

    from ..net import urlopen as https_urlopen

    parsed = urllib.parse.urlparse(pfx_url)
    if parsed.scheme not in ("http", "https"):
        raise ValueError(f"Esquema de URL no permitido para PFX: {parsed.scheme!r}")

    log.info(f"Descargando PFX desde: {pfx_url}")
    req_obj = urllib.request.Request(pfx_url, headers={"User-Agent": "tramitedoc-agent/1.0"})
    with https_urlopen(req_obj, timeout=60) as resp:
        pfx_bytes = resp.read()
    log.info(f"PFX descargado: {len(pfx_bytes)} bytes")

    password = pfx_password.encode("utf-8") if pfx_password else None
    try:
        private_key, cert, _chain = pkcs12.load_key_and_certificates(pfx_bytes, password)
    except Exception as e:
        raise RuntimeError(f"No se pudo cargar el PFX (contraseña incorrecta?): {e}") from e

    if cert is None:
        raise RuntimeError("El PFX no contiene certificado")
    if private_key is None:
        raise RuntimeError("El PFX no contiene clave privada")

    return private_key, cert


def get_pfx_certificate(pfx_url: str, pfx_password: str):
    """Download .pfx from URL and return only its public certificate (no private key exposure)."""
    _private_key, cert = _download_and_load_pfx(pfx_url, pfx_password)
    return cert


def _build_pfx_signer(pfx_url: str, pfx_password: str) -> tuple[signers.Signer, bytes]:
    """Download .pfx from URL, load it, return (signer, cert_der)."""
    from cryptography.hazmat.primitives.serialization import Encoding

    private_key, cert = _download_and_load_pfx(pfx_url, pfx_password)
    cert_der = cert.public_bytes(Encoding.DER)
    return _PfxSigner(private_key, cert_der), cert_der


# ---------------------------------------------------------------------------
# Cert DER retrieval
# ---------------------------------------------------------------------------

def _get_cert_der(cert_id: str) -> bytes:
    from cryptography.hazmat.primitives.serialization import Encoding

    if _OS == "Windows":
        from .certificates.windows import get_certificate_by_id_windows
        cert = get_certificate_by_id_windows(cert_id)
        return cert.public_bytes(Encoding.DER)

    if _OS == "Darwin":
        from .certificates.macos import is_keychain_cert_id
        if is_keychain_cert_id(cert_id):
            from .certificates.macos import get_certificate_by_id_macos
            cert = get_certificate_by_id_macos(cert_id)
            return cert.public_bytes(Encoding.DER)

    from .certificates.unix import get_public_certificate_native_unix
    cert = get_public_certificate_native_unix(cert_id)
    return cert.public_bytes(Encoding.DER)


def _build_signer(cert_der: bytes, req: SignRequest) -> signers.Signer:
    if _OS == "Windows":
        return _WindowsSigner(cert_der, req.certificate_id, req.pin)
    if _OS == "Darwin":
        from .certificates.macos import is_keychain_cert_id
        if is_keychain_cert_id(req.certificate_id):
            return _MacKeychainSigner(cert_der, req.certificate_id)
    return _DnieSigner(cert_der, req.pin)


def _provider_label(req: SignRequest) -> str:
    """Etiqueta del backend criptográfico usado, para el campo de Ubicación
    (ver _build_audit_location) — mismo dispatch que _build_signer/_get_cert_der."""
    if req.pfx_url:
        return "PKCS12"
    if _OS == "Windows":
        return "MSCAPI"
    if _OS == "Darwin":
        from .certificates.macos import is_keychain_cert_id
        if is_keychain_cert_id(req.certificate_id):
            return "macOS Keychain"
    return "PC/SC"


def _build_audit_location(req: SignRequest) -> str:
    """Ubicación PAdES con trazabilidad técnica del entorno de firma, en el
    mismo formato que usa FirmaONPE:
        "<Producto> <versión>, <proveedor>, <SO>, <usuario>, <ip>, <hostname> | <cliente>"

    No confundir con `req.lugar`: ese sigue siendo el texto de lugar visible
    en el sello estampado sobre la página (StampData.lugar), un campo
    completamente aparte de esta propiedad PAdES invisible.
    """
    import getpass
    import socket

    from .._version import VERSION
    from ..handlers.machine import _local_ip

    os_name = {"Windows": "Windows", "Darwin": "macOS", "Linux": "Linux"}.get(_OS, _OS)
    try:
        username = getpass.getuser()
    except Exception:
        username = ""
    try:
        hostname = socket.gethostname()
    except Exception:
        hostname = ""
    try:
        ip_address = _local_ip()
    except Exception:
        ip_address = ""

    parts = [
        f"Firma GRA {VERSION}",
        _provider_label(req),
        os_name,
        username,
        ip_address,
        hostname,
    ]
    base = ", ".join(p for p in parts if p)

    client_name = req.client_name or "SGD Web"
    client = f"{client_name} {req.client_version}".strip() if req.client_version else client_name
    return f"{base} | {client}"


# ---------------------------------------------------------------------------
# Logo download
# ---------------------------------------------------------------------------

def _download_logo_if_needed(logo_url: str, logo_path: str, temp_dir: str) -> str:
    """Download logo from URL to temp_dir if logo_path is not usable. Returns resolved path."""
    if logo_path and os.path.exists(logo_path):
        return logo_path
    if logo_url:
        import urllib.request
        import urllib.parse
        from ..net import urlopen as https_urlopen
        parsed = urllib.parse.urlparse(logo_url)
        if parsed.scheme not in ("http", "https"):
            raise ValueError(f"Esquema de URL no permitido para logo: {parsed.scheme!r}")
        ext = os.path.splitext(parsed.path)[1] or ".png"
        dest = os.path.join(temp_dir, f"logo{ext}")
        req_obj = urllib.request.Request(logo_url, headers={"User-Agent": "tramitedoc-agent/1.0"})
        with https_urlopen(req_obj, timeout=30) as resp:
            with open(dest, "wb") as f:
                f.write(resp.read())
        log.info(f"Logo descargado desde URL: {logo_url} → {dest}")
        return dest
    return logo_path


# ---------------------------------------------------------------------------
# Common name extraction
# ---------------------------------------------------------------------------

def _cn_from_cert_der(cert_der: bytes) -> str:
    from cryptography import x509 as cx509
    cert = cx509.load_der_x509_certificate(cert_der)
    try:
        return cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value
    except (IndexError, Exception):
        return cert.subject.rfc4514_string()


# ---------------------------------------------------------------------------
# PNG fallback stamp style
# ---------------------------------------------------------------------------

def _build_stamp_style_png(stamp_png: bytes, rotate: int = 0) -> TextStampStyle:
    """Fallback: embed the pre-rendered PNG as the stamp background."""
    try:
        from PIL import Image as PilImage
        from pyhanko.pdf_utils.images import PdfImage

        pil_img = PilImage.open(io.BytesIO(stamp_png))
        if pil_img.mode != "RGBA":
            pil_img = pil_img.convert("RGBA")
        bg = PdfImage(pil_img)
        log.info(f"Stamp PNG de respaldo: {pil_img.size} {pil_img.mode}")
    except Exception as e:
        log.error(f"Error cargando PNG de respaldo: {e}")
        bg = None

    style = TextStampStyle(
        stamp_text="",
        background=bg,
        background_opacity=1.0,
        border_width=0,
    )
    from .stamper.vector_stamp import _apply_rotation
    return _apply_rotation(style, rotate)


def _get_existing_sig_fields(pdf_path: str) -> set[str]:
    """Return set of existing signature field names in the PDF."""
    try:
        with open(pdf_path, "rb") as f:
            reader = PdfFileReader(f, strict=False)
            root = reader.root
            sig_fields = set()
            if "/AcroForm" in root:
                acroform = root["/AcroForm"]
                if "/Fields" in acroform:
                    for ref in acroform["/Fields"]:
                        field = ref.get_object()
                        t = field.get("/T")
                        if t and field.get("/FT") == "/Sig":
                            sig_fields.add(t)
            return sig_fields
    except Exception as e:
        log.warning(f"No se pudieron detectar campos existentes ({e})")
        return set()


def _next_sig_name(prefix: str, existing: set[str]) -> str:
    """Return the first {prefix}N name not already in existing."""
    n = 1
    while True:
        name = f"{prefix}{n}"
        if name not in existing:
            return name
        n += 1


# ---------------------------------------------------------------------------
# Core signing function
# ---------------------------------------------------------------------------

async def sign_pdf_async(input_path: str, output_path: str, req: SignRequest) -> int:
    """Sign the PDF. Returns the number of pages stamped."""
    if req.pfx_url:
        signer, cert_der = _build_pfx_signer(req.pfx_url, req.pfx_password)
    else:
        cert_der = _get_cert_der(req.certificate_id)
        signer = _build_signer(cert_der, req)
    cn = _cn_from_cert_der(cert_der)

    total_pages = get_page_count(input_path)
    pages = resolve_pages(req.page_mode, req.pages, total_pages)
    log.info(f"Páginas a firmar: {pages}")

    existing_fields = _get_existing_sig_fields(input_path)
    log.info(f"Campos de firma existentes: {existing_fields}")
    if req.membrete_solo:
        prefix = "NumeracionDigital"
    elif req.visto_bueno:
        prefix = "VistoDigital"
    else:
        prefix = "FirmaDigital"

    from datetime import timedelta, timezone
    peru_tz = timezone(timedelta(hours=-5))

    temp_dir = os.path.dirname(input_path)
    logo_path = _download_logo_if_needed(req.logo_url, req.logo_path, temp_dir)

    stamp_data = StampData(
        nombre_completo=cn,
        dni=extract_dni_from_cn(cn),
        cargo=req.cargo,
        ruc=req.ruc,
        motivo=req.motivo or "Firma Digital",
        lugar=req.lugar or DEFAULT_LOCATION,
        fecha=datetime.now(tz=peru_tz),
        logo_path=logo_path,
        logo_url="",
        visto_bueno=req.visto_bueno,
        stamp_x=req.stamp_x,
        stamp_y=req.stamp_y,
        pages=pages,
        lugar_y_fecha=req.lugar_y_fecha,
        nombre_doc=req.nombre_doc,
        membrete_solo=req.membrete_solo,
        vb_orden=req.vb_orden,
    )

    bounds = calculate_bounds(input_path, stamp_data)

    try:
        stamp_style = build_vector_stamp_style(stamp_data, bounds)
        log.info("Usando stamp vectorial (texto nítido)")
    except Exception as e:
        log.warning(f"Stamp vectorial falló, usando PNG de respaldo: {e}")
        stamp_png = render_stamp_png(stamp_data, bounds)
        stamp_style = _build_stamp_style_png(stamp_png, bounds.rotate)

    used_names: set[str] = set()
    current_input = input_path

    for idx, page_num in enumerate(pages):
        is_last = idx == len(pages) - 1
        current_output = output_path if is_last else f"{output_path}.tmp{idx}"
        field_name = _next_sig_name(prefix, existing_fields | used_names)
        used_names.add(field_name)

        await _sign_single_page(
            current_input, current_output,
            req, signer, bounds, stamp_style, page_num, field_name,
        )

        if idx > 0:
            prev_tmp = f"{output_path}.tmp{idx - 1}"
            if os.path.exists(prev_tmp):
                os.remove(prev_tmp)

        current_input = current_output

    log.info(f"Documento firmado exitosamente: {output_path}")
    return len(pages)


async def _sign_single_page(
    input_path: str,
    output_path: str,
    req: SignRequest,
    signer: signers.Signer,
    bounds: StampBounds,
    stamp_style: TextStampStyle,
    page_num: int,
    field_name: str,
) -> None:
    location = _build_audit_location(req)
    motivo = req.motivo or "Firma Digital"

    box = (
        bounds.lower_left_x,
        bounds.lower_left_y,
        bounds.upper_right_x,
        bounds.upper_right_y,
    )

    with open(input_path, "rb") as inf:
        w = IncrementalPdfFileWriter(inf, strict=False)
        # pyHanko hereda por defecto el formato de xref de la revisión previa
        # (stream si el PDF base, p.ej. de ONLYOFFICE, ya lo usa). Firma ONPE
        # falla con "Document does not contain any pages" en documentos con
        # 2+ firmas nuestras encadenadas en formato xref-stream; forzar tabla
        # clásica (más compatible) en nuestras propias revisiones evita el
        # problema sin tocar el resto del documento.
        w.stream_xrefs = False

        sig_spec = SigFieldSpec(
            sig_field_name=field_name,
            on_page=page_num - 1,
            box=box,
        )
        pdf_fields.append_signature_field(w, sig_spec)

        timestamper = HTTPTimeStamper(req.tsa_url) if req.tsa_url else None
        # pyHanko exige un validation_context cuando embed_validation_info=True
        # (si no, PdfSigner lanza SigningError al firmar) — sin esto, con un
        # TSA configurado, la firma dejaria de generarse por completo en vez
        # de simplemente quedar en PAdES-BASELINE-B sin LTV.
        validation_context = ValidationContext(allow_fetching=True) if timestamper else None

        meta = PdfSignatureMetadata(
            field_name=field_name,
            reason=motivo,
            location=location,
            contact_info=CONTACT_EMAIL,
            subfilter=SigSeedSubFilter.PADES,
            embed_validation_info=bool(timestamper),
            validation_context=validation_context,
        )

        pdf_signer = PdfSigner(
            signature_meta=meta,
            signer=signer,
            stamp_style=stamp_style,
            new_field_spec=None,
            timestamper=timestamper,
        )

        with open(output_path, "wb") as outf:
            await pdf_signer.async_sign_pdf(w, output=outf)


# ---------------------------------------------------------------------------
# Membrete signing function
# ---------------------------------------------------------------------------

async def sign_membrete_pdf_async(
    input_path: str, output_path: str, req: SignRequest
) -> None:
    """Sign page 1 with a full-width membrete stamp (transparent background)."""
    from .stamper.membrete_stamp import build_membrete_stamp_style, calculate_membrete_bounds

    if req.pfx_url:
        signer, cert_der = _build_pfx_signer(req.pfx_url, req.pfx_password)
    else:
        cert_der = _get_cert_der(req.certificate_id)
        signer   = _build_signer(cert_der, req)
    cn = _cn_from_cert_der(cert_der)

    from datetime import timedelta, timezone
    peru_tz = timezone(timedelta(hours=-5))

    temp_dir = os.path.dirname(input_path)
    logo_path = _download_logo_if_needed(req.logo_url, req.logo_path, temp_dir)

    stamp_data = StampData(
        nombre_completo=cn,
        dni=extract_dni_from_cn(cn),
        cargo=req.cargo,
        ruc=req.ruc,
        motivo=req.motivo or "Firma Digital",
        lugar=req.lugar or DEFAULT_LOCATION,
        fecha=datetime.now(tz=peru_tz),
        logo_path=logo_path,
        logo_url="",
        visto_bueno=False,
        lugar_y_fecha=req.lugar_y_fecha,
        nombre_doc=req.nombre_doc,
    )

    bounds      = calculate_membrete_bounds(input_path)
    stamp_style = build_membrete_stamp_style(stamp_data)

    existing_fields = _get_existing_sig_fields(input_path)
    field_name = _next_sig_name("FirmaDigital", existing_fields)

    await _sign_single_page(
        input_path, output_path,
        req, signer, bounds, stamp_style, page_num=1, field_name=field_name,
    )
    log.info(f"Documento firmado con membrete: {output_path}")

