"""Stamp data models and text-wrapping logic.

Mirrors Go's internal/signature/stamper/stamp.go.
"""
from __future__ import annotations

import textwrap
from dataclasses import dataclass, field
from datetime import datetime

_MAX_CHARS = 35  # same as Go's maxCharsPerLine
_MAX_CHARS_VB = 26  # shorter lines for VB stamp to fit margins


@dataclass
class StampData:
    nombre_completo: str
    dni: str
    cargo: str
    ruc: str
    motivo: str
    lugar: str
    fecha: datetime
    logo_path: str = ""
    logo_url: str = ""
    visto_bueno: bool = False
    stamp_x: float = 0.0
    stamp_y: float = 0.0
    pages: list[int] = field(default_factory=list)
    # Posición (1-based) del revisor en la lista de V°B°: con posición por
    # defecto, el sello va a su slot fijo en vez de apilarse dinámicamente.
    vb_orden: int = 0
    # Membrete stamp extras (only used when building membrete stamp)
    lugar_y_fecha: str = ""
    nombre_doc: str = ""
    # membrete_solo: firma cuya apariencia visible es SOLO el membrete
    # (nombre_doc + lugar_y_fecha), sin logo ni bloque "Firmado digitalmente
    # por...". Se usa para la "firma del Numerador" en resoluciones: es una
    # firma PAdES real (incremental → no invalida VBs/firmas previas) pero
    # solo pinta el número del documento y el lugar/fecha, ubicable con
    # stamp_x/stamp_y como una firma avanzada.
    membrete_solo: bool = False

    def text_lines_membrete(self) -> list[str]:
        """Líneas del sello membrete_solo: nombre_doc (arriba) + lugar_y_fecha."""
        out: list[str] = []
        if self.nombre_doc:
            out.append(self.nombre_doc)
        if self.lugar_y_fecha:
            out.append(self.lugar_y_fecha)
        return out or ["-"]

    def text_lines(self) -> list[str]:
        raw = [f"Firmado digitalmente por {self.nombre_completo}"]
        if self.cargo:
            raw.append(f"Cargo: {self.cargo}")
        raw.append(f"Motivo: {self.motivo}")
        raw.append(f"Fecha: {self.fecha.strftime('%d.%m.%Y %H:%M:%S %z')}")
        result: list[str] = []
        for line in raw:
            result.extend(textwrap.wrap(line, width=_MAX_CHARS) or [line])
        return result

    def text_lines_vb(self) -> list[str]:
        words = self.nombre_completo.split()
        first_apellido = words[0] if words else self.nombre_completo
        rest_nombre = " ".join(words[1:]) if len(words) > 1 else ""

        first_line = f"Firmado digitalmente por {first_apellido}"
        # All subsequent lines wrap at the same width as the first line
        wrap_w = max(len(first_line), _MAX_CHARS_VB)

        result = [first_line]
        # Remaining name wraps at _MAX_CHARS_VB; motivo/fecha wrap at first-line width
        if rest_nombre:
            result.extend(textwrap.wrap(rest_nombre, width=_MAX_CHARS_VB) or [rest_nombre])
        for line in [f"Motivo: {self.motivo}", f"Fecha: {self.fecha.strftime('%d.%m.%Y %H:%M:%S %z')}"]:
            result.extend(textwrap.wrap(line, width=wrap_w) or [line])
        return result


@dataclass
class StampBounds:
    lower_left_x: float
    lower_left_y: float
    upper_right_x: float
    upper_right_y: float
    # Page's /Rotate value (0, 90, 180 or 270) at the time the bounds were
    # computed. The box coordinates above are always in raw (unrotated)
    # MediaBox space; `rotate` tells the stamp renderer how much to
    # counter-rotate the drawn content so it appears upright once the PDF
    # viewer applies the page's own rotation.
    rotate: int = 0

    def as_tuple(self) -> tuple[float, float, float, float]:
        return (self.lower_left_x, self.lower_left_y, self.upper_right_x, self.upper_right_y)
