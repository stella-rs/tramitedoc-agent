"""Dataclasses that mirror Go's pkg/models/."""
from __future__ import annotations

from dataclasses import dataclass, field
from datetime import datetime


@dataclass
class Certificate:
    id: str
    subject: str
    issuer: str
    serial_number: str
    not_before: datetime
    not_after: datetime
    common_name: str
    is_valid: bool
    source: str
    dni: str = ""


@dataclass
class SignApp:
    id: str
    name: str
    path: str
    version: str = ""
    is_default: bool = False


@dataclass
class SignRequest:
    """Fields parsed from sign_document payload."""
    url: str
    filename: str
    certificate_id: str
    pin: str
    cargo: str = ""
    ruc: str = ""
    motivo: str = "Firma Digital"
    lugar: str = ""
    logo_url: str = ""
    logo_path: str = ""
    stamp_x: float = 0.0
    stamp_y: float = 0.0
    visto_bueno: bool = False
    # Posición (1-based) del revisor en la lista de V°B° → slot fijo del sello.
    # 0 = apilado dinámico sobre el VB más alto existente (comportamiento previo).
    vb_orden: int = 0
    page_mode: str = "all"
    pages: list[int] = field(default_factory=list)
    lugar_y_fecha: str = ""
    nombre_doc: str = ""
    # Firma "solo membrete" (Numerador de resoluciones): apariencia = únicamente
    # nombre_doc + lugar_y_fecha, sin logo ni bloque de firma. Sigue siendo una
    # firma PAdES real y ubicable (stamp_x/stamp_y).
    membrete_solo: bool = False
    pfx_url: str = ""
    pfx_password: str = ""
    tsa_url: str = ""
    # Identifica qué cliente pidió la firma (Firma GRA Desktop, SGD Web, ...)
    # — se usa para armar el campo PAdES "Ubicación" con trazabilidad técnica,
    # igual al formato de FirmaONPE. No confundir con `lugar`, que sigue
    # siendo el texto de lugar visible en el sello estampado sobre la página.
    client_name: str = ""
    client_version: str = ""
