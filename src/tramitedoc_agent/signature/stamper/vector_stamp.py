"""Build a pyHanko TextStampStyle that renders text as vector PDF content.

Text uses Helvetica (PDF standard Type1 font, WinAnsiEncoding) rendered via
simple Tj operators — no HarfBuzz shaping, no complex positioning, no
embedding required.  WinAnsiEncoding covers all Spanish accented characters.

The logo is embedded as a high-resolution raster PNG so it also looks crisp.
"""
from __future__ import annotations

import os
from pathlib import Path

from PIL import Image

from .models import StampData, StampBounds
from ...config import (
    LOGO_SIZE, LOGO_GAP, LOGO_GAP_VB,
    get_assets_path,
    HORIZONTAL_LOGO, VERTICAL_LOGO,
)
from ...logger import get_logger

log = get_logger()

_LOGO_W_PT = 25.0               # horizontal stamp logo width (pt)
_LOGO_H_PT = 30.0               # visto-bueno stamp logo height (pt)
_FONT_SIZE_H = 6                # pt – horizontal stamp
_FONT_SIZE_VB = 5               # pt – visto bueno stamp
_LOGO_HIRES = 6.0               # px-per-pt for logo embedding (720 DPI equivalent)


def _resolve_logo_path(data: StampData) -> str:
    if data.logo_path and os.path.exists(data.logo_path):
        return data.logo_path
    logo_file = VERTICAL_LOGO if data.visto_bueno else HORIZONTAL_LOGO
    candidate = Path(get_assets_path()) / logo_file
    if candidate.exists():
        return str(candidate)
    return ""


def _load_logo_hires(
    logo_path: str,
    target_w_pt: float | None,
    target_h_pt: float | None,
) -> tuple[Image.Image, float, float] | None:
    """
    Load the logo and return (pil_image, display_w_pt, display_h_pt).

    The PIL image is scaled to _LOGO_HIRES × the display dimensions so that
    when pyHanko embeds it at 'display_w_pt × display_h_pt' user units the
    effective DPI is _LOGO_HIRES × 72.  This gives a crisp logo without
    changing the stamp layout.
    """
    if not logo_path:
        return None
    try:
        img = Image.open(logo_path).convert("RGBA")
        if target_w_pt is not None:
            factor = target_w_pt / img.width
        else:
            assert target_h_pt is not None
            factor = target_h_pt / img.height

        display_w = img.width * factor
        display_h = img.height * factor

        hires_w = max(1, int(display_w * _LOGO_HIRES))
        hires_h = max(1, int(display_h * _LOGO_HIRES))
        hires_img = img.resize((hires_w, hires_h), Image.LANCZOS)
        return hires_img, display_w, display_h
    except Exception as exc:
        log.warning(f"No se pudo cargar logo para stamp vectorial: {exc}")
        return None


def _rotation_cm(rotate: int, logical_w: float, logical_h: float) -> bytes:
    """
    Content-stream `cm` operator that counter-rotates stamp content so it
    reads upright once the PDF viewer applies the page's own `/Rotate`.

    Annotation appearances are drawn in raw (unrotated) MediaBox space, but
    viewers rotate the whole page — content and annotations alike — by
    `/Rotate` degrees for display. Regular page content compensates for this
    by being drawn pre-rotated in the opposite direction; we do the same
    here so our stamp doesn't end up sideways on rotated (e.g. landscape)
    pages. `logical_w`/`logical_h` are the stamp's *display*-space (upright)
    dimensions, i.e. what its width/height would be if the page had
    `/Rotate 0`.
    """
    if rotate == 90:
        return b'0 1 -1 0 %s 0 cm' % _fnum(logical_h)
    if rotate == 180:
        return b'-1 0 0 -1 %s %s cm' % (_fnum(logical_w), _fnum(logical_h))
    if rotate == 270:
        return b'0 -1 1 0 0 %s cm' % _fnum(logical_w)
    return b''


def _fnum(value: float) -> bytes:
    return ("%.4f" % value).encode("ascii")


def _rotated_stamp_class(stamp_cls, rotate: int):
    """
    Build a subclass of `stamp_cls` (a pyHanko `BaseStamp` subclass, e.g.
    `TextStamp`) whose `render()` output is wrapped with the counter-rotation
    from `_rotation_cm`.

    Content layout (alignment, margins, background positioning) is computed
    against the stamp's *display*-space box — exactly as it would be on an
    unrotated page — by temporarily swapping in a width/height-swapped
    `BoxConstraints` while the normal rendering logic runs; only the final
    assembled content stream is rotated to fit the real (raw) annotation box.
    """
    from pyhanko.pdf_utils.layout import BoxConstraints

    class _RotatedStamp(stamp_cls):
        def render(self):
            raw_box = self.box
            if rotate in (90, 270):
                logical_box = BoxConstraints(width=raw_box.height, height=raw_box.width)
            else:
                logical_box = raw_box
            self.box = logical_box
            try:
                content = super().render()
            finally:
                self.box = raw_box
            prefix = _rotation_cm(rotate, logical_box.width, logical_box.height)
            if not prefix:
                return content
            return b'q ' + prefix + b' ' + content + b' Q'

    return _RotatedStamp


