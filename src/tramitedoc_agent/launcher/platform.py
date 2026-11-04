"""Open file / folder / app with OS default handler.

Mirrors Go's internal/launcher/platform.go.
"""
from __future__ import annotations

import os
import platform
import subprocess
import sys
from pathlib import Path

from ..logger import get_logger

log = get_logger()

_OS = platform.system()

_CREATE_NO_WINDOW = 0x08000000  # Windows only


def _allow_foreground() -> None:
    """Windows: el agente corre en segundo plano (Task Scheduler, sin ventana
    propia), así que por defecto Windows bloquea que la app que abrimos
    (Explorer, Word, etc.) robe el foco al aparecer — solo parpadea en la
    barra de tareas. Esto habilita al próximo proceso/ventana a pasar al frente.
    """
    if _OS != "Windows":
        return
    try:
        import ctypes
        ctypes.windll.user32.AllowSetForegroundWindow(-1)  # ASFW_ANY
    except Exception:
        pass


def _popen(args: list[str]) -> None:
    kwargs: dict = {}
    if _OS == "Windows":
        kwargs["creationflags"] = _CREATE_NO_WINDOW
        _allow_foreground()
    subprocess.Popen(args, **kwargs)


def open_file(file_path: str) -> None:
    log.info(f"Abriendo archivo: {file_path}")
    if _OS == "Windows":
        _allow_foreground()
        os.startfile(file_path)  # type: ignore[attr-defined]
    elif _OS == "Darwin":
        _popen(["open", file_path])
    else:
        _popen(["xdg-open", file_path])
    log.info("Archivo abierto correctamente")


def open_folder(folder_path: str) -> None:
    log.info(f"Abriendo carpeta: {folder_path}")
    if _OS == "Windows":
        _popen(["explorer", folder_path])
    elif _OS == "Darwin":
        _popen(["open", folder_path])
    else:
        _popen(["xdg-open", folder_path])
    log.info("Carpeta abierta correctamente")


def open_with_app(file_path: str, app_path: str) -> None:
    log.info(f"Abriendo {file_path} con: {app_path}")
    if _OS == "Darwin":
        app_name = Path(app_path).stem if app_path.endswith(".app") else app_path
        _popen(["open", "-a", app_name, file_path])
    else:
        _popen([app_path, file_path])
    log.info("Archivo abierto con aplicación específica")
