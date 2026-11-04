"""open_folder handler. Mirrors Go's handlers/open_folder.go."""
from __future__ import annotations

from pathlib import Path

from ..config import Config
from ..filesystem.operations import file_exists
from ..launcher.platform import open_folder
from ..logger import get_logger

log = get_logger()


async def handle_open_folder(cfg: Config, payload: dict) -> dict:
    subfolder = payload.get("subfolder", "")
    log.info(f"open_folder: subfolder={subfolder!r}")

    if not subfolder or subfolder == "/":
        folder_path = cfg.documents_path
    else:
        folder_path = str(Path(cfg.documents_path) / subfolder)

    if not file_exists(folder_path):
        raise FileNotFoundError(f"La carpeta no existe: {subfolder!r}")

    open_folder(folder_path)

    log.info(f"Carpeta abierta correctamente: {folder_path}")
    return {"path": folder_path, "message": "Carpeta abierta correctamente"}
