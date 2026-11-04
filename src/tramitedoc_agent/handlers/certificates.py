"""list_certificates + certificate_details handlers.

Mirrors Go's handlers/list_certificates.go + certificate_details.go.
"""
from __future__ import annotations

import dataclasses
from datetime import datetime
from zoneinfo import ZoneInfo

from ..config import Config
from ..logger import get_logger
from ..signature.certificates import list_certificates, get_certificate_by_id

log = get_logger()

PERU_TZ = ZoneInfo("America/Lima")


async def handle_list_certificates(cfg: Config, payload: dict) -> dict:
    log.info("Manejando list_certificates")
    can = payload.get("can", "")

    certs = list_certificates(can, tsl_url=cfg.tsl_url)
    log.info(f"Encontrados {len(certs)} certificados")
    return {
        "certificates": [dataclasses.asdict(c) for c in certs],
        "count": len(certs),
    }


def _cert_details_dict(cert) -> dict:
    from cryptography import x509

    try:
        is_ca = cert.extensions.get_extension_for_class(x509.BasicConstraints).value.ca
    except x509.ExtensionNotFound:
        is_ca = False

    now_pe = datetime.now(PERU_TZ)
    not_before = cert.not_valid_before_utc
    not_after = cert.not_valid_after_utc
    if now_pe < not_before:
        status = "no_iniciado"
    elif now_pe > not_after:
        status = "vencido"
    else:
        status = "vigente"

    return {
        "subject": cert.subject.rfc4514_string(),
        "issuer": cert.issuer.rfc4514_string(),
        "serial_number": str(cert.serial_number),
        "not_before": not_before.isoformat(),
        "not_after": not_after.isoformat(),
        "is_ca": is_ca,
        "is_valid": status == "vigente",
        "status": status,
        "checked_at": now_pe.isoformat(),
    }


async def handle_certificate_details(cfg: Config, payload: dict) -> dict:
    cert_id = payload.get("certificate_id", "")
    if not cert_id:
        raise ValueError("certificate_id es requerido")

    log.info(f"Manejando certificate_details: ID={cert_id}")
    cert = get_certificate_by_id(cert_id)

    return {"details": _cert_details_dict(cert)}


async def handle_pfx_certificate_details(cfg: Config, payload: dict) -> dict:
    """Descarga un .pfx desde una URL y devuelve los detalles del certificado que contiene."""
    pfx_url = payload.get("pfx_url", "")
    pfx_password = payload.get("pfx_password", "")
    if not pfx_url:
        raise ValueError("pfx_url es requerido")

    log.info(f"Manejando pfx_certificate_details: url={pfx_url}")
    from ..signature.pdf_signer import get_pfx_certificate

    cert = get_pfx_certificate(pfx_url, pfx_password)
    return {"details": _cert_details_dict(cert)}
