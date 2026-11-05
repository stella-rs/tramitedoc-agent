"""PKI de PRUEBA con revocación para validar y probar LTV (fase 4).

  testdata/pki/ltv/ica.pem / .key.pem   CA intermedia (emitida por root-ca)
  testdata/pki/ltv/good.pem / .key.pem  firmante vigente     (DNI 22334455)
  testdata/pki/ltv/revoked.pem / .key   firmante revocado    (DNI 33445566, revocado el 2026-01-15)
  testdata/pki/ltv/{good,revoked}.p12   solo la hoja (fuerza a buscar la intermedia por AIA)
  testdata/pki/ltv/root.crt, ica.crt    lo que se sirve por AIA (DER)
  testdata/pki/ltv/root.crl, ica.crl    CRLs (la de la intermedia lista al revocado)
  testdata/pki/ltv/ocsp-good.der, ocsp-revoked.der   respuestas OCSP firmadas por la intermedia

Las URLs apuntan a http://pki.td.test/, que las pruebas resuelven a un servidor local.

Uso:  uv run python scripts/fase0/make_ltv_pki.py
"""
from __future__ import annotations

import datetime as dt
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.hazmat.primitives.serialization import pkcs12
from cryptography.x509 import ocsp
from cryptography.x509.oid import AuthorityInformationAccessOID, ExtendedKeyUsageOID, NameOID

ROOT = Path(__file__).resolve().parents[2]
PKI = ROOT / "testdata" / "pki"
OUT = PKI / "ltv"
BASE = "http://pki.td.test"
NB, NA = dt.datetime(2026, 1, 1, tzinfo=dt.timezone.utc), dt.datetime(2036, 1, 1, tzinfo=dt.timezone.utc)
REVOKED_AT = dt.datetime(2026, 1, 15, tzinfo=dt.timezone.utc)


def load(path: Path):
    return (x509.load_pem_x509_certificate(path.with_suffix(".pem").read_bytes()),
            serialization.load_pem_private_key(path.with_suffix(".key.pem").read_bytes(), None))


def save(name: str, cert, key) -> None:
    (OUT / f"{name}.pem").write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    (OUT / f"{name}.key.pem").write_bytes(key.private_bytes(
        serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))


def aia(ocsp_url: str | None, issuer_url: str) -> x509.AuthorityInformationAccess:
    items = [x509.AccessDescription(AuthorityInformationAccessOID.CA_ISSUERS, x509.UniformResourceIdentifier(issuer_url))]
    if ocsp_url:
        items.insert(0, x509.AccessDescription(AuthorityInformationAccessOID.OCSP, x509.UniformResourceIdentifier(ocsp_url)))
    return x509.AuthorityInformationAccess(items)


def crl_dp(url: str) -> x509.CRLDistributionPoints:
    return x509.CRLDistributionPoints([x509.DistributionPoint([x509.UniformResourceIdentifier(url)], None, None, None)])


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    root, root_key = load(PKI / "root-ca")

    ica_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    ica_name = x509.Name([x509.NameAttribute(NameOID.COUNTRY_NAME, "PE"),
                          x509.NameAttribute(NameOID.ORGANIZATION_NAME, "Stella Projects TEST"),
                          x509.NameAttribute(NameOID.COMMON_NAME, "Tramitedoc TEST Intermediate CA - NO CONFIAR")])
    ica = (x509.CertificateBuilder().subject_name(ica_name).issuer_name(root.subject).public_key(ica_key.public_key())
           .serial_number(0x3001).not_valid_before(NB).not_valid_after(NA)
           .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
           .add_extension(x509.KeyUsage(False, False, False, False, False, True, True, False, False), critical=True)
           .add_extension(aia(None, f"{BASE}/root.crt"), critical=False)
           .add_extension(crl_dp(f"{BASE}/root.crl"), critical=False)
           .sign(root_key, hashes.SHA256()))
    save("ica", ica, ica_key)

    leaves = {}
    for name, serial, cn in [("good", 0x4001, "LTV VIGENTE ROSA FIR 22334455 soft"), ("revoked", 0x4002, "LTV REVOCADO LUIS FIR 33445566 soft")]:
        key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        cert = (x509.CertificateBuilder()
                .subject_name(x509.Name([x509.NameAttribute(NameOID.COUNTRY_NAME, "PE"), x509.NameAttribute(NameOID.COMMON_NAME, cn)]))
                .issuer_name(ica.subject).public_key(key.public_key()).serial_number(serial)
                .not_valid_before(NB).not_valid_after(NA)
                .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
                .add_extension(x509.KeyUsage(True, True, False, False, False, False, False, False, False), critical=True)
                .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.EMAIL_PROTECTION]), critical=False)
                .add_extension(aia(f"{BASE}/ocsp", f"{BASE}/ica.crt"), critical=False)
                .add_extension(crl_dp(f"{BASE}/ica.crl"), critical=False)
                .sign(ica_key, hashes.SHA256()))
        save(name, cert, key)
        (OUT / f"{name}.p12").write_bytes(pkcs12.serialize_key_and_certificates(
            name.encode(), key, cert, None, serialization.BestAvailableEncryption(b"prueba123")))
        leaves[name] = cert

    (OUT / "root.crt").write_bytes(root.public_bytes(serialization.Encoding.DER))
    (OUT / "ica.crt").write_bytes(ica.public_bytes(serialization.Encoding.DER))

    def crl(issuer, key, revoked):
        b = x509.CertificateRevocationListBuilder().issuer_name(issuer.subject).last_update(NB).next_update(NA)
        for c in revoked:
            b = b.add_revoked_certificate(x509.RevokedCertificateBuilder().serial_number(c.serial_number).revocation_date(REVOKED_AT).build())
        return b.sign(key, hashes.SHA256()).public_bytes(serialization.Encoding.DER)

    (OUT / "root.crl").write_bytes(crl(root, root_key, []))
    (OUT / "ica.crl").write_bytes(crl(ica, ica_key, [leaves["revoked"]]))

    for name, status in [("good", ocsp.OCSPCertStatus.GOOD), ("revoked", ocsp.OCSPCertStatus.REVOKED)]:
        resp = (ocsp.OCSPResponseBuilder()
                .add_response(leaves[name], ica, hashes.SHA1(), status, NB, NA,
                              REVOKED_AT if name == "revoked" else None, None)
                .responder_id(ocsp.OCSPResponderEncoding.HASH, ica)
                .sign(ica_key, hashes.SHA256()))
        (OUT / f"ocsp-{name}.der").write_bytes(resp.public_bytes(serialization.Encoding.DER))
    print(f"PKI con revocación en {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