def _apply_rotation(style, rotate: int):
    """Return `style` unchanged if rotate is 0, otherwise a rotation-aware clone
    whose `create_stamp()` produces a counter-rotated stamp (see
    `_rotated_stamp_class`).

    Only `TextStampStyle` (which always builds a `pyhanko.stamp.TextStamp`
    instance) is supported; that's the only style this module produces.
    """
    if rotate not in (90, 180, 270):
        return style
    from dataclasses import dataclass, fields
    from pyhanko.stamp import TextStamp

    base_style_cls = type(style)
    rotated_stamp_cls = _rotated_stamp_class(TextStamp, rotate)

    @dataclass(frozen=True)
    class _RotatedStyle(base_style_cls):
        def create_stamp(self, writer, box, text_params):
            return rotated_stamp_cls(
                writer=writer, style=self, box=box, text_params=text_params,
            )

    kwargs = {f.name: getattr(style, f.name) for f in fields(style)}
    return _RotatedStyle(**kwargs)


def _font_factory():
    """
    Return a SimpleFontEngineFactory for Helvetica (PDF standard Type1 font).

    Helvetica renders as crisp vector text via simple Tj operators — no HarfBuzz
    shaping, no complex positioning, no CID-width mismatch.  WinAnsiEncoding
    covers all Spanish accented characters (á é í ó ú ñ ü).
    avg_width=0.55 is used only for layout-box width estimation; the PDF viewer
    uses Helvetica's own metrics for actual glyph advances.
    """
    from pyhanko.pdf_utils.font.basic import SimpleFontEngineFactory
    return SimpleFontEngineFactory('Helvetica', 0.55)


def _membrete_solo_style(data: StampData):
    """
    Sello "solo membrete" del Numerador (nombre_doc + lugar_y_fecha, sin logo
    ni bloque de firma), construido con la misma API estándar de pyHanko
    (TextStampStyle) que usa el resto de sellos del sistema.

    Antes esto se armaba con un AppearanceContent hecho a mano (raw content
    stream, ver membrete_stamp.py) que producía un PDF estructuralmente
    inválido para lectores estrictos (ej. Firma ONPE: "Document does not
    contain any pages") aunque se viera bien en Chrome/Adobe. TextStampStyle
    es el mismo camino ya probado por la firma normal y el V°B°, que sí abren
    sin problema en cualquier lector.
    """
    from pyhanko.stamp import TextStampStyle
    from pyhanko.pdf_utils.text import TextBoxStyle
    from pyhanko.pdf_utils.layout import SimpleBoxLayoutRule, Margins, AxisAlignment
    from pyhanko.pdf_utils.font.basic import SimpleFontEngineFactory

    font_size = 11
    leading = 14

    lines = data.text_lines_membrete()
    stamp_text = "\n".join(lines).replace("%", "%%")

    no_margin_layout = SimpleBoxLayoutRule(
        x_align=AxisAlignment.ALIGN_MIN,
        y_align=AxisAlignment.ALIGN_MID,
        margins=Margins(),
    )

    text_style = TextBoxStyle(
        font=SimpleFontEngineFactory('Helvetica-Bold', 0.6),
        font_size=font_size,
        leading=leading,
        text_color=(0.0, 0.0, 0.0),
        box_layout_rule=no_margin_layout,
    )

    return TextStampStyle(
        stamp_text=stamp_text,
        text_box_style=text_style,
        inner_content_layout=no_margin_layout,
        background=None,
        background_opacity=1.0,
        border_width=0,
    )


def build_vector_stamp_style(data: StampData, bounds: StampBounds):
    """
    Return a TextStampStyle whose text is drawn as vector PDF Type1 content
    (Helvetica, WinAnsiEncoding).  The logo is embedded as a high-resolution
    raster PNG so it also looks crisp.
    """
    if data.membrete_solo:
        # Igual que el membrete normal, no pasa por _apply_rotation (páginas
        # rotadas no soportadas).
        return _membrete_solo_style(data)
    logo_path = _resolve_logo_path(data)
    if data.visto_bueno:
        style = _vb_style(data, logo_path)
    else:
        style = _horizontal_style(data, logo_path)
    return _apply_rotation(style, bounds.rotate)


