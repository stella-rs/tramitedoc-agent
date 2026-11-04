"""Detect installed PDF signing applications.

Mirrors Go's internal/launcher/detector.go + apps.go.
"""
from __future__ import annotations

import os
import platform
import subprocess
from pathlib import Path

from ..models import SignApp
from ..logger import get_logger

log = get_logger()

_OS = platform.system()

# Known application paths per OS
_COMMON_SIGN_APPS: dict[str, list[str]] = {
    "refirma": [
        r"C:\Program Files\RENIEC\ReFirma\refirma.exe",
        r"C:\Program Files (x86)\RENIEC\ReFirma\refirma.exe",
        r"C:\RENIEC\ReFirma\refirma.exe",
    ],
    "firma_onpe": [
        r"C:\FirmaONPE\AppFirmaONPE.exe",
    ],
    "firma_peru": [
        "/Applications/Plataforma Firma Perú.app",
        r"C:\Program Files\PCM\Firma Peru\FirmaPeru.exe",
        r"C:\Program Files (x86)\PCM\Firma Peru\FirmaPeru.exe",
        r"C:\Program Files\Plataforma Firma Peru\FirmaPeru.exe",
        "/usr/bin/firmaperu",
        "/usr/local/bin/firmaperu",
        "/opt/firmaperu/firmaperu",
    ],
}

_APP_NAMES = {
    "refirma": "ReFirma RENIEC",
    "firma_onpe": "Firma ONPE",
    "firma_peru": "Plataforma Firma Perú",
}

_sign_apps_cache: list[SignApp] | None = None


def _expand(path: str) -> str:
    if path.startswith("~/"):
        return str(Path.home() / path[2:])
    return path


def _file_exists(path: str) -> bool:
    return Path(_expand(path)).exists()


def _already_detected(app_id: str, apps: list[SignApp]) -> bool:
    return any(a.id == app_id for a in apps)


def _detect_default_pdf_app() -> str:
    try:
        if _OS == "Darwin":
            out = subprocess.check_output(
                ["defaults", "read", "com.apple.LaunchServices/com.apple.launchservices.secure", "LSHandlers"],
                stderr=subprocess.DEVNULL,
                text=True,
            )
            if "Adobe" in out:
                return "Adobe"
            if "Foxit" in out:
                return "Foxit"
            return "Preview"

        if _OS == "Windows":
            out = subprocess.check_output(
                ["cmd", "/c", "assoc", ".pdf"],
                creationflags=0x08000000,
                text=True,
            )
            for keyword, label in (("AcroExch", "Adobe"), ("Adobe", "Adobe"), ("Foxit", "Foxit"), ("ReFirma", "ReFirma")):
                if keyword in out:
                    return label

        if _OS == "Linux":
            out = subprocess.check_output(
                ["xdg-mime", "query", "default", "application/pdf"],
                stderr=subprocess.DEVNULL,
                text=True,
            ).lower()
            for keyword, label in (("acroread", "Adobe"), ("foxit", "Foxit"), ("evince", "Evince")):
                if keyword in out:
                    return label
    except Exception:
        pass
    return ""


def _extra_windows_paths() -> list[tuple[str, str, list[str]]]:
    appdata = os.environ.get("APPDATA", "")
    localdata = os.environ.get("LOCALAPPDATA", "")
    progdata = os.environ.get("PROGRAMDATA", "")

    return [
        ("refirma", "ReFirma RENIEC", [
            os.path.join(appdata, "RENIEC", "ReFirma", "refirma.exe"),
            os.path.join(appdata, "RENIEC", "ReFirma", "ReFirma.exe"),
            os.path.join(localdata, "RENIEC", "ReFirma", "refirma.exe"),
            r"C:\Program Files\RENIEC\ReFirma Suite\refirma.exe",
            r"C:\Program Files (x86)\RENIEC\ReFirma Suite\refirma.exe",
        ]),
        ("firma_onpe", "Firma ONPE", [
            r"C:\AppFirmaONPE.exe",
            r"C:\FirmaONPE\AppFirmaONPE.exe",
            r"C:\Program Files\ONPE\Firma ONPE\AppFirmaONPE.exe",
            r"C:\Program Files (x86)\ONPE\Firma ONPE\AppFirmaONPE.exe",
            os.path.join(progdata, "ONPE", "Firma ONPE", "AppFirmaONPE.exe"),
        ]),
        ("firma_peru", "Plataforma Firma Perú", [
            os.path.join(appdata, "PCM", "Plataforma Firma Peru", "FirmaPeru.exe"),
            os.path.join(appdata, "PCM", "Firma Peru", "FirmaPeru.exe"),
            r"C:\Program Files\PCM\Plataforma Firma Peru\FirmaPeru.exe",
            r"C:\Program Files (x86)\PCM\Plataforma Firma Peru\FirmaPeru.exe",
        ]),
    ]


def detect_sign_apps() -> list[SignApp]:
    log.info("Detectando aplicaciones de firma...")
    apps: list[SignApp] = []

    # Common paths (all OSes)
    for app_id, paths in _COMMON_SIGN_APPS.items():
        for path in paths:
            if _file_exists(path):
                apps.append(SignApp(
                    id=app_id,
                    name=_APP_NAMES.get(app_id, app_id),
                    path=_expand(path),
                ))
                log.info(f"Encontrada: {_APP_NAMES.get(app_id, app_id)} en {path}")
                break

    # macOS user Applications folder
    if _OS == "Darwin":
        user_app = _expand("~/Applications/Plataforma Firma Perú.app")
        if _file_exists(user_app) and not _already_detected("firma_peru", apps):
            apps.append(SignApp(id="firma_peru", name="Plataforma Firma Perú", path=user_app))

    # Windows extended paths
    if _OS == "Windows":
        for app_id, name, paths in _extra_windows_paths():
            if _already_detected(app_id, apps):
                continue
            for path in paths:
                if _file_exists(path):
                    apps.append(SignApp(id=app_id, name=name, path=path))
                    log.info(f"Encontrada (ext): {name} en {path}")
                    break

    # Mark default PDF app
    if apps:
        default_app = _detect_default_pdf_app().lower()
        for app in apps:
            if default_app and default_app in app.path.lower():
                app.is_default = True
                log.info(f"App PDF por defecto: {app.name}")
                break

    log.info(f"Detectadas {len(apps)} aplicaciones de firma")
    return apps


def init_sign_apps() -> None:
    global _sign_apps_cache
    log.info("Inicializando detección de apps de firma...")
    _sign_apps_cache = detect_sign_apps()


def get_sign_apps() -> list[SignApp]:
    global _sign_apps_cache
    if _sign_apps_cache is None:
        init_sign_apps()
    return _sign_apps_cache
