"""health_check handler. Mirrors Go's handlers/health_check.go."""
from __future__ import annotations

import platform
from datetime import datetime, timezone

from ..config import VERSION
from ..config import Config


async def handle_health_check(cfg: Config, _payload: dict) -> dict:
    return {
        "status": "ok",
        "version": VERSION,
        "platform": platform.system().lower(),
        "documents_path": cfg.documents_path,
        # Capacidades del build (para que el SGD sepa si soporta la firma
        # "solo membrete" del Numerador de resoluciones y el slot fijo del V°B°
        # por orden de la lista).
        "features": ["membrete_solo", "vb_orden"],
    }
