"""Genera la PKI de PRUEBA usada por los fixtures de contrato y el corpus golden.

SOLO PARA PRUEBAS. Estas claves se publican en el repositorio a propósito: ningún
sistema real debe confiar en `testdata/pki/root-ca.pem`.

Crea:
  testdata/pki/root-ca.pem / root-ca.key.pem   CA raíz de prueba
  testdata/pki/fir.pem     / fir.key.pem       persona natural, DNI en el CN (estilo "FIR")
  testdata/pki/fau.pem     / fau.key.pem       firma de entidad, DNI en serialNumber (estilo "FAU")

Uso:  uv run python scripts/fase0/make_pki.py [--force]
"""
from __future__ import annotations

import argparse
import datetime as dt
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "testdata" / "pki"

NOT_BEFORE = dt.datetime(2026, 1, 1, tzinfo=dt.timezone.utc)
NOT_AFTER = dt.datetime(2036, 1, 1, tzinfo=dt.timezone.utc)


def _key() -> rsa.RSAPrivateKey:
    return rsa.generate_private_key(public_exponent=65537, key_size=2048)


def _write(name: str, cert: x509.Certificate, key: rsa.RSAPrivateKey) -> None:
    (OUT / f"{name}.pem").write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    (OUT / f"{name}.key.pem").write_bytes(
        key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
    )


def _root() -> tuple[x509.Certificate, rsa.RSAPrivateKey]:
    key = _key()
    name = x509.Name([
        x509.NameAttribute(NameOID.COUNTRY_NAME, "PE"),
        x509.NameAttribute(NameOID.ORGANIZATION_NAME, "Stella Projects TEST"),
        x509.NameAttribute(NameOID.COMMON_NAME, "Tramitedoc TEST Root CA - NO CONFIAR"),
    ])
    cert = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(1)
        .not_valid_before(NOT_BEFORE)
        .not_valid_after(NOT_AFTER)
        .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
        .add_extension(
            x509.KeyUsage(False, False, False, False, False, True, True, False, False),
            critical=True,
        )
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .sign(key, hashes.SHA256())
    )
    return cert, key


def _leaf(
    ca: x509.Certificate, ca_key: rsa.RSAPrivateKey, serial: int, attrs: list[x509.NameAttribute]
) -> tuple[x509.Certificate, rsa.RSAPrivateKey]:
    key = _key()
    cert = (
        x509.CertificateBuilder()
        .subject_name(x509.Name(attrs))
        .issuer_name(ca.subject)
        .public_key(key.public_key())
        .serial_number(serial)
        .not_valid_before(NOT_BEFORE)
        .not_valid_after(NOT_AFTER)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(
            # digitalSignature + contentCommitment (nonRepudiation)
            x509.KeyUsage(True, True, False, False, False, False, False, False, False),
            critical=True,
        )
        .add_extension(
            x509.ExtendedKeyUsage([ExtendedKeyUsageOID.EMAIL_PROTECTION, ExtendedKeyUsageOID.CLIENT_AUTH]),
            critical=False,
        )
        .add_extension(
            x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()), critical=False
        )
        .sign(ca_key, hashes.SHA256())
    )
    return cert, key


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--force", action="store_true", help="regenerar aunque ya exista")
    args = parser.parse_args()

    OUT.mkdir(parents=True, exist_ok=True)
    if (OUT / "root-ca.pem").exists() and not args.force:
        print("La PKI de prueba ya existe (usa --force para regenerarla).")
        return

    ca, ca_key = _root()
    _write("root-ca", ca, ca_key)

    fir, fir_key = _leaf(ca, ca_key, 0x1001, [
        x509.NameAttribute(NameOID.COUNTRY_NAME, "PE"),
        x509.NameAttribute(NameOID.SERIAL_NUMBER, "PNOPE-12345678"),
        x509.NameAttribute(NameOID.SURNAME, "PRUEBA PEREZ"),
        x509.NameAttribute(NameOID.GIVEN_NAME, "JUAN CARLOS"),
        x509.NameAttribute(NameOID.COMMON_NAME, "PRUEBA PEREZ JUAN CARLOS FIR 12345678 hard"),
    ])
    _write("fir", fir, fir_key)

    fau, fau_key = _leaf(ca, ca_key, 0x1002, [
        x509.NameAttribute(NameOID.COUNTRY_NAME, "PE"),
        x509.NameAttribute(NameOID.ORGANIZATION_NAME, "ENTIDAD DE PRUEBA"),
        x509.NameAttribute(NameOID.ORGANIZATIONAL_UNIT_NAME, "20123456789"),
        x509.NameAttribute(NameOID.SERIAL_NUMBER, "PNOPE-87654321"),
        x509.NameAttribute(NameOID.COMMON_NAME, "TESTER QUISPE MARIA FAU 20123456789 soft"),
    ])
    _write("fau", fau, fau_key)

    print(f"PKI de prueba generada en {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
