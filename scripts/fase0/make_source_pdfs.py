"""Genera los PDFs de entrada del corpus golden (testdata/pdf/source/).

Son PDFs sintéticos y pequeños, escritos a mano para controlar exactamente su
estructura. Cubren los casos que el motor PAdES de Rust debe soportar:

  a4-1p.pdf             A4, 1 página
  a4-3p.pdf             A4, 3 páginas (page_mode all/first/last/list)
  letter-1p.pdf         Carta (otro tamaño de página)
  a4-rotated.pdf        página con /Rotate 90 (posición del sello)
  a4-form.pdf           AcroForm con un campo de texto existente
  a4-utf8.pdf           texto con tildes y ñ (WinAnsiEncoding)
  broken-xref.pdf       offsets de xref incorrectos (pyHanko lo acepta con strict=False)

Uso:  uv run python scripts/fase0/make_source_pdfs.py
"""
from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "testdata" / "pdf" / "source"

A4 = (595, 842)
LETTER = (612, 792)


def _content(lines: list[str], height: int) -> bytes:
    ops = ["BT", "/F1 12 Tf", "14 TL", f"72 {height - 72} Td"]
    for line in lines:
        safe = line.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
        ops.append(f"({safe}) Tj T*")
    ops.append("ET")
    return "\n".join(ops).encode("cp1252")


def build_pdf(
    pages: list[list[str]],
    size: tuple[int, int] = A4,
    rotate: int = 0,
    with_form: bool = False,
    break_xref: bool = False,
) -> bytes:
    """Escribe un PDF 1.7 mínimo con tabla xref clásica."""
    w, h = size
    objs: list[bytes] = []

    def add(body: bytes) -> int:
        objs.append(body)
        return len(objs)

    catalog = add(b"")  # se completa al final
    pages_id = add(b"")
    font = add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")

    page_ids: list[int] = []
    field_ids: list[int] = []
    for i, lines in enumerate(pages):
        stream = _content(lines, h)
        content = add(b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"\nendstream")
        annots = b""
        page_id = len(objs) + 1
        if with_form and i == 0:
            field = len(objs) + 2
            field_ids.append(field)
            annots = b" /Annots [%d 0 R]" % field
        rot = b" /Rotate %d" % rotate if rotate else b""
        add(
            b"<< /Type /Page /Parent %d 0 R /MediaBox [0 0 %d %d] /Contents %d 0 R"
            b" /Resources << /Font << /F1 %d 0 R >> >>%s%s >>"
            % (pages_id, w, h, content, font, rot, annots)
        )
        page_ids.append(page_id)
        if with_form and i == 0:
            add(
                b"<< /Type /Annot /Subtype /Widget /FT /Tx /T (Observaciones) /V (Sin observaciones)"
                b" /Rect [72 600 300 620] /P %d 0 R /F 4 /DA (/F1 10 Tf 0 g) >>" % page_id
            )

    kids = b" ".join(b"%d 0 R" % p for p in page_ids)
    objs[pages_id - 1] = b"<< /Type /Pages /Kids [%s] /Count %d >>" % (kids, len(page_ids))
    acro = b""
    if with_form:
        refs = b" ".join(b"%d 0 R" % f for f in field_ids)
        acro = b" /AcroForm << /Fields [%s] /DA (/F1 10 Tf 0 g) /DR << /Font << /F1 %d 0 R >> >> >>" % (refs, font)
    objs[catalog - 1] = b"<< /Type /Catalog /Pages %d 0 R%s >>" % (pages_id, acro)

    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for n, body in enumerate(objs, start=1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % n + body + b"\nendobj\n"
    xref_at = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1)
    for off in offsets:
        if break_xref:
            off += 7  # offsets desplazados: obliga al lector a reconstruir
        out += b"%010d 00000 n \n" % off
    out += b"trailer\n<< /Size %d /Root %d 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objs) + 1, catalog, xref_at
    )
    return bytes(out)


def _page(title: str, n: int = 1) -> list[str]:
    return [title, f"Pagina {n}", "", "Documento sintetico para el corpus golden de tramitedoc-agent.",
            "No tiene valor legal."]


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    cases = {
        "a4-1p.pdf": build_pdf([_page("A4 una pagina")]),
        "a4-3p.pdf": build_pdf([_page("A4 tres paginas", i) for i in (1, 2, 3)]),
        "letter-1p.pdf": build_pdf([_page("Carta una pagina")], size=LETTER),
        "a4-rotated.pdf": build_pdf([_page("A4 rotada 90")], rotate=90),
        "a4-form.pdf": build_pdf([_page("A4 con formulario")], with_form=True),
        "a4-utf8.pdf": build_pdf([["Resolución Gerencial N° 001-2026", "Señor: Ñuflo Peña", "Acción: aprobación"]]),
        "broken-xref.pdf": build_pdf([_page("xref rota")], break_xref=True),
    }
    for name, data in cases.items():
        (OUT / name).write_bytes(data)
        print(f"  {name:18} {len(data):>6} bytes")


if __name__ == "__main__":
    main()
