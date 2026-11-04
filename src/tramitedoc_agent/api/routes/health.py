from __future__ import annotations

from fastapi import APIRouter

from ..._version import VERSION

router = APIRouter()


@router.get("/health")
async def health():
    return {"status": "ok", "version": VERSION, "service": "tramitedoc-api"}
