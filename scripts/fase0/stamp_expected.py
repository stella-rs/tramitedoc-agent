"""Cajas y líneas de sellos esperadas, con el código REAL del agente Python.

Lo consume crates/td-stamp/tests/python_parity.rs.

Uso:  uv run python scripts/fase0/stamp_expected.py
"""
from __future__ import annotations

import json
import sys
import textwrap
from datetime import datetime, timedelta, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "src"))

from tramitedoc_agent.signature.stamper.injector import calculate_bounds  # noqa: E402
from tramitedoc_agent.signature.stamper.membrete_stamp import calculate_membrete_bounds  # noqa: E402
from tramitedoc_agent.signature.stamper.models import StampData  # noqa: E402

FECHA = datetime(2026, 5, 6, 15, 53, 57, tzinfo=timezone(timedelta(hours=-5)))

PDFS = [
    "pdf/source/a4-1p.pdf",
    "pdf/source/letter-1p.pdf",
    "pdf/source/a4-rotated.pdf",
    "golden/vb[F].pdf",        # un V°B° en la posición por defecto
    "golden/vb-stack[F].pdf",  # dos V°B° apilados
    "golden/a4-default[F].pdf",
]

NAMES = [
    "PRUEBA PEREZ JUAN CARLOS FIR 12345678 hard",
    "TESTER QUISPE MARIA FAU 20123456789 soft",
    "WWWWWWWWWW MMMMMMMMMMMM QQQQQQ FIR 87654321 hard",
    "Ñuflo Peña Íñiguez de los Ángeles Zúñiga FIR 11223344 hard",
]

VARIANTS = [
    dict(),
    dict(cargo="Especialista de Pruebas"),
    dict(cargo="Jefa de Área de Señalización y Control-de-Calidad GG-OTIC", motivo="Doy conformidad — revisión técnica"),
    dict(stamp_x=0.1, stamp_y=0.5),
    dict(visto_bueno=True, motivo="Doy V° B°"),
    dict(visto_bueno=True, motivo="Doy V° B°", stamp_x=0.3, stamp_y=0.2),
    dict(visto_bueno=True, motivo="Doy V° B°", vb_orden=2),
    dict(visto_bueno=True, motivo="Doy V° B°", vb_orden=3, stamp_x=0.4, stamp_y=0.4),
    dict(membrete_solo=True, nombre_doc="RESOLUCIÓN N° 000123-2026-GRA/GG", lugar_y_fecha="Ayacucho, 04 de noviembre del 2026"),
    dict(membrete_solo=True, nombre_doc="X", stamp_x=0.2, stamp_y=0.3),
]

WRAP = [
    ("Firmado digitalmente por PRUEBA PEREZ JUAN CARLOS FIR 12345678 hard", 35),
    ("Cargo: Jefa de Área de Señalización y Control-de-Calidad GG-OTIC", 35),
    ("Motivo: Doy conformidad — revisión técnica", 35),
    ("Fecha: 06.05.2026 15:53:57 -0500", 26),
    ("supercalifragilisticoespialidoso-extraordinario", 12),
    ("a-b c--d ee-ff-gg h-i-j", 5),
    ("  espacios   iniciales y   finales  ", 10),
    ("RESOLUCIÓN N° 000123-2026-GRA/GG-OTIC-ABCDE", 20),
    ("x" * 80, 35),
    ("", 10),
]


def main() -> None:
    cases = []
    for pdf in PDFS:
        for name in NAMES:
            for v in VARIANTS:
                data = StampData(nombre_completo=name, dni="", cargo=v.get("cargo", ""), ruc="",
                                 motivo=v.get("motivo", "Soy el autor del documento"), lugar="Ayacucho, Peru",
                                 fecha=FECHA, visto_bueno=v.get("visto_bueno", False),
                                 stamp_x=v.get("stamp_x", 0.0), stamp_y=v.get("stamp_y", 0.0),
                                 vb_orden=v.get("vb_orden", 0), lugar_y_fecha=v.get("lugar_y_fecha", ""),
                                 nombre_doc=v.get("nombre_doc", ""), membrete_solo=v.get("membrete_solo", False))
                b = calculate_bounds(str(ROOT / "testdata" / pdf), data)
                lines = (data.text_lines_membrete() if data.membrete_solo
                         else data.text_lines_vb() if data.visto_bueno else data.text_lines())
                cases.append({"pdf": pdf, "name": name, "variant": v, "lines": lines,
                              "bounds": [b.lower_left_x, b.lower_left_y, b.upper_right_x, b.upper_right_y],
                              "rotate": b.rotate})
    membrete = {}
    for pdf in PDFS:
        b = calculate_membrete_bounds(str(ROOT / "testdata" / pdf))
        membrete[pdf] = [b.lower_left_x, b.lower_left_y, b.upper_right_x, b.upper_right_y]
    out = {"fecha_unix": int(FECHA.timestamp()), "cases": cases, "membrete": membrete,
           "wrap": [{"text": t, "width": w, "lines": textwrap.wrap(t, width=w)} for t, w in WRAP]}
    (ROOT / "testdata/stamp/expected.json").write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"{len(cases)} cajas, {len(membrete)} membretes, {len(WRAP)} casos de textwrap → testdata/stamp/expected.json")


if __name__ == "__main__":
    main()