# ---------------------------------------------------------------------------
# Horizontal stamp  (logo left | text right)
# ---------------------------------------------------------------------------

def _horizontal_style(data: StampData, logo_path: str):
    from pyhanko.stamp import TextStampStyle
    from pyhanko.pdf_utils.text import TextBoxStyle
    from pyhanko.pdf_utils.layout import SimpleBoxLayoutRule, Margins, AxisAlignment, BoxConstraints
    from pyhanko.pdf_utils.images import PdfImage

    font_size = _FONT_SIZE_H
    leading = max(font_size + 1, round(font_size * 1.15))

    lines = data.text_lines()
    stamp_text = "\n".join(lines).replace("%", "%%")

    bg = None
    logo_w_pts = 0.0
    if logo_path:
        result = _load_logo_hires(logo_path, target_w_pt=_LOGO_W_PT, target_h_pt=None)
        if result is not None:
            pil_logo, disp_w, disp_h = result
            bg = PdfImage(pil_logo, box=BoxConstraints(width=disp_w, height=disp_h))
            logo_w_pts = disp_w

    text_left = int(logo_w_pts + LOGO_GAP) if logo_w_pts > 0 else int(LOGO_GAP)

    # Sin margen interno para evitar el DEFAULT_TEXT_BOX_MARGIN=10pt de pyHanko
    no_margin_layout = SimpleBoxLayoutRule(
        x_align=AxisAlignment.ALIGN_MIN,
        y_align=AxisAlignment.ALIGN_MID,
        margins=Margins(),
    )

    text_style = TextBoxStyle(
        font=_font_factory(),
        font_size=font_size,
        leading=leading,
        text_color=(0.0, 0.0, 0.0),
        box_layout_rule=no_margin_layout,
    )

    return TextStampStyle(
        stamp_text=stamp_text,
        text_box_style=text_style,
        inner_content_layout=SimpleBoxLayoutRule(
            x_align=AxisAlignment.ALIGN_MIN,
            y_align=AxisAlignment.ALIGN_MID,
            margins=Margins(left=text_left),
        ),
        background=bg,
        background_layout=SimpleBoxLayoutRule(
            x_align=AxisAlignment.ALIGN_MIN,
            y_align=AxisAlignment.ALIGN_MID,
            margins=Margins(),
        ),
        background_opacity=1.0,
        border_width=0,
    )


# ---------------------------------------------------------------------------
# Visto Bueno stamp  (logo top | text bottom)
# ---------------------------------------------------------------------------

def _vb_style(data: StampData, logo_path: str):
    from pyhanko.stamp import TextStampStyle
    from pyhanko.pdf_utils.text import TextBoxStyle
    from pyhanko.pdf_utils.layout import SimpleBoxLayoutRule, Margins, AxisAlignment, BoxConstraints
    from pyhanko.pdf_utils.images import PdfImage

    font_size = _FONT_SIZE_VB
    leading = max(font_size + 1, round(font_size * 1.15))

    lines = data.text_lines_vb()
    stamp_text = "\n".join(lines).replace("%", "%%")

    bg = None
    if logo_path:
        result = _load_logo_hires(logo_path, target_w_pt=None, target_h_pt=_LOGO_H_PT)
        if result is not None:
            pil_logo, disp_w, disp_h = result
            bg = PdfImage(pil_logo, box=BoxConstraints(width=disp_w, height=disp_h))

    no_margin_layout = SimpleBoxLayoutRule(
        x_align=AxisAlignment.ALIGN_MIN,
        y_align=AxisAlignment.ALIGN_MIN,
        margins=Margins(),
    )

    text_style = TextBoxStyle(
        font=_font_factory(),
        font_size=font_size,
        leading=leading,
        text_color=(0.0, 0.0, 0.0),
        box_layout_rule=no_margin_layout,
    )

    return TextStampStyle(
        stamp_text=stamp_text,
        text_box_style=text_style,
        inner_content_layout=SimpleBoxLayoutRule(
            x_align=AxisAlignment.ALIGN_MIN,
            y_align=AxisAlignment.ALIGN_MIN,
            margins=Margins(),
        ),
        background=bg,
        # logo: centered horizontally, pinned to top
        background_layout=SimpleBoxLayoutRule(
            x_align=AxisAlignment.ALIGN_MID,
            y_align=AxisAlignment.ALIGN_MAX,
            margins=Margins(),
        ),
        background_opacity=1.0,
        border_width=0,
    )
