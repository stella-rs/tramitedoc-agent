"""Valida con pyHanko las firmas de uno o más PDFs (validación cruzada).

Confía solo en testdata/pki/root-ca.pem. Imprime un JSON por archivo con
cada firma: intact, valid, trusted, coverage, timestamp. Sale con código 1
si alguna firma no está íntegra, no es válida o no cubre su revisión.

Uso:  uv run python scripts/fase0/verify_pdf.py archivo.pdf [...]
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

from asn1crypto import pem, x509 as ax509
from pyhanko.pdf_utils.reader import PdfFileReader
from pyhanko.sign.validation.dss import DocumentSecurityStore
from pyhanko.sign.validation import validate_pdf_signature
from pyhanko.sign.validation.status import SignatureCoverageLevel
from pyhanko_certvalidator import ValidationContext

ROOT = Path(__file__).resolve().parents[2]


def trust_root() -> ax509.Certificate:
    _, _, der = pem.unarmor((ROOT / "testdata/pki/root-ca.pem").read_bytes())
    return ax509.Certificate.load(der)


def main() -> int:
    ok = True
    for path in sys.argv[1:]:
        vc = ValidationContext(trust_roots=[trust_root()], allow_fetching=False)
        try:
            ok &= verify(path, vc)
        except Exception as e:  # PDF ilegible: falla, pero sigue con los demás
            ok = False
            print(json.dumps({"file": Path(path).name, "error": f"{type(e).__name__}: {e}"}, ensure_ascii=False))
    return 0 if ok else 1


def verify(path: str, vc: ValidationContext) -> bool:
    ok = True
    if True:
        with open(path, "rb") as f:
            reader = PdfFileReader(f, strict=False)
            dss = DocumentSecurityStore.read_dss(reader) if "/DSS" in reader.root else None
            if dss is not None:
                # Con DSS: revocación obligatoria y solo con lo incrustado (sin red).
                vc = dss.as_validation_context(
                    {"trust_roots": [trust_root()], "allow_fetching": False, "revocation_mode": "hard-fail"})
            sigs = []
            for es in reader.embedded_signatures:
                st = validate_pdf_signature(es, vc)
                good = st.intact and st.valid and st.coverage in (
                    SignatureCoverageLevel.ENTIRE_FILE, SignatureCoverageLevel.ENTIRE_REVISION)
                ok &= good
                sigs.append({
                    "field": es.field_name,
                    "intact": st.intact,
                    "valid": st.valid,
                    "trusted": st.trusted,
                    "coverage": st.coverage.name,
                    "timestamp": str(st.timestamp_validity.timestamp) if st.timestamp_validity else None,
                    "subfilter": str(es.sig_object.get("/SubFilter")),
                    "rect": [float(x) for x in es.sig_field.get("/Rect", [])],
                })
            print(json.dumps({"file": Path(path).name, "revisions": reader.xrefs.total_revisions,
                              "dss": None if dss is None else {"certs": len(list(dss.load_certs())),
                                                               "ocsps": len(dss.ocsps), "crls": len(dss.crls),
                                                               "revocation": "hard-fail, solo DSS"},
                              "signatures": sigs}, ensure_ascii=False))
    return ok


if __name__ == "__main__":
    sys.exit(main())
