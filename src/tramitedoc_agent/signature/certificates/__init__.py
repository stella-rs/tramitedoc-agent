"""Platform-dispatch for certificate listing and signing.

Mirrors Go's internal/signature/certificates/certificates.go.
"""
from __future__ import annotations

import platform
from cryptography import x509

from ...models import Certificate
from ...logger import get_logger

log = get_logger()

_OS = platform.system()


def list_certificates(can: str = "", tsl_url: str = "") -> list[Certificate]:
    if _OS == "Windows":
        from .windows import list_certificates_windows
        return list_certificates_windows(can, tsl_url=tsl_url)

    results: list[Certificate] = []

    # DNIe: best-effort — no lector/tarjeta conectada es un caso normal (no
    # un error), especialmente en macOS donde el Keychain es una fuente
    # alternativa de identidades de firma.
    try:
        from .unix import list_certificates_unix
        results.extend(list_certificates_unix(can))
    except Exception as e:
        log.info(f"DNIe no disponible ({e}); se continúa con otras fuentes")

    if _OS == "Darwin":
        from .macos import list_certificates_macos
        results.extend(list_certificates_macos(can))

    return results


def get_certificate_by_id(cert_id: str) -> x509.Certificate:
    if _OS == "Windows":
        from .windows import get_certificate_by_id_windows
        return get_certificate_by_id_windows(cert_id)
    if _OS == "Darwin":
        from .macos import is_keychain_cert_id
        if is_keychain_cert_id(cert_id):
            from .macos import get_certificate_by_id_macos
            return get_certificate_by_id_macos(cert_id)

    from .unix import get_public_certificate_native_unix
    return get_public_certificate_native_unix(cert_id)


def sign_hash_native(pin: str, digest: bytes, cert_id: str) -> bytes:
    if _OS == "Windows":
        from .windows import sign_hash_cng
        return sign_hash_cng(pin, digest, cert_id)
    else:
        from ..dnie.signer import sign_hash_native as dnie_sign
        return dnie_sign(pin, digest)
