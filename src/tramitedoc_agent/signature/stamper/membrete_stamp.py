"""Membrete stamp: transparent overlay at top of page 1, within APA margins.

Stamp box is placed at: x=[72..page_w-72], y=[page_h-72-170..page_h-72]

Layout (y=0 at bottom of stamp box):
  ┌────────────────────────────────────────────────────────────┐  ← stamp top (h=170)
  │                               [logo]  [signer info  6pt]  │
  │                                                             │
  │  [lugar_y_fecha  10pt]   (y≈80 from bottom)                │
  │  [nombre_doc     12pt]   (y≈55 from bottom)                │
  └────────────────────────────────────────────────────────────┘  ← y = 0

No background is drawn, so the document content shows through transparently.
"""
from __future__ import annotations

import os
from pathlib import Path

from PIL import Image

from .models import StampData, StampBounds
from ...config import (
    LOGO_SIZE, LOGO_GAP,
    get_assets_path, HORIZONTAL_LOGO,
)
from ...logger import get_logger

log = get_logger()

_LOGO_W_PT   = 25.0               # pt – logo width
_LOGO_HIRES  = 6.0                # logo rendered at 6px/pt → 432 DPI effective
_SIG_FONT    = 5                  # pt – signer info text
_SIG_LEAD    = 6                  # pt – leading between signer lines
_FECHA_FONT  = 10                 # pt – lugar_y_fecha
_NOMBRE_FONT = 12                 # pt – nombre_doc

# Stamp height: hasta justo debajo de nombre_doc
_STAMP_H = 140.0

# Margen izquierdo: 3cm = 85pt (según márgenes del documento)
_APA_MARGIN   = 85.0
# Márgenes superior y derecho reducidos para acercar el estampado al borde
_TOP_MARGIN   = 10.0
_RIGHT_MARGIN = 28.3

# Offset desde el top del stamp para bajar el bloque logo+firma
_SIG_TOP_OFFSET = 3.0

# Y positions (from bottom of stamp box) for the membrete text baselines.
# Ajustados para mantener la misma posición de página que antes (stamp más corto).
_FECHA_Y    = 30.0
_NOMBRE_Y   = 13.0
_NOMBRE_LEAD = 14.0   # interlineado nombre_doc (12pt bold)


def _wrap_nombre(text: str, box_width: float) -> list[str]:
    """Divide el texto en máximo 2 líneas que caben en box_width."""
    max_chars = max(1, int(box_width / (0.6 * _NOMBRE_FONT)))
    words = text.split()
    lines: list[str] = []
    current = ""
    for word in words:
        # Trunca palabras individuales más largas que max_chars
        if len(word) > max_chars:
            word = word[:max_chars]
        candidate = (current + " " + word).strip()
        if len(candidate) <= max_chars:
            current = candidate
        else:
            if current:
                lines.append(current)
            if len(lines) >= 2:
                break
            current = word
    if current and len(lines) < 2:
        lines.append(current)
    # Garantiza que ninguna línea supere max_chars
    return [l[:max_chars] for l in lines] or [text[:max_chars]]


# ---------------------------------------------------------------------------
# Logo helpers
# ---------------------------------------------------------------------------

def _resolve_logo_path(data: StampData) -> str:
    if data.logo_path and os.path.exists(data.logo_path):
        return data.logo_path
    candidate = Path(get_assets_path()) / HORIZONTAL_LOGO
    if candidate.exists():
        return str(candidate)
    return ""


def _load_logo_hires(
    logo_path: str, target_w_pt: float
) -> tuple[Image.Image, float, float] | None:
    if not logo_path:
        return None
    try:
        img = Image.open(logo_path).convert("RGBA")
        factor = target_w_pt / img.width
        disp_w = img.width * factor
        disp_h = img.height * factor
        hw = max(1, int(disp_w * _LOGO_HIRES))
        hh = max(1, int(disp_h * _LOGO_HIRES))
        return img.resize((hw, hh), Image.LANCZOS), disp_w, disp_h
    except Exception as exc:
        log.warning(f"Logo no cargado para membrete stamp: {exc}")
        return None


