"""sign_document handler. Mirrors Go's handlers/sign_document.go."""
from __future__ import annotations

import asyncio
import os
from pathlib import Path

from ..config import Config
from ..filesystem import ensure_temp_folder, download_file, read_file_base64
from ..logger import get_logger
from ..models import SignRequest

log = get_logger()


async def handle_sign_document(cfg: Config, payload: dict) -> dict:
    url = payload.get("url", "")
    local_path = payload.get("local_path", "")
    filename = payload.get("filename", "")
    certificate_id = payload.get("certificate_id", "")
    pin = payload.get("pin", "")
    pfx_url = payload.get("pfx_url", "")
    pfx_password = payload.get("pfx_password", "")

    if not (url or local_path) or not filename:
        raise ValueError("url (o local_path) y filename son requeridos")
    if not certificate_id and not pfx_url:
        raise ValueError("Se requiere certificate_id (DNIe/Windows) o pfx_url (PFX)")

    log.info(f"sign_document: URL={url} LocalPath={local_path} Filename={filename}")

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
        stamp_x=float(payload.get("stamp_x", 0.0)),
        stamp_y=float(payload.get("stamp_y", 0.0)),
        visto_bueno=bool(payload.get("visto_bueno", False)),
        vb_orden=int(payload.get("vb_orden", 0) or 0),
        page_mode=payload.get("page_mode", "all"),
        pages=list(payload.get("pages", [])),
        lugar_y_fecha=payload.get("lugar_y_fecha", ""),
        nombre_doc=payload.get("nombre_doc", ""),
        membrete_solo=bool(payload.get("membrete_solo", False)),
        pfx_url=pfx_url,
        pfx_password=pfx_password,
        tsa_url=payload.get("tsa_url", "") or cfg.tsa_url,
        client_name=payload.get("client_name", ""),
        client_version=payload.get("client_version", ""),
    )

    stem = Path(req.filename).stem
    ext = Path(req.filename).suffix or ".pdf"
    signed_filename = f"{stem}[F]{ext}"

    if local_path:
        # Desktop flow: the file is already on disk (picked via a native file
        # dialog), so there's nothing to download — sign it in place and drop
        # the output next to it, instead of routing through the SGD temp folder.
        original_path = local_path
        signed_path = str(Path(local_path).parent / signed_filename)
    else:
        temp_path = ensure_temp_folder(cfg.documents_path)
        original_path = str(Path(temp_path) / req.filename)
        signed_path = str(Path(temp_path) / signed_filename)

        # Download original (blocking I/O; must not stall the event loop)
        await asyncio.to_thread(download_file, req.url, original_path)

    # Sign in thread executor (blocking I/O + crypto)
    loop = asyncio.get_event_loop()
    pages_stamped = await loop.run_in_executor(
        None,
        _sign_sync,
        original_path,
        signed_path,
        req,
    )

    # Read signed file as base64 to return to frontend
    b64_data, size = read_file_base64(signed_path)

    log.info(f"Documento firmado correctamente: {signed_path}")
    return {
        "path": signed_path,
        "filename": signed_filename,
        "message": "Documento firmado correctamente",
        "data": b64_data,
        "size": size,
        "pages_stamped": pages_stamped,
    }


def _sign_sync(input_path: str, output_path: str, req: SignRequest) -> int:
    """Synchronous wrapper for async sign_pdf_async; runs in executor."""
    import asyncio
    loop = asyncio.new_event_loop()
    try:
        from ..signature.pdf_signer import sign_pdf_async
        return loop.run_until_complete(sign_pdf_async(input_path, output_path, req))
    finally:
        loop.close()
