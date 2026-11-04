"""Calculate stamp bounds from page dimensions.

Mirrors Go's internal/signature/stamper/inject.go (CalculateBounds).
The actual PDF stamping is handled by pdf_signer.py via pyHanko's
signature appearance rather than injecting a separate watermark.
"""
from __future__ import annotations

from .models import StampData, StampBounds
from ...config import (
    LOGO_SIZE, LOGO_GAP, LOGO_GAP_VB, RENDER_SCALE,
    DEFAULT_STAMP_X, DEFAULT_STAMP_Y,
    DEFAULT_VB_STAMP_X, DEFAULT_VB_STAMP_Y,
    get_font_path,
)

_CHARS_PER_PT   = 3.3   # 6pt Helvetica × 0.55 char-width factor
_LINE_HEIGHT_PT = 8.0   # 6pt font + 2pt leading
_FONT_SIZE_PT   = 6.0   # normal stamp

# Sello "solo membrete" del Numerador. La caja debe ser lo bastante alta y
# ancha para que MembreteStamp (modo solo) dibuje nombre_doc (12pt bold) +
# lugar_y_fecha (10pt) sin recortarse.
_MEMBRETE_LINE_H_PT    = 18.0        # alto por "renglón" (incluye holgura)
_MEMBRETE_CHARS_PER_PT = 12.0 * 0.6  # ancho aprox. por carácter (12pt bold)
_FONT_SIZE_VB_PT = 5.0  # visto bueno stamp
_LINE_HEIGHT_FACTOR = 1.15
_LOGO_W_PT      = 25.0  # debe coincidir con vector_stamp._LOGO_W_PT
from ...logger import get_logger

log = get_logger()


def _get_pdf_dimensions(pdf_path: str) -> tuple[float, float]:
    """Return (width_pt, height_pt) of the first page. Defaults to A4."""
    try:
        from pyhanko.pdf_utils.reader import PdfFileReader
        with open(pdf_path, "rb") as f:
            reader = PdfFileReader(f, strict=False)
            if reader.root['/Pages']['/Count'] > 0:
                page_ref, _ = reader.find_page_for_modification(0)
                page = page_ref.get_object()
                pagetree = page
                while True:
                    try:
                        mb = pagetree['/MediaBox']
                        break
                    except KeyError:
                        pagetree = pagetree['/Parent']
                w = float(mb[2]) - float(mb[0])
                h = float(mb[3]) - float(mb[1])
                return w, h
    except Exception as e:
        log.warning(f"No se pudo leer dimensiones del PDF ({e}). Usando A4.")
    return 595.0, 842.0


def _get_page_rotate(pdf_path: str, page_index: int = 0) -> int:
    """Return the page's /Rotate value, normalized to {0, 90, 180, 270}."""
    try:
        from pyhanko.pdf_utils.reader import PdfFileReader
        with open(pdf_path, "rb") as f:
            reader = PdfFileReader(f, strict=False)
            if reader.root['/Pages']['/Count'] <= page_index:
                return 0
            page_ref, _ = reader.find_page_for_modification(page_index)
            pagetree = page_ref.get_object()
            while True:
                try:
                    rotate = int(pagetree['/Rotate'])
                    break
                except KeyError:
                    if '/Parent' not in pagetree:
                        return 0
                    pagetree = pagetree['/Parent']
            rotate %= 360
            return rotate if rotate in (0, 90, 180, 270) else 0
    except Exception as e:
        log.warning(f"No se pudo leer /Rotate del PDF ({e}). Asumiendo 0.")
        return 0


def _corner_forward(x: float, y: float, raw_w: float, raw_h: float, rotate: int) -> tuple[float, float]:
    """Map a point in raw (unrotated) page space to display (viewer) space."""
    if rotate == 90:
        return y, raw_w - x
    if rotate == 180:
        return raw_w - x, raw_h - y
    if rotate == 270:
        return raw_h - y, x
    return x, y


def _corner_inverse(xd: float, yd: float, raw_w: float, raw_h: float, rotate: int) -> tuple[float, float]:
    """Map a point in display (viewer) space back to raw (unrotated) page space."""
    if rotate == 90:
        return raw_w - yd, xd
    if rotate == 180:
        return raw_w - xd, raw_h - yd
    if rotate == 270:
        return yd, raw_h - xd
    return xd, yd


