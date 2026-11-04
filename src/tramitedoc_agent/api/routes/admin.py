from __future__ import annotations

from typing import Optional
from uuid import UUID

from fastapi import APIRouter, Depends, HTTPException, Request
from pydantic import BaseModel

from ...auth import require_admin
from ...db import api_keys as api_keys_db
from ...db.connection import get_pool
from ...logger import get_logger

router = APIRouter()
log = get_logger()


# ---------------------------------------------------------------------------
# Schemas
# ---------------------------------------------------------------------------

class CreateKeyBody(BaseModel):
    name: str
    check_domains: bool = False
    expires_at: Optional[str] = None   # ISO 8601, ej: "2027-01-01T00:00:00Z"


class UpdateKeyBody(BaseModel):
    name: Optional[str] = None
    check_domains: Optional[bool] = None
    expires_at: Optional[str] = None   # ISO 8601 o null para quitar expiración


class AddDomainBody(BaseModel):
    domain: str


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

async def _get_key_or_404(pool, key_id: UUID) -> dict:
    row = await pool.fetchrow(
        "SELECT id, name, is_active, check_domains, created_at, last_used_at, expires_at FROM api_keys WHERE id = $1",
        key_id,
    )
    if not row:
        raise HTTPException(status_code=404, detail="Key no encontrada")
    return dict(row)


def _serialize_key(k: dict) -> dict:
    k["id"] = str(k["id"])
    if k.get("last_used_at"):
        k["last_used_at"] = k["last_used_at"].isoformat()
    if k.get("expires_at"):
        k["expires_at"] = k["expires_at"].isoformat()
    k["created_at"] = k["created_at"].isoformat()
    return k


# ---------------------------------------------------------------------------
# API Keys CRUD
# ---------------------------------------------------------------------------

@router.post("/keys", status_code=201)
async def create_key(
    body: CreateKeyBody,
    _: dict = Depends(require_admin),
):
    pool = await get_pool()
    raw_key = await api_keys_db.create(pool, body.name)
    log.info(f"API key creada: {body.name!r}")
    return {
        "message": "API key creada. Guárdala, no se mostrará de nuevo.",
        "key": raw_key,
        "name": body.name,
    }


@router.get("/keys")
async def list_keys(_: dict = Depends(require_admin)):
    pool = await get_pool()
    keys = await api_keys_db.list_all(pool)
    return {"keys": [_serialize_key(k) for k in keys], "total": len(keys)}


@router.get("/keys/{key_id}")
async def get_key(key_id: UUID, _: dict = Depends(require_admin)):
    pool = await get_pool()
    key = await _get_key_or_404(pool, key_id)
    domains = await pool.fetch(
        "SELECT domain, created_at FROM allowed_domains WHERE api_key_id = $1 ORDER BY created_at",
        key_id,
    )
    result = _serialize_key(key)
    result["domains"] = [
        {"domain": r["domain"], "created_at": r["created_at"].isoformat()}
        for r in domains
    ]
    return result


@router.patch("/keys/{key_id}")
async def update_key(
    key_id: UUID,
    body: UpdateKeyBody,
    _: dict = Depends(require_admin),
):
    pool = await get_pool()
    key = await _get_key_or_404(pool, key_id)

    if not key["is_active"]:
        raise HTTPException(status_code=409, detail="No se puede modificar una key revocada")

    sets, params = [], [key_id]

    if body.name is not None:
        params.append(body.name)
        sets.append(f"name = ${len(params)}")

    if body.check_domains is not None:
        params.append(body.check_domains)
        sets.append(f"check_domains = ${len(params)}")

    if "expires_at" in body.model_fields_set:
        if body.expires_at is None:
            sets.append("expires_at = NULL")
        else:
            from datetime import datetime
            try:
                dt = datetime.fromisoformat(body.expires_at.replace("Z", "+00:00"))
            except ValueError:
                raise HTTPException(status_code=422, detail="expires_at debe ser ISO 8601")
            params.append(dt)
            sets.append(f"expires_at = ${len(params)}")

    if not sets:
        raise HTTPException(status_code=422, detail="No hay campos para actualizar")

    await pool.execute(
        f"UPDATE api_keys SET {', '.join(sets)} WHERE id = $1",
        *params,
    )
    log.info(f"API key actualizada: {key_id} — {sets}")

    updated = await _get_key_or_404(pool, key_id)
    return _serialize_key(updated)


@router.delete("/keys/{key_id}", status_code=204)
async def revoke_key(key_id: UUID, _: dict = Depends(require_admin)):
    pool = await get_pool()
    updated = await pool.execute(
        "UPDATE api_keys SET is_active = FALSE WHERE id = $1 AND is_active = TRUE",
        key_id,
    )
    if updated == "UPDATE 0":
        raise HTTPException(status_code=404, detail="Key no encontrada o ya revocada")
    log.info(f"API key revocada: {key_id}")


@router.post("/keys/{key_id}/domains", status_code=201)
async def add_domain(
    key_id: UUID,
    body: AddDomainBody,
    _: dict = Depends(require_admin),
):
    pool = await get_pool()
    key = await _get_key_or_404(pool, key_id)

    if not key["is_active"]:
        raise HTTPException(status_code=409, detail="No se pueden agregar dominios a una key revocada")

    if not key["check_domains"]:
        raise HTTPException(
            status_code=409,
            detail="La key no tiene check_domains habilitado; actívalo antes de agregar dominios",
        )

    try:
        await pool.execute(
            "INSERT INTO allowed_domains (api_key_id, domain) VALUES ($1, $2)",
            key_id, body.domain,
        )
    except Exception:
        raise HTTPException(status_code=409, detail="Dominio ya registrado para esta key")
    return {"key_id": str(key_id), "domain": body.domain}


@router.delete("/keys/{key_id}/domains/{domain}", status_code=204)
async def remove_domain(
    key_id: UUID,
    domain: str,
    _: dict = Depends(require_admin),
):
    pool = await get_pool()
    await pool.execute(
        "DELETE FROM allowed_domains WHERE api_key_id = $1 AND domain = $2",
        key_id, domain,
    )


# ---------------------------------------------------------------------------
# Audit log
# ---------------------------------------------------------------------------

@router.get("/audit")
async def get_audit(
    limit: int = 50,
    offset: int = 0,
    _: dict = Depends(require_admin),
):
    pool = await get_pool()
    rows = await pool.fetch(
        """
        SELECT s.id, s.api_key_id, k.name AS key_name,
               s.action, s.pfx_domain, s.pdf_hash,
               s.pages_stamped, s.success, s.error, s.ts
        FROM sign_audit s
        LEFT JOIN api_keys k ON k.id = s.api_key_id
        ORDER BY s.ts DESC
        LIMIT $1 OFFSET $2
        """,
        limit, offset,
    )
    result = []
    for r in rows:
        entry = dict(r)
        entry["id"] = str(entry["id"])
        if entry.get("api_key_id"):
            entry["api_key_id"] = str(entry["api_key_id"])
        entry["ts"] = entry["ts"].isoformat()
        result.append(entry)
    return {"audit": result, "limit": limit, "offset": offset}
