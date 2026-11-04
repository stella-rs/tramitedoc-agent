"""DNIe-based certificate listing and public key extraction for Unix/macOS.

Mirrors Go's internal/signature/certificates/list_unix.go + native_unix.go.
"""
from __future__ import annotations

import hashlib
from datetime import datetime, timezone

from cryptography import x509 as cx509

from ...models import Certificate
from ...logger import get_logger
from ..derutil import (
    extract_cn_from_asn1,
    extract_dni_from_cn,
    extract_dni_from_raw,
    clean_cn,
    trim_to_valid_der,
    unwrap_sequence,
    find_subject_public_key_info,
)
from ..dnie.connect import open_card
from ..dnie.version import detect_version, DnieVersion
from ..dnie.reader import read_cert_v1, read_cert_v2

log = get_logger()


def _parse_cert_bytes(data: bytes, source: str) -> list[Certificate]:
    # Intento 1: parseo estándar
    try:
        cert = cx509.load_der_x509_certificate(data)
        return [_cert_from_x509(cert, source)]
    except Exception:
        pass

    # Intento 2: recortar trailing bytes del APDU (ExtraData)
    trimmed = trim_to_valid_der(data)
    if trimmed != data:
        try:
            cert = cx509.load_der_x509_certificate(trimmed)
            return [_cert_from_x509(cert, source)]
        except Exception:
            pass

    # Intento 3: extracción manual de CN/DNI desde ASN.1 raw
    log.warning("x509 parse falló incluso tras recorte DER. Extracción manual...")
    return _extract_from_raw(data, source)


def _cert_from_x509(cert: cx509.Certificate, source: str) -> Certificate:
    now = datetime.now(tz=timezone.utc)
    try:
        cn = cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value
    except (IndexError, Exception):
        cn = cert.subject.rfc4514_string()
    dni = extract_dni_from_cn(cn)
    serial_hex = format(cert.serial_number, "x")
    nb = cert.not_valid_before_utc
    na = cert.not_valid_after_utc
    return Certificate(
        id=f"{dni}-{serial_hex}" if dni else serial_hex,
        subject=cert.subject.rfc4514_string(),
        issuer=cert.issuer.rfc4514_string(),
        serial_number=serial_hex,
        not_before=nb,
        not_after=na,
        common_name=cn,
        is_valid=nb <= now <= na,
        source=source,
        dni=dni,
    )


def _extract_from_raw(data: bytes, source: str) -> list[Certificate]:
    cn = extract_cn_from_asn1(data)
    dni = extract_dni_from_cn(cn) or extract_dni_from_raw(data)
    if not dni:
        raise RuntimeError("No se pudo extraer DNI del certificado RENIEC")
    display = clean_cn(cn)
    now = datetime.now(tz=timezone.utc)
    return [Certificate(
        id=f"{dni}-native",
        subject=f"CN={display}, O=RENIEC, C=PE",
        issuer="RENIEC Entidad de Certificación",
        serial_number="N/A",
        not_before=datetime(now.year - 1, now.month, now.day, tzinfo=timezone.utc),
        not_after=datetime(now.year + 3, now.month, now.day, tzinfo=timezone.utc),
        common_name=display,
        is_valid=True,
        source=source + "-recovered",
        dni=dni,
    )]


def list_certificates_unix(can: str = "") -> list[Certificate]:
    log.info("Iniciando detección de hardware DNIe...")
    with open_card() as card:
        version = detect_version(card)
        if version == DnieVersion.V1:
            log.info("DNIe V1 detectado.")
            cert_data = read_cert_v1(card)
            source = "dnie-v1-native"
        elif version == DnieVersion.V2:
            log.info("DNIe V2 detectado.")
            cert_data = read_cert_v2(card)
            source = "dnie-v2-native"
        elif version == DnieVersion.V3:
            log.warning("DNIe V3 detectado. No soportado.")
            raise RuntimeError("DNIe V3 requiere controladores RENIEC. Use Windows o DNIe V2")
        else:
            raise RuntimeError("Tarjeta no reconocida como DNIe peruano")

    return _parse_cert_bytes(cert_data, source)


def get_public_certificate_native_unix(cert_id: str) -> cx509.Certificate:
    """Read the signing certificate from the DNIe card."""
    with open_card() as card:
        version = detect_version(card)
        if version == DnieVersion.V1:
            data = read_cert_v1(card)
        elif version == DnieVersion.V2:
            data = read_cert_v2(card)
        else:
            raise RuntimeError(f"Versión DNIe no soportada: {version.name}")

    # Try standard parse
    try:
        return cx509.load_der_x509_certificate(data)
    except Exception:
        pass

    # Try trimmed DER
    trimmed = trim_to_valid_der(data)
    try:
        return cx509.load_der_x509_certificate(trimmed)
    except Exception:
        pass

    # Build synthetic cert from extracted public key
    log.warning("Parser estándar falló. Construyendo cert sintético...")
    return _build_synthetic_cert(trimmed)


def _build_synthetic_cert(der: bytes) -> cx509.Certificate:
    """Build a minimal certificate object from raw DER for signing purposes."""
    # Extract public key
    try:
        inner = unwrap_sequence(der)
        tbs = unwrap_sequence(inner)
        spki_bytes = find_subject_public_key_info(tbs)
        pub_key = cx509.load_der_public_key(spki_bytes)
    except Exception as e:
        raise RuntimeError(f"No se pudo extraer clave pública: {e}") from e

    cn = extract_cn_from_asn1(der)
    display = clean_cn(cn)

    # Build a self-signed placeholder cert using cryptography
    from cryptography.x509.oid import NameOID
    from cryptography import x509
    from datetime import timedelta

    now = datetime.now(tz=timezone.utc)
    builder = (
        x509.CertificateBuilder()
        .subject_name(x509.Name([
            x509.NameAttribute(NameOID.COMMON_NAME, display),
            x509.NameAttribute(NameOID.ORGANIZATION_NAME, "RENIEC"),
            x509.NameAttribute(NameOID.COUNTRY_NAME, "PE"),
        ]))
        .issuer_name(x509.Name([
            x509.NameAttribute(NameOID.COMMON_NAME, "RENIEC CA"),
        ]))
        .public_key(pub_key)
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(days=1))
        .not_valid_after(now + timedelta(days=365 * 3))
    )
    # Sign with a dummy key just to produce a valid cert object
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.hazmat.primitives import hashes
    dummy_key = ec.generate_private_key(ec.SECP256R1())
    return builder.sign(dummy_key, hashes.SHA256())
