"""Empaqueta la PKI de prueba en PKCS#12 (contraseña `prueba123`).

  fir.p12         PBES2 / AES-256 (lo que genera hoy cualquier herramienta)
  fau.p12         PBES2 / AES-256 (FAU, para la segunda firma de los contratos)
  fir-legacy.p12  PBES1 / 3DES + RC2 (frecuente en .pfx antiguos de entidades)
  ec256.p12       clave EC P-256
  ec256-legacy.p12  EC P-256 con PBES1 (para `security import` de macOS)

Uso:  uv run python scripts/fase0/make_p12.py
"""
from __future__ import annotations

from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.serialization import pkcs12

PKI = Path(__file__).resolve().parents[2] / "testdata" / "pki"
PASSWORD = b"prueba123"


def load(name: str):
    cert = x509.load_pem_x509_certificate((PKI / f"{name}.pem").read_bytes())
    key = serialization.load_pem_private_key((PKI / f"{name}.key.pem").read_bytes(), None)
    return cert, key


def main() -> None:
    ca, _ = load("root-ca")
    legacy = (
        serialization.PrivateFormat.PKCS12.encryption_builder()
        .kdf_rounds(2048)
        .key_cert_algorithm(pkcs12.PBES.PBESv1SHA1And3KeyTripleDESCBC)
        .hmac_hash(hashes.SHA1())
        .build(PASSWORD)
    )
    for out, name, enc in [
        ("fir.p12", "fir", serialization.BestAvailableEncryption(PASSWORD)),
        ("fau.p12", "fau", serialization.BestAvailableEncryption(PASSWORD)),
        ("fir-legacy.p12", "fir", legacy),
        ("ec256.p12", "ec256", serialization.BestAvailableEncryption(PASSWORD)),
        # `security import` de macOS solo acepta PKCS#12 con cifrado legacy.
        ("ec256-legacy.p12", "ec256", legacy),
    ]:
        cert, key = load(name)
        (PKI / out).write_bytes(pkcs12.serialize_key_and_certificates(name.encode(), key, cert, [ca], enc))
        print(f"  {out}")


if __name__ == "__main__":
    main()