def _raw_box_to_display(
    llx: float, lly: float, urx: float, ury: float, raw_w: float, raw_h: float, rotate: int,
) -> tuple[float, float, float, float]:
    if rotate == 0:
        return llx, lly, urx, ury
    pts = [
        _corner_forward(x, y, raw_w, raw_h, rotate)
        for x, y in ((llx, lly), (urx, lly), (llx, ury), (urx, ury))
    ]
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return min(xs), min(ys), max(xs), max(ys)


def _display_box_to_raw(
    xd0: float, yd0: float, xd1: float, yd1: float, raw_w: float, raw_h: float, rotate: int,
) -> tuple[float, float, float, float]:
    if rotate == 0:
        return xd0, yd0, xd1, yd1
    pts = [
        _corner_inverse(xd, yd, raw_w, raw_h, rotate)
        for xd, yd in ((xd0, yd0), (xd1, yd0), (xd0, yd1), (xd1, yd1))
    ]
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return min(xs), min(ys), max(xs), max(ys)


_PYHANKO_AVG_WIDTH = 0.55    # debe coincidir con vector_stamp._font_factory
_FALLBACK_AVG_WIDTH = 0.6    # estimación conservadora si no hay fuente para medir


def _get_text_bounds_vb(font_path: str, lines: list[str], font_size_pt: float) -> tuple[float, float, float]:
    """Return (text_width_pt, block_h_pt, line_h_pt) measuring actual rendered text.

    El ancho nunca queda por debajo de lo que pyhanko estima al maquetar el
    texto (avg_width × tamaño × caracteres): si la caja fuera más angosta,
    pyhanko encoge todo el texto del sello (SHRINK_TO_FIT) para que entre.
    """
    from PIL import ImageFont
    font_size = int(font_size_pt * RENDER_SCALE)
    try:
        font = ImageFont.truetype(font_path, font_size)
    except Exception as e:
        # Sin la fuente no se mide con load_default() (≈ la mitad de ancho,
        # encogía el sello): se usa una estimación por caracteres.
        log.warning(f"No se pudo cargar la fuente {font_path} ({e}); se estima el ancho del V°B°.")
        font = None

    max_w = 0.0
    for line in lines:
        if font is not None:
            bbox = font.getbbox(line)
            w = (bbox[2] - bbox[0]) / RENDER_SCALE
        else:
            w = _FALLBACK_AVG_WIDTH * font_size_pt * len(line)
        w = max(w, _PYHANKO_AVG_WIDTH * font_size_pt * len(line))
        if w > max_w:
            max_w = w

    line_h_pt = font_size_pt * _LINE_HEIGHT_FACTOR
    block_h = len(lines) * line_h_pt
    return max_w, block_h, line_h_pt


_VB_GAP_PT = 5.0  # separación entre stamps VB apilados
# Alto fijo de cada slot VB (vb_orden): cubre el sello más alto posible
# (~6 líneas de texto a 5pt + logo 30pt + gap) para que slots vecinos nunca
# se solapen sin importar la longitud del nombre de cada revisor.
_VB_SLOT_H_PT = 70.0


