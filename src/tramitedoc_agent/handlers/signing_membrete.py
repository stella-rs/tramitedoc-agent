"""sign_membrete_document handler.

Signs the first page with a full-width transparent stamp that includes:
  - Signature info (logo + signer name, cargo, motivo, fecha)  – top right
  - lugar_y_fecha  (e.g. "Ayacucho, 04 de Junio del 2025")    – left, ~10pt
  - nombre_doc     (e.g. "CARTA N° 000078-2025-GRA/GG-ORADM") – left, ~12pt
"""
from __future__ import annotations

import asyncio
from pathlib import Path

from ..config import Config
from ..filesystem import ensure_temp_folder, download_file, read_file_base64
from ..logger import get_logger
from ..models import SignRequest

log = get_logger()


async def handle_sign_membrete_document(cfg: Config, payload: dict) -> dict:
    url            = payload.get("url", "")
    local_path     = payload.get("local_path", "")
    filename       = payload.get("filename", "")
    certificate_id = payload.get("certificate_id", "")
    pin            = payload.get("pin", "")
    pfx_url        = payload.get("pfx_url", "")
    pfx_password   = payload.get("pfx_password", "")

    if not (url or local_path) or not filename:
        raise ValueError("url (o local_path) y filename son requeridos")
    if not certificate_id and not pfx_url:
        raise ValueError("Se requiere certificate_id (DNIe/Windows) o pfx_url (PFX)")

    lugar_y_fecha = payload.get("lugar_y_fecha", "")
    nombre_doc    = payload.get("nombre_doc", "")

    if not lugar_y_fecha or not nombre_doc:
        raise ValueError("lugar_y_fecha y nombre_doc son requeridos para firma con membrete")

    log.info(f"sign_membrete_document: URL={url} LocalPath={local_path} Filename={filename}")

    req = SignRequest(
        url=url,
        filename=filename,
        certificate_id=certificate_id,
        pin=pin,
        cargo=payload.get("cargo", ""),
        ruc=payload.get("ruc", ""),
        motivo=payload.get("motivo", "Firma Digital"),
        lugar=payload.get("lugar", ""),
        logo_url=payload.get("logo_url", "") or cfg.logo_url,
        logo_path=payload.get("logo_path", ""),
        visto_bueno=False,
        page_mode="first",
        lugar_y_fecha=lugar_y_fecha,
        nombre_doc=nombre_doc,
        pfx_url=pfx_url,
        pfx_password=pfx_password,
        tsa_url=payload.get("tsa_url", "") or cfg.tsa_url,
        client_name=payload.get("client_name", ""),
        client_version=payload.get("client_version", ""),
    )

    stem           = Path(req.filename).stem
    ext            = Path(req.filename).suffix or ".pdf"
    signed_filename = f"{stem}[F]{ext}"

    if local_path:
        original_path = local_path
        signed_path = str(Path(local_path).parent / signed_filename)
    else:
        temp_path      = ensure_temp_folder(cfg.documents_path)
        original_path  = str(Path(temp_path) / req.filename)
        signed_path    = str(Path(temp_path) / signed_filename)

        await asyncio.to_thread(download_file, req.url, original_path)

    loop = asyncio.get_event_loop()
    await loop.run_in_executor(None, _sign_sync, original_path, signed_path, req)

    b64_data, size = read_file_base64(signed_path)

    log.info(f"Documento firmado con membrete: {signed_path}")
    return {
        "path":          signed_path,
        "filename":      signed_filename,
        "message":       "Documento firmado con membrete correctamente",
        "data":          b64_data,
        "size":          size,
        "pages_stamped": 1,
    }


def _sign_sync(input_path: str, output_path: str, req: SignRequest) -> None:
    import asyncio
    loop = asyncio.new_event_loop()
    try:
        from ..signature.pdf_signer import sign_membrete_pdf_async
        loop.run_until_complete(sign_membrete_pdf_async(input_path, output_path, req))
    finally:
        loop.close()
