"""Configuration class and OS-dependent path helpers.

Mirrors Go's internal/config/config.go + defaults.go.
"""
from __future__ import annotations

import json
import os
import platform
import sys
from dataclasses import dataclass, field
from pathlib import Path

from ._version import VERSION
MAX_CHARS_PER_LINE = 35
DEFAULT_PORT = 8765
DEFAULT_API_PORT = 8000
DEFAULT_LOG_LEVEL = "info"
DEFAULT_CLEANUP_HOUR = "02:00"

CONTACT_EMAIL = "otic@regionayacucho.gob.pe"
DEFAULT_LOCATION = "Ayacucho, Peru"
DEFAULT_TSL_URL  = "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml"
DEFAULT_LOGO_URL = ""   # URL del logo institucional; configurable en .env o config.json
# URL de una Autoridad de Sellado de Tiempo (TSA, RFC 3161) reconocida en la
# TSL de INDECOPI — p.ej. la que resulte de un convenio de sellado de tiempo
# con RENIEC o el servicio PSVA-TSA de ONPE. Vacío = firma sin sello de
# tiempo (PAdES_BASELINE_B), que es el comportamiento actual/por defecto.
DEFAULT_TSA_URL = ""
HORIZONTAL_LOGO = "logo.png"
VERTICAL_LOGO = "logo-vb.png"

RENDER_SCALE = 4.0
LOGO_SIZE = 0.40        # inches; × 72 = pts
LOGO_GAP = 2.0
LOGO_GAP_VB = 2.0
DEFAULT_STAMP_X = 0.75
DEFAULT_STAMP_Y = 0.02
DEFAULT_VB_STAMP_X = 0.01
DEFAULT_VB_STAMP_Y = 0.85

_OS = platform.system()  # "Windows" | "Darwin" | "Linux"


# ---------------------------------------------------------------------------
# OS paths
# ---------------------------------------------------------------------------

def _home() -> Path:
    return Path.home()


def _local_appdata() -> Path:
    """Per-user, non-roaming data dir on Windows (%LOCALAPPDATA%)."""
    env = os.environ.get("LOCALAPPDATA")
    if env:
        return Path(env)
    return _home() / "AppData" / "Local"


def get_default_documents_path() -> str:
    return str(_home() / "Documents" / "TDOCUMENTOS")


def get_config_path() -> str:
    # Config y logs son estado por-usuario: cada usuario de Windows que inicia
    # sesion en la misma maquina debe tener su propio config.json y sus propios
    # logs (y, de forma implicita, su propio almacen de certificados via su
    # token de sesion). Nunca usar una ruta compartida como C:\Tramitedoc aqui.
    if _OS == "Windows":
        return str(_local_appdata() / "Tramitedoc" / "config.json")
    if _OS == "Darwin":
        return str(_home() / "Library" / "Application Support" / "tramitedoc" / "config.json")
    return str(_home() / ".config" / "tramitedoc" / "config.json")


def get_log_path() -> str:
    if _OS == "Windows":
        return str(_local_appdata() / "Tramitedoc" / "logs" / "agent.log")
    if _OS == "Darwin":
        return str(_home() / "Library" / "Logs" / "tramitedoc" / "agent.log")
    return str(_home() / ".config" / "tramitedoc" / "logs" / "agent.log")


def get_assets_path() -> str:
    if _OS == "Windows":
        return r"C:\Tramitedoc\assets"
    if _OS == "Darwin":
        return str(_home() / "Library" / "Application Support" / "tramitedoc" / "assets")
    return str(_home() / ".config" / "tramitedoc" / "assets")


_FONT_FILE = "LiberationSans-Regular.ttf"


