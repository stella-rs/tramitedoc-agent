from __future__ import annotations

import hashlib
import shutil
import tempfile
import urllib.parse
from typing import Optional

from fastapi import APIRouter, Depends, HTTPException, Request, Response
from pydantic import BaseModel

from ...auth import require_api_key
from ...config import Config
from ...db.connection import get_pool
from ...logger import get_logger

router = APIRouter()
log = get_logger()


def _get_cfg(request: Request) -> Config:
    return request.app.state.config


def _domain(url: str) -> Optional[str]:
    return urllib.parse.urlparse(url).hostname or None


def _content_disposition(filename: str) -> str:
    """Build a latin-1-safe Content-Disposition header (RFC 6266) for non-ASCII filenames."""
    ascii_fallback = filename.encode("ascii", "ignore").decode("ascii") or "document.pdf"
    quoted = urllib.parse.quote(filename, safe="")
    return f'attachment; filename="{ascii_fallback}"; filename*=UTF-8\'\'{quoted}'


async def _check_domain(pool, api_key: dict, pfx_url: str) -> None:
    """Raise 403 if the key requires domain validation and pfx_url's domain is not allowed."""
    if not api_key.get("check_domains"):
        return
    domain = _domain(pfx_url) if pfx_url else None
    if not domain:
        raise HTTPException(status_code=403, detail="La key requiere validación de dominio pero pfx_url no tiene dominio válido")
    from ...db.api_keys import is_domain_allowed
    if not await is_domain_allowed(pool, api_key["id"], domain):
        raise HTTPException(status_code=403, detail=f"Dominio '{domain}' no permitido para esta API key")


async def _audit(pool, api_key_id: str, action: str, pfx_url: str, pdf_bytes: Optional[bytes],
                 pages: int, success: bool, error: Optional[str]) -> None:
    pfx_domain = _domain(pfx_url) if pfx_url else None
    pdf_hash = hashlib.sha256(pdf_bytes).hexdigest() if pdf_bytes else None
    try:
        await pool.execute(
            """
            INSERT INTO sign_audit (api_key_id, action, pfx_domain, pdf_hash, pages_stamped, success, error)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            """,
            api_key_id, action, pfx_domain, pdf_hash, pages, success, error,
        )
    except Exception as e:
        log.warning(f"Error en audit log: {e}")


# ---------------------------------------------------------------------------
# Request bodies
# ---------------------------------------------------------------------------

class SignBody(BaseModel):
    url: str
    filename: str
    certificate_id: str = ""
    pin: str = ""
    pfx_url: str = ""
    pfx_password: str = ""
    cargo: str = ""
    ruc: str = ""
    motivo: str = "Firma Digital"
    lugar: str = ""
    logo_url: str = ""
    logo_path: str = ""
    stamp_x: float = 0.0
    stamp_y: float = 0.0
    visto_bueno: bool = False
    # Posición (1-based) del revisor en la lista de V°B°: su sello va a un
    # slot fijo según este orden. 0 = apilado dinámico de siempre.
    vb_orden: int = 0
    page_mode: str = "all"
    pages: list[int] = []
    # Firma "solo membrete" (Numerador de resoluciones)
    membrete_solo: bool = False
    nombre_doc: str = ""
    lugar_y_fecha: str = ""


class SignMembreteBody(BaseModel):
    url: str
    filename: str
    certificate_id: str = ""
    pin: str = ""
    pfx_url: str = ""
    pfx_password: str = ""
    cargo: str = ""
    ruc: str = ""
    motivo: str = "Firma Digital"
    lugar: str = ""
    logo_url: str = ""
    logo_path: str = ""
    lugar_y_fecha: str = ""
    nombre_doc: str = ""


class PdfUrlBody(BaseModel):
    url: str
    filename: str = "document.pdf"


class PfxUrlBody(BaseModel):
    pfx_url: str
    pfx_password: str = ""


# ---------------------------------------------------------------------------
# Routes
# ---------------------------------------------------------------------------

