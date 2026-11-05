"""Valores esperados de td-x509, calculados con el código REAL del agente Python.

Para cada certificado de testdata/pki/ guarda lo que producen los modelos de
DNIe (unix.py), Windows (windows.py) y Keychain (macos.py), los filtros de
firma y `certificate_details`. Lo consume crates/td-x509/tests/python_parity.rs.

Uso:  uv run python scripts/fase0/x509_expected.py
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "src"))

from cryptography import x509  # noqa: E402
from cryptography.hazmat.primitives import serialization  # noqa: E402

from asn1crypto import x509 as ax509  # noqa: E402

from tramitedoc_agent.handlers.signatures import _extract_name_and_dni  # noqa: E402
from tramitedoc_agent.signature.certificates import common, macos, unix, windows  # noqa: E402

PKI = ROOT / "testdata" / "pki"


def model(m) -> dict:
    d = dict(m.__dict__)
    d["not_before"] = int(d["not_before"].timestamp())
    d["not_after"] = int(d["not_after"].timestamp())
    d.pop("is_valid")  # depende de la fecha de ejecución
    return d


def main() -> None:
    out = {}
    for pem in sorted(PKI.glob("*.pem")):
        if pem.name.endswith(".key.pem"):
            continue
        cert = x509.load_pem_x509_certificate(pem.read_bytes())
        der = cert.public_bytes(serialization.Encoding.DER)
        out[pem.stem] = {
            "dnie": model(unix._cert_from_x509(cert, "dnie-v2-native")),
            "windows": model(windows._cert_to_model(cert, der)),
            "keychain": model(macos._cert_to_model(cert)),
            "is_signature_cert": common.is_signature_cert(cert),
            "is_personal_signing_cert": macos._is_personal_signing_cert(cert),
            "human": {
                "subject": ax509.Certificate.load(der).subject.human_friendly,
                "issuer": ax509.Certificate.load(der).issuer.human_friendly,
                "name_and_dni": list(_extract_name_and_dni(ax509.Certificate.load(der))),
            },
            "details": {
                "subject": cert.subject.rfc4514_string(),
                "issuer": cert.issuer.rfc4514_string(),
                "serial_number": str(cert.serial_number),
                "signature_algo": cert.signature_hash_algorithm.name if cert.signature_hash_algorithm else "unknown",
            },
        }
    (PKI / "expected.json").write_text(json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{len(out)} certificados → testdata/pki/expected.json")


if __name__ == "__main__":
    main()