def _get_highest_vb_stamp_upper_y(
    pdf_path: str, disp_page_w: float, target_x: float, target_width: float,
    raw_w: float, raw_h: float, rotate: int,
) -> float | None:
    """Devuelve el upper_right_y (en espacio de visualización) del stamp VB más alto
    que comparte la misma zona horizontal que el nuevo stamp (borde superior del
    stamp más arriba en esa columna).

    Solo se considera "apilable" un VB existente si se solapa horizontalmente con la
    posición del nuevo stamp; un VB colocado en una ubicación distinta no debe forzar
    su y sobre uno ya existente en otra columna de la página.

    Los `/Rect` existentes están siempre en espacio de página sin rotar (RAW), así que
    se transforman a espacio de visualización (display) antes de compararlos, usando
    la misma convención que el resto de esta función para `target_x`/`target_width`.
    """
    try:
        from pyhanko.pdf_utils.reader import PdfFileReader
        with open(pdf_path, "rb") as f:
            reader = PdfFileReader(f, strict=False)
            root = reader.root
            if '/AcroForm' not in root:
                return None
            acroform = root['/AcroForm']
            if '/Fields' not in acroform:
                return None
            vb_threshold = disp_page_w * 0.4
            target_x1, target_x2 = target_x, target_x + target_width
            max_upper_y: float | None = None
            for ref in acroform['/Fields']:
                field = ref.get_object()
                if field.get('/FT') != '/Sig':
                    continue
                rect = field.get('/Rect')
                if rect is None:
                    continue
                t = field.get('/T')
                name = str(t) if t is not None else ""
                r_llx, r_lly, r_urx, r_ury = (float(rect[i]) for i in range(4))
                llx, lly, urx, ury = _raw_box_to_display(
                    r_llx, r_lly, r_urx, r_ury, raw_w, raw_h, rotate,
                )
                # VB by name (VistoDigital legacy or VistoBueno old naming),
                # or by left-side position if not a named FirmaDigital field
                is_vb = name.startswith('VistoDigital') or name.startswith('VistoBueno') or (
                    not name.startswith('FirmaDigital') and llx < vb_threshold
                )
                if not is_vb:
                    continue
                # Solo apilar si el VB existente se solapa horizontalmente con el nuevo
                overlaps = llx < target_x2 and urx > target_x1
                if not overlaps:
                    continue
                if max_upper_y is None or ury > max_upper_y:
                    max_upper_y = ury
            return max_upper_y
    except Exception as e:
        log.warning(f"No se pudieron leer stamps VB existentes: {e}")
        return None


