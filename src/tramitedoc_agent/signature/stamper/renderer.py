"""Render stamp PNG with logo + text using Pillow.

Mirrors Go's internal/signature/stamper/render.go.
"""
from __future__ import annotations

import io
import math
import os
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

from .models import StampData, StampBounds
from ...config import (
    LOGO_SIZE, LOGO_GAP, LOGO_GAP_VB, RENDER_SCALE,
    get_assets_path, get_font_path, HORIZONTAL_LOGO, VERTICAL_LOGO,
)
from ...logger import get_logger

log = get_logger()

_FONT_SIZE_PT = 6.0       # decreased from 7.0
_LINE_HEIGHT_FACTOR = 1.15 # maintained from previous step


def _resolve_logo_path(data: StampData) -> str:
    if data.logo_path and os.path.exists(data.logo_path):
        return data.logo_path
    logo_file = VERTICAL_LOGO if data.visto_bueno else HORIZONTAL_LOGO
    candidate = Path(get_assets_path()) / logo_file
    if candidate.exists():
        return str(candidate)
    return ""


def render_stamp_png(data: StampData, bounds: StampBounds) -> bytes:
    """Render the stamp as RGBA PNG. Returns empty 1×1 transparent PNG on failure."""
    width_pt = bounds.upper_right_x - bounds.lower_left_x
    height_pt = bounds.upper_right_y - bounds.lower_left_y

    W = max(1, math.ceil(width_pt * RENDER_SCALE))
    H = max(1, math.ceil(height_pt * RENDER_SCALE))

    # Initialize with solid white background
    img = Image.new("RGBA", (W, H), (255, 255, 255, 255))
    draw = ImageDraw.Draw(img)

    font_path = get_font_path()
    # Normal signature: 6pt, Visto Bueno: 5pt
    current_pt = _FONT_SIZE_PT - 1.0 if data.visto_bueno else _FONT_SIZE_PT
    font_size = int(current_pt * RENDER_SCALE)

    try:
        font = ImageFont.truetype(font_path, font_size)
    except (IOError, OSError) as e:
        log.warning(f"Fuente no encontrada ({font_path}): {e}. Usando fuente por defecto.")
        font = ImageFont.load_default()

    logo_path = _resolve_logo_path(data)

    try:
        if data.visto_bueno:
            _render_visto_bueno(draw, img, data, W, H, font, font_size, logo_path)
        else:
            _render_horizontal(draw, img, data, W, H, font, font_size, logo_path)
    except Exception as e:
        log.warning(f"Error renderizando stamp: {e}")
        return _transparent_png()

    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()


def _render_horizontal(
    draw: ImageDraw.ImageDraw,
    img: Image.Image,
    data: StampData,
    W: int,
    H: int,
    font: ImageFont.FreeTypeFont,
    font_size: int,
    logo_path: str,
) -> None:
    logo_size_px = LOGO_SIZE * 72.0 * RENDER_SCALE
    logo_offset_x = 0

    if logo_path:
        try:
            logo = Image.open(logo_path).convert("RGBA")
            scale = logo_size_px / logo.width
            new_w = int(logo.width * scale)
            new_h = int(logo.height * scale)
            logo = logo.resize((new_w, new_h), Image.LANCZOS)
            logo_y = max(0, (H - new_h) // 2)
            img.paste(logo, (0, logo_y), logo)
            logo_offset_x = new_w
        except Exception as e:
            log.warning(f"No se pudo cargar logo: {e}")

    text_x = logo_offset_x + int(LOGO_GAP * RENDER_SCALE)
    lines = data.text_lines()
    line_h = int(font_size * _LINE_HEIGHT_FACTOR)
    total_h = len(lines) * line_h
    start_y = max(0, (H - total_h) // 2)

    for i, line in enumerate(lines):
        draw.text((text_x, start_y + i * line_h), line, fill=(0, 0, 0, 255), font=font)


def _render_visto_bueno(
    draw: ImageDraw.ImageDraw,
    img: Image.Image,
    data: StampData,
    W: int,
    H: int,
    font: ImageFont.FreeTypeFont,
    font_size: int,
    logo_path: str,
) -> None:
    logo_h_px = int(35.0 * RENDER_SCALE)
    logo_y_offset = 0

    if logo_path:
        try:
            logo = Image.open(logo_path).convert("RGBA")
            scale = logo_h_px / logo.height
            new_w = int(logo.width * scale)
            new_h = int(logo.height * scale)
            logo = logo.resize((new_w, new_h), Image.LANCZOS)
            logo_x = max(0, (W - new_w) // 2)
            img.paste(logo, (logo_x, 0), logo)
            logo_y_offset = new_h
        except Exception as e:
            log.warning(f"No se pudo cargar logo VB: {e}")

    lines = data.text_lines_vb()
    line_h = int(font_size * _LINE_HEIGHT_FACTOR)
    gap_px = int(LOGO_GAP_VB * RENDER_SCALE)
    text_y = logo_y_offset + gap_px

    for i, line in enumerate(lines):
        draw.text((0, text_y + i * line_h), line, fill=(0, 0, 0, 255), font=font)


def _transparent_png() -> bytes:
    img = Image.new("RGBA", (1, 1), (0, 0, 0, 0))
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()