# ---------------------------------------------------------------------------
# MembreteStamp — real AppearanceContent subclass
# ---------------------------------------------------------------------------

class MembreteStamp:
    """
    Wraps an AppearanceContent instance built at render time.
    `create_stamp()` returns this object; pyHanko calls apply_appearance() on it.
    """

    def __init__(self, writer, stamp_data: StampData, logo_path: str, box):
        self._writer     = writer
        self._stamp_data = stamp_data
        self._logo_path  = logo_path
        self._box        = box
        self._ac         = self._build_ac()

    def _build_ac(self):
        """Create an AppearanceContent whose render() draws the membrete stamp."""
        from pyhanko.pdf_utils.content import AppearanceContent, ResourceType
        from pyhanko.pdf_utils.images import PdfImage
        from pyhanko.pdf_utils.layout import BoxConstraints
        from pyhanko.pdf_utils.generic import pdf_name
        from pyhanko.pdf_utils.font.basic import SimpleFontEngineFactory

        stamp_data = self._stamp_data
        logo_path  = self._logo_path
        writer     = self._writer
        box        = self._box

        class _AC(AppearanceContent):
            def render(self) -> bytes:
                w = box.width
                h = box.height

                # Fuentes: regular y bold
                hv   = SimpleFontEngineFactory('Helvetica', 0.55).create_font_engine(writer)
                hvb  = SimpleFontEngineFactory('Helvetica-Bold', 0.6).create_font_engine(writer)
                self.set_resource(ResourceType.FONT, pdf_name('/FHv'),  hv.as_resource())
                self.set_resource(ResourceType.FONT, pdf_name('/FHvB'), hvb.as_resource())

                cmds: list[bytes] = [b'q']

                # membrete_solo (firma del Numerador): NO se dibuja el logo ni el
                # bloque "Firmado digitalmente por…" — solo el número + lugar/fecha.
                solo = getattr(stamp_data, "membrete_solo", False)

                # ── Signature block (top right, desplazado _SIG_TOP_OFFSET desde arriba) ──
                sig_lines  = [] if solo else stamp_data.text_lines()
                max_chars  = max((len(l) for l in sig_lines), default=35)
                sig_text_w = max_chars * 0.55 * _SIG_FONT

                logo_result = None if solo else _load_logo_hires(logo_path, _LOGO_W_PT)
                if logo_result:
                    pil_logo, disp_w, disp_h = logo_result
                    logo_img = PdfImage(
                        pil_logo,
                        box=BoxConstraints(width=disp_w, height=disp_h),
                    )
                    logo_img.set_writer(writer)
                    img_ops = logo_img.render()
                    self.import_resources(logo_img.resources)

                    sig_block_w = disp_w + LOGO_GAP + sig_text_w
                    sig_x  = max(w - sig_block_w - 4.0, w * 0.45)
                    logo_y = h - disp_h - _SIG_TOP_OFFSET

                    cmds.append(
                        b'q 1 0 0 1 %g %g cm %b Q'
                        % (sig_x, logo_y, img_ops)
                    )
                    txt_x = sig_x + disp_w + LOGO_GAP
                else:
                    txt_x = w * 0.55

                for i, line in enumerate(sig_lines):
                    line_y = h - _SIG_FONT - _SIG_TOP_OFFSET - i * _SIG_LEAD
                    if line_y < 0:
                        break
                    s = hv.shape(line)
                    cmds.append(
                        b'BT /FHv %g Tf 0 0 0 rg %g %g Td %b ET'
                        % (_SIG_FONT, txt_x, line_y, s.graphics_ops)
                    )

                # ── Membrete (left side) ──────────────────────────────
                left = 2.0

                nombre_lines = (
                    _wrap_nombre(stamp_data.nombre_doc, w) if stamp_data.nombre_doc else []
                )

                if solo:
                    # membrete_solo: caja ubicable, normalmente baja (~40pt). Se
                    # dibuja desde ARRIBA de la caja: nombre_doc (bold) y debajo
                    # lugar_y_fecha (regular), con offsets pequeños para que
                    # entren en cualquier caja razonable.
                    nfont = _NOMBRE_FONT
                    ffont = _FECHA_FONT
                    y_nombre = h - nfont - 1.0
                    for i, line in enumerate(nombre_lines):
                        yy = y_nombre - i * (nfont + 2.0)
                        s = hvb.shape(line)
                        cmds.append(
                            b'BT /FHvB %g Tf 0 0 0 rg %g %g Td %b ET'
                            % (nfont, left, yy, s.graphics_ops)
                        )
                    if stamp_data.lugar_y_fecha:
                        yy = y_nombre - max(len(nombre_lines), 1) * (nfont + 2.0) - 1.0
                        s = hv.shape(stamp_data.lugar_y_fecha)
                        cmds.append(
                            b'BT /FHv %g Tf 0 0 0 rg %g %g Td %b ET'
                            % (ffont, left, yy, s.graphics_ops)
                        )
                    cmds.append(b'Q')
                    return b' '.join(cmds)

                nombre_base_y = _NOMBRE_Y  # y de la línea inferior
                nombre_top_y  = _NOMBRE_Y + (len(nombre_lines) - 1) * _NOMBRE_LEAD

                # fecha siempre a la misma distancia por encima de la línea superior de nombre
                fecha_y = nombre_top_y + (_FECHA_Y - _NOMBRE_Y)

                if stamp_data.lugar_y_fecha:
                    s = hv.shape(stamp_data.lugar_y_fecha)
                    cmds.append(
                        b'BT /FHv %g Tf 0 0 0 rg %g %g Td %b ET'
                        % (_FECHA_FONT, left, fecha_y, s.graphics_ops)
                    )

                for i, line in enumerate(nombre_lines):
                    # línea 0 (primera visual) → arriba; línea 1 → abajo
                    y = nombre_top_y - i * _NOMBRE_LEAD
                    s = hvb.shape(line)
                    cmds.append(
                        b'BT /FHvB %g Tf 0 0 0 rg %g %g Td %b ET'
                        % (_NOMBRE_FONT, left, y, s.graphics_ops)
                    )

                cmds.append(b'Q')
                return b' '.join(cmds)

        ac = _AC.__new__(_AC)
        from pyhanko.pdf_utils.content import AppearanceContent
        AppearanceContent.__init__(ac, writer=writer, box=box)
        return ac

    # ── duck-typed protocol expected by pyHanko's SigAppearanceSetup ──

    def apply_appearance(self, annot_dict):
        self._ac.apply_appearance(annot_dict)


