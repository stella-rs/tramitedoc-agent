"""File I/O operations: download, base64 read/write, path security.

Mirrors Go's internal/filesystem/operations.go + security.go.
"""
from __future__ import annotations

import base64
import os
import urllib.parse
import urllib.request
from pathlib import Path

from ..logger import get_logger
from ..net import urlopen as https_urlopen

log = get_logger()


# ---------------------------------------------------------------------------
# Security
# ---------------------------------------------------------------------------

def validate_path(base_path: str, user_path: str) -> None:
    """Raise ValueError on path traversal attempts."""
    base = Path(base_path).resolve()
    target = Path(user_path)
    if not target.is_absolute():
        target = base / target
    target = target.resolve()
    if not str(target).startswith(str(base)):
        raise ValueError(f"Path traversal detectado: {target} no está bajo {base}")


def file_exists(path: str) -> bool:
    return Path(path).exists()


def get_file_path(base_path: str, year: str, filename: str) -> str:
    if year in ("TEMP", ""):
        return str(Path(base_path) / "TEMP" / filename)
    return str(Path(base_path) / year / filename)


# ---------------------------------------------------------------------------
# Download
# ---------------------------------------------------------------------------

def download_file(url: str, dest_path: str) -> None:
    """Download a file via HTTP(S). Only http/https schemes allowed."""
    log.info(f"Descargando archivo desde: {url}")

    parsed = urllib.parse.urlparse(url)
    if parsed.scheme not in ("http", "https"):
        raise ValueError(f"Esquema de URL no permitido: {parsed.scheme!r}")

    Path(dest_path).parent.mkdir(parents=True, exist_ok=True)

    req = urllib.request.Request(
        url,
        headers={"User-Agent": f"tramitedoc-agent/1.0"},
    )
    with https_urlopen(req, timeout=60) as resp:
        if resp.status != 200:
            raise RuntimeError(f"HTTP {resp.status}: {resp.reason}")
        content = resp.read()

    with open(dest_path, "wb") as f:
        f.write(content)

    log.info(f"Descargados {len(content)} bytes → {dest_path}")


# ---------------------------------------------------------------------------
# Base64 read/write
# ---------------------------------------------------------------------------

def read_file_base64(file_path: str) -> tuple[str, int]:
    """Return (base64_string, file_size_bytes)."""
    log.info(f"Leyendo archivo: {file_path}")
    p = Path(file_path)
    if not p.exists():
        raise FileNotFoundError(f"Archivo no encontrado: {file_path}")
    data = p.read_bytes()
    encoded = base64.b64encode(data).decode("ascii")
    log.info(f"Leídos {len(data)} bytes del archivo")
    return encoded, len(data)


def write_file_base64(path: str, b64_data: str) -> None:
    """Decode base64 (with optional data-uri prefix) and write to path."""
    if ";base64," in b64_data:
        b64_data = b64_data.split(";base64,", 1)[1]

    try:
        data = base64.b64decode(b64_data)
    except Exception:
        data = base64.b64decode(b64_data + "==")

    Path(path).parent.mkdir(parents=True, exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
