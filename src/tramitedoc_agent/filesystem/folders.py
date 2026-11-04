"""Folder lifecycle management.

Mirrors Go's internal/filesystem/folders.go + watcher.go.
"""
from __future__ import annotations

import os
import time
from datetime import datetime
from pathlib import Path

from ..config import get_assets_path
from ..logger import get_logger

log = get_logger()


def get_current_year() -> str:
    return datetime.now().strftime("%Y")


def ensure_year_folder(base_path: str, year: str) -> str:
    path = Path(base_path) / year
    if not path.exists():
        log.info(f"Creando carpeta de año: {year}")
        path.mkdir(parents=True, exist_ok=True)
    return str(path)


def ensure_temp_folder(base_path: str) -> str:
    path = Path(base_path) / "TEMP"
    if not path.exists():
        log.info("Creando carpeta TEMP")
        path.mkdir(parents=True, exist_ok=True)
    return str(path)


def ensure_assets_folder() -> str:
    path = Path(get_assets_path())
    if not path.exists():
        log.info(f"Creando carpeta de assets: {path}")
        path.mkdir(parents=True, exist_ok=True)
    return str(path)


def initialize_folders(base_path: str) -> None:
    log.info(f"Inicializando estructura de carpetas en: {base_path}")
    Path(base_path).mkdir(parents=True, exist_ok=True)
    ensure_temp_folder(base_path)
    ensure_year_folder(base_path, get_current_year())
    ensure_assets_folder()
    log.info("Estructura de carpetas inicializada correctamente")


def cleanup_temp(base_path: str) -> None:
    temp_path = Path(base_path) / "TEMP"
    log.info("Iniciando limpieza de TEMP...")

    if not temp_path.exists():
        log.warning("Carpeta TEMP no existe, omitiendo limpieza")
        return

    cutoff = time.time() - 24 * 3600
    deleted_count = 0
    deleted_size = 0

    for entry in temp_path.iterdir():
        if entry.is_dir():
            continue
        try:
            stat = entry.stat()
            if stat.st_mtime < cutoff:
                size = stat.st_size
                try:
                    entry.unlink()
                    deleted_count += 1
                    deleted_size += size
                    age_h = (time.time() - stat.st_mtime) / 3600
                    log.info(f"Eliminado: {entry.name} ({size / 1024:.2f} KB, {age_h:.1f}h)")
                except OSError as e:
                    log.warning(f"No se pudo eliminar {entry.name}: {e}")
        except OSError as e:
            log.warning(f"Error accediendo a {entry.name}: {e}")

    if deleted_count:
        log.info(
            f"Limpieza TEMP completa: {deleted_count} archivos eliminados "
            f"({deleted_size / (1024 * 1024):.2f} MB liberados)"
        )
    else:
        log.info("Limpieza TEMP completa: sin archivos para eliminar")