@router.post("/sign")
async def sign_document(
    body: SignBody,
    request: Request,
    api_key: dict = Depends(require_api_key),
):
    cfg = _get_cfg(request)
    pool = await get_pool()
    await _check_domain(pool, api_key, body.pfx_url)

    payload = body.model_dump()
    success, error_msg = False, None
    pdf_bytes: Optional[bytes] = None
    result: dict = {}

    tmp_dir = tempfile.mkdtemp(prefix="tda_")
    try:
        from ...config import Config as _Config
        from ...handlers.signing import handle_sign_document

        req_cfg = _Config(documents_path=tmp_dir, log_level=cfg.log_level)
        result = await handle_sign_document(req_cfg, payload)
        with open(result["path"], "rb") as f:
            pdf_bytes = f.read()
        success = True
    except Exception as e:
        error_msg = str(e)
        raise HTTPException(status_code=500, detail=error_msg)
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
        await _audit(
            pool, str(api_key["id"]), "sign_document", body.pfx_url,
            pdf_bytes, result.get("pages_stamped", 0), success, error_msg,
        )

    return Response(
        content=pdf_bytes,
        media_type="application/pdf",
        headers={
            "Content-Disposition": _content_disposition(result["filename"]),
            "X-Filename": urllib.parse.quote(result["filename"], safe=""),
            "X-Pages-Stamped": str(result["pages_stamped"]),
        },
    )


@router.post("/sign-membrete")
async def sign_membrete_document(
    body: SignMembreteBody,
    request: Request,
    api_key: dict = Depends(require_api_key),
):
    cfg = _get_cfg(request)
    pool = await get_pool()
    await _check_domain(pool, api_key, body.pfx_url)

    payload = body.model_dump()
    success, error_msg = False, None
    pdf_bytes: Optional[bytes] = None
    result: dict = {}

    tmp_dir = tempfile.mkdtemp(prefix="tda_")
    try:
        from ...config import Config as _Config
        from ...handlers.signing_membrete import handle_sign_membrete_document

        req_cfg = _Config(documents_path=tmp_dir, log_level=cfg.log_level)
        result = await handle_sign_membrete_document(req_cfg, payload)
        with open(result["path"], "rb") as f:
            pdf_bytes = f.read()
        success = True
    except Exception as e:
        error_msg = str(e)
        raise HTTPException(status_code=500, detail=error_msg)
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
        await _audit(
            pool, str(api_key["id"]), "sign_membrete_document", body.pfx_url,
            pdf_bytes, 1, success, error_msg,
        )

    return Response(
        content=pdf_bytes,
        media_type="application/pdf",
        headers={
            "Content-Disposition": _content_disposition(result["filename"]),
            "X-Filename": urllib.parse.quote(result["filename"], safe=""),
            "X-Pages-Stamped": str(result["pages_stamped"]),
        },
    )


@router.post("/signatures")
async def list_signatures(
    body: PdfUrlBody,
    request: Request,
    api_key: dict = Depends(require_api_key),
):
    cfg = _get_cfg(request)
    tmp_dir = tempfile.mkdtemp(prefix="tda_")
    try:
        from ...handlers.signatures import handle_list_document_signatures
        from ...config import Config as _Config

        req_cfg = _Config(documents_path=tmp_dir, log_level=cfg.log_level)
        return await handle_list_document_signatures(req_cfg, {
            "url": body.url,
            "filename": body.filename,
        })
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)


@router.post("/certificate-details")
async def certificate_details(
    body: PfxUrlBody,
    request: Request,
    api_key: dict = Depends(require_api_key),
):
    pool = await get_pool()
    await _check_domain(pool, api_key, body.pfx_url)

    try:
        from ...handlers.certificates import handle_pfx_certificate_details

        return await handle_pfx_certificate_details(_get_cfg(request), {
            "pfx_url": body.pfx_url,
            "pfx_password": body.pfx_password,
        })
    except ValueError as e:
        raise HTTPException(status_code=400, detail=str(e))
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))


@router.post("/validate")
async def validate_document(
    body: PdfUrlBody,
    request: Request,
    api_key: dict = Depends(require_api_key),
):
    cfg = _get_cfg(request)
    tmp_dir = tempfile.mkdtemp(prefix="tda_")
    try:
        from ...handlers.signatures import handle_validate_document
        from ...config import Config as _Config

        req_cfg = _Config(documents_path=tmp_dir, log_level=cfg.log_level)
        return await handle_validate_document(req_cfg, {
            "url": body.url,
            "filename": body.filename,
        })
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