def get_font_path() -> str:
    """Ruta de la fuente usada para medir/renderizar sellos.

    Prueba, en orden: la carpeta de instalación, los assets embebidos en el
    .exe de PyInstaller (--add-data "configs/assets;assets") y configs/assets
    del repo (ejecutando desde el código: make dev / make api). Sin esto, una
    PC sin la fuente instalada medía el texto del V°B° con la fuente por
    defecto de PIL (~la mitad de ancho) y pyhanko terminaba encogiendo el
    texto del sello para que entre en la caja.
    """
    installed = Path(get_assets_path()) / _FONT_FILE
    candidates = [installed]
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        candidates.append(Path(meipass) / "assets" / _FONT_FILE)
    candidates.append(Path(__file__).resolve().parents[2] / "configs" / "assets" / _FONT_FILE)
    for path in candidates:
        if path.is_file():
            return str(path)
    return str(installed)


# ---------------------------------------------------------------------------
# Config dataclass
# ---------------------------------------------------------------------------

@dataclass
class Config:
    websocket_port: int = DEFAULT_PORT
    documents_path: str = ""
    temp_cleanup_hour: str = DEFAULT_CLEANUP_HOUR
    auto_create_year_folders: bool = True
    log_level: str = DEFAULT_LOG_LEVEL
    # API mode
    database_url: str = ""
    api_port: int = DEFAULT_API_PORT
    # Zitadel JWT auth
    zitadel_issuer: str = ""
    zitadel_client_id: str = ""
    zitadel_project_id: str = ""
    # Lista de Confianza INDECOPI
    tsl_url: str = DEFAULT_TSL_URL
    # Logo institucional (fallback cuando el payload no trae logo_url ni logo_path)
    logo_url: str = DEFAULT_LOGO_URL
    # TSA de sello de tiempo (fallback cuando el payload no trae tsa_url)
    tsa_url: str = DEFAULT_TSA_URL

    def __post_init__(self) -> None:
        if not self.documents_path:
            self.documents_path = get_default_documents_path()

    # ------------------------------------------------------------------
    @classmethod
    def load(cls, path: str) -> "Config":
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        return cls(
            websocket_port=data.get("websocket_port", DEFAULT_PORT),
            documents_path=data.get("documents_path", ""),
            temp_cleanup_hour=data.get("temp_cleanup_hour", DEFAULT_CLEANUP_HOUR),
            auto_create_year_folders=data.get("auto_create_year_folders", True),
            log_level=data.get("log_level", DEFAULT_LOG_LEVEL),
            tsl_url=data.get("tsl_url", DEFAULT_TSL_URL),
            logo_url=data.get("logo_url", DEFAULT_LOGO_URL),
            tsa_url=data.get("tsa_url", DEFAULT_TSA_URL),
        )

    @classmethod
    def from_env(cls) -> "Config":
        """Build Config from environment variables (for server/API mode)."""
        return cls(
            websocket_port=int(os.environ.get("TRAMITEDOC_PORT", DEFAULT_PORT)),
            documents_path=os.environ.get("TRAMITEDOC_DOCS_PATH", ""),
            log_level=os.environ.get("TRAMITEDOC_LOG_LEVEL", DEFAULT_LOG_LEVEL),
            database_url=os.environ.get("DATABASE_URL", ""),
            api_port=int(os.environ.get("TRAMITEDOC_API_PORT", DEFAULT_API_PORT)),
            zitadel_issuer=os.environ.get("ZITADEL_ISSUER", ""),
            zitadel_client_id=os.environ.get("ZITADEL_CLIENT_ID", ""),
            zitadel_project_id=os.environ.get("ZITADEL_PROJECT_ID", ""),
            tsl_url=os.environ.get("TSL_URL", DEFAULT_TSL_URL),
            logo_url=os.environ.get("LOGO_URL", DEFAULT_LOGO_URL),
            tsa_url=os.environ.get("TSA_URL", DEFAULT_TSA_URL),
        )

    def save(self, path: str) -> None:
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            json.dump(
                {
                    "websocket_port": self.websocket_port,
                    "documents_path": self.documents_path,
                    "temp_cleanup_hour": self.temp_cleanup_hour,
                    "auto_create_year_folders": self.auto_create_year_folders,
                    "log_level": self.log_level,
                },
                f,
                indent=2,
            )