# ---------------------------------------------------------------------------
# MembreteStampStyle — duck-typed style (not a BaseStampStyle subclass)
# ---------------------------------------------------------------------------

class MembreteStampStyle:
    """
    Minimal stamp style: only create_stamp() is needed by pyHanko's PdfSigner.
    """

    def __init__(self, stamp_data: StampData, logo_path: str):
        self._stamp_data = stamp_data
        self._logo_path  = logo_path

    def create_stamp(self, writer, box, text_params):
        return MembreteStamp(
            writer=writer,
            stamp_data=self._stamp_data,
            logo_path=self._logo_path,
            box=box,
        )


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------

def build_membrete_stamp_style(data: StampData) -> MembreteStampStyle:
    return MembreteStampStyle(stamp_data=data, logo_path=_resolve_logo_path(data))


def calculate_membrete_bounds(pdf_path: str) -> StampBounds:
    """Stamp con margen APA izquierdo (72pt), margen superior y derecho reducido (36pt)."""
    from .injector import _get_pdf_dimensions
    page_w, page_h = _get_pdf_dimensions(pdf_path)
    return StampBounds(
        lower_left_x=_APA_MARGIN,
        lower_left_y=page_h - _TOP_MARGIN - _STAMP_H,
        upper_right_x=page_w - _RIGHT_MARGIN,
        upper_right_y=page_h - _TOP_MARGIN,
    )