def calculate_bounds(pdf_path: str, data: StampData) -> StampBounds:
    """Calculate the stamp bounding box in PDF point coordinates.

    All position math (stamp_x/stamp_y percentages, VB stacking) is done in
    *display* space, i.e. the page dimensions as the viewer actually shows
    them once the page's `/Rotate` is applied. The resulting box is then
    converted back into raw (unrotated) MediaBox space, since that's what
    annotation `/Rect` entries always use. `bounds.rotate` tells the stamp
    renderer how to counter-rotate the drawn content to match.
    """
    raw_w, raw_h = _get_pdf_dimensions(pdf_path)
    rotate = _get_page_rotate(pdf_path)
    disp_w, disp_h = (raw_h, raw_w) if rotate in (90, 270) else (raw_w, raw_h)

    stamp_x = data.stamp_x
    stamp_y = data.stamp_y
    is_default_pos = stamp_x == 0.0 and stamp_y == 0.0
    if is_default_pos:
        if data.visto_bueno:
            stamp_x, stamp_y = DEFAULT_VB_STAMP_X, DEFAULT_VB_STAMP_Y
        else:
            stamp_x, stamp_y = DEFAULT_STAMP_X, DEFAULT_STAMP_Y

    logo_h_pt = 30.0               # debe coincidir con vector_stamp._LOGO_H_PT
    logo_size_pt = _LOGO_W_PT
    font_size_pt = _FONT_SIZE_PT
    gap_pt = LOGO_GAP_VB

    if data.membrete_solo:
        # Sello "solo membrete" (Numerador): nombre_doc + lugar_y_fecha, sin logo.
        # Caja con un renglón extra de holgura para que MembreteStamp (modo solo)
        # dibuje todo sin recortarse.
        lines   = data.text_lines_membrete()
        block_h = (len(lines) + 1) * _MEMBRETE_LINE_H_PT
        x_abs   = stamp_x * disp_w
        y_abs   = disp_h - (stamp_y * disp_h) - block_h
        max_len = max((len(l) for l in lines), default=0)
        # +1 carácter de holgura: el ancho de caja es max_len * _MEMBRETE_CHARS_PER_PT
        # y _wrap_nombre() hace el cálculo inverso (box_width / _MEMBRETE_CHARS_PER_PT)
        # para decidir cuántos caracteres caben por línea — sin margen, un redondeo de
        # punto flotante en ese viaje de ida y vuelta puede truncar 1 carácter por debajo
        # de max_len y partir la línea justo después de un prefijo corto como "N°".
        text_w  = max((max_len + 1) * _MEMBRETE_CHARS_PER_PT, 160.0)
        llx, lly, urx, ury = _display_box_to_raw(
            x_abs, y_abs, x_abs + text_w, y_abs + block_h, raw_w, raw_h, rotate,
        )
        return StampBounds(
            lower_left_x=llx, lower_left_y=lly,
            upper_right_x=urx, upper_right_y=ury, rotate=rotate,
        )

    if data.visto_bueno:
        lines = data.text_lines_vb()
        font_path = get_font_path()
        text_w, block_h, line_h_pt = _get_text_bounds_vb(font_path, lines, _FONT_SIZE_VB_PT)

        stamp_h = block_h + logo_h_pt + gap_pt
        x_abs   = stamp_x * disp_w
        total_width = max(logo_size_pt, text_w)

        y_abs_intended = disp_h - (stamp_y * disp_h) - stamp_h
        if data.vb_orden > 0 and is_default_pos:
            # Slot fijo según el orden de la lista de V°B°: cada revisor puede
            # firmar en cualquier momento y su sello cae siempre en la misma
            # posición (slot 1 abajo, los siguientes hacia arriba), sin depender
            # de qué VBs ya existan en el PDF.
            slot_base_y = disp_h - (stamp_y * disp_h) - _VB_SLOT_H_PT
            y_abs = slot_base_y + (data.vb_orden - 1) * (_VB_SLOT_H_PT + _VB_GAP_PT)
            log.info(f"VB slot fijo: vb_orden={data.vb_orden}, y={y_abs:.1f}")
            llx, lly, urx, ury = _display_box_to_raw(
                x_abs, y_abs, x_abs + total_width, y_abs + stamp_h, raw_w, raw_h, rotate,
            )
            return StampBounds(
                lower_left_x=llx,
                lower_left_y=lly,
                upper_right_x=urx,
                upper_right_y=ury,
                rotate=rotate,
            )

        existing_y = _get_highest_vb_stamp_upper_y(
            pdf_path, disp_w, x_abs, total_width, raw_w, raw_h, rotate,
        )
        if existing_y is not None and y_abs_intended < existing_y:
            # La posición pedida caería debajo (o encima, colisionando) del VB más alto
            # existente en esa misma columna: apilar justo arriba de él en vez de superponerse.
            y_abs = existing_y + _VB_GAP_PT
            log.info(f"VB apilado: stamp anterior termina en y={existing_y:.1f}, nuevo en y={y_abs:.1f}")
        else:
            y_abs = y_abs_intended

        llx, lly, urx, ury = _display_box_to_raw(
            x_abs, y_abs, x_abs + total_width, y_abs + stamp_h, raw_w, raw_h, rotate,
        )
        return StampBounds(
            lower_left_x=llx,
            lower_left_y=lly,
            upper_right_x=urx,
            upper_right_y=ury,
            rotate=rotate,
        )

    lines = data.text_lines()
    block_h = len(lines) * _LINE_HEIGHT_PT
    x_abs = stamp_x * disp_w
    y_abs = disp_h - (stamp_y * disp_h) - block_h

    max_len = max((len(l) for l in lines), default=0)
    text_width = max_len * _CHARS_PER_PT

    llx, lly, urx, ury = _display_box_to_raw(
        x_abs, y_abs,
        x_abs + _LOGO_W_PT + LOGO_GAP + text_width, y_abs + block_h,
        raw_w, raw_h, rotate,
    )
    return StampBounds(
        lower_left_x=llx,
        lower_left_y=lly,
        upper_right_x=urx,
        upper_right_y=ury,
        rotate=rotate,
    )


def get_page_count(pdf_path: str) -> int:
    try:
        from pyhanko.pdf_utils.reader import PdfFileReader
        with open(pdf_path, "rb") as f:
            reader = PdfFileReader(f, strict=False)
            return reader.root['/Pages']['/Count']
    except Exception as e:
        raise RuntimeError(f"No se pudo contar páginas de {pdf_path}: {e}") from e
