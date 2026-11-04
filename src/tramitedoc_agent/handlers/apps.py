"""list_sign_apps handler. Mirrors Go's handlers/list_sign_apps.go."""
from __future__ import annotations

import dataclasses

from ..config import Config
from ..launcher.detector import get_sign_apps
from ..logger import get_logger

log = get_logger()


async def handle_list_sign_apps(cfg: Config, _payload: dict) -> dict:
    log.info("Manejando list_sign_apps")
    apps = get_sign_apps()
    log.info(f"Encontradas {len(apps)} aplicaciones de firma")
    return {
        "sign_apps": [dataclasses.asdict(a) for a in apps],
    }
