"""macOS Keychain identity listing and Security.framework signing.

Only runs on macOS; importing on other OSes fails since `Security` (the
pyobjc-framework-security package) is only installed there — see the
`sys_platform == 'darwin'` marker in pyproject.toml.

Mirrors the shape of certificates/windows.py (Windows CAPI/CNG): list, get by
id, sign a pre-hashed... actually a pre-*message* digest. Unlike DNIe/CNG,
which sign a caller-supplied hash, `SecKeyCreateSignature` with a "Message"
algorithm variant hashes internally — so this module signs the raw message
bytes directly, matching what pyHanko's Signer.async_sign_raw already hands
callers (see _KeychainSigner in pdf_signer.py).
"""
from __future__ import annotations

from datetime import datetime, timezone

import Security as S
from cryptography import x509 as cx509
from cryptography.hazmat.primitives import hashes as crypto_hashes

from ...models import Certificate
from ...logger import get_logger
from ..derutil import extract_dni_from_cn, extract_dni_from_serial
from .common import is_signature_cert

log = get_logger()

_ID_PREFIX = "keychain-"

# "Message" variants: Security.framework hashes the input itself, matching
# the raw-message contract pyHanko/_sign_with_private_key already use.
_RSA_ALGORITHMS = {
    "SHA256": "kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA256",
    "SHA384": "kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA384",
    "SHA512": "kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA512",
}
_EC_ALGORITHMS = {
    "SHA256": "kSecKeyAlgorithmECDSASignatureMessageX962SHA256",
    "SHA384": "kSecKeyAlgorithmECDSASignatureMessageX962SHA384",
    "SHA512": "kSecKeyAlgorithmECDSASignatureMessageX962SHA512",
}


def _list_identities() -> list:
    """Return every SecIdentityRef in the login Keychain with a matching
    private key (kSecClassIdentity already implies cert+key pairing)."""
    query = {
        S.kSecClass: S.kSecClassIdentity,
        S.kSecMatchLimit: S.kSecMatchLimitAll,
        S.kSecReturnRef: True,
    }
    status, result = S.SecItemCopyMatching(query, None)
    if status != 0 or not result:
        return []
    return list(result)


def _identity_cert_der(identity) -> bytes | None:
    status, cert_ref = S.SecIdentityCopyCertificate(identity, None)
    if status != 0 or cert_ref is None:
        return None
    return bytes(S.SecCertificateCopyData(cert_ref))


def _cert_id_for(cert: cx509.Certificate) -> str:
    fingerprint = cert.fingerprint(crypto_hashes.SHA1()).hex()
    return f"{_ID_PREFIX}{fingerprint}"


def is_keychain_cert_id(cert_id: str) -> bool:
    return cert_id.startswith(_ID_PREFIX)


def _cert_to_model(cert: cx509.Certificate) -> Certificate:
    now = datetime.now(tz=timezone.utc)
    try:
        cn = cert.subject.get_attributes_for_oid(cx509.NameOID.COMMON_NAME)[0].value
    except (IndexError, Exception):
        cn = cert.subject.rfc4514_string()

    dni = ""
    try:
        sn = cert.subject.get_attributes_for_oid(cx509.NameOID.SERIAL_NUMBER)[0].value
        dni = extract_dni_from_serial(sn)
    except (IndexError, Exception):
        pass
    if not dni:
        dni = extract_dni_from_cn(cn)

    nb = cert.not_valid_before_utc
    na = cert.not_valid_after_utc

    return Certificate(
        id=_cert_id_for(cert),
        subject=cert.subject.rfc4514_string(),
        issuer=cert.issuer.rfc4514_string(),
        serial_number=format(cert.serial_number, "x"),
        not_before=nb,
        not_after=na,
        common_name=cn,
        is_valid=nb <= now <= na,
        source="macos-keychain",
        dni=dni,
    )


def _is_personal_signing_cert(cert: cx509.Certificate) -> bool:
    """El Key Usage por sí solo no alcanza en el Keychain de macOS: certs de
    firma de código de Apple (Development/Distribution) también llevan
    digitalSignature=True, y el Keychain de cualquier Mac de desarrollador
    trae varios de esos por defecto — a diferencia del almacén "MY" de
    Windows, que normalmente solo tiene certificados personales del usuario.
    Se descartan esos por su uso extendido (codeSigning) o por ser emitidos
    por Apple. No se exige la convención de nombre RENIEC (FIR/FAU/HARD/SOFT):
    los de otras ECs acreditadas, como Camerfirma, no la siguen."""
    if not is_signature_cert(cert):
        return False
    try:
        eku = cert.extensions.get_extension_for_class(cx509.ExtendedKeyUsage).value
        if cx509.oid.ExtendedKeyUsageOID.CODE_SIGNING in eku:
            return False
    except cx509.ExtensionNotFound:
        pass
    except Exception:
        pass
    issuer_orgs = cert.issuer.get_attributes_for_oid(cx509.NameOID.ORGANIZATION_NAME)
    return not any("APPLE" in str(attr.value).upper() for attr in issuer_orgs)


def list_certificates_macos(can: str = "") -> list[Certificate]:
    log.info("Leyendo identidades del Keychain de macOS...")
    results: list[Certificate] = []
    sig_skip = 0

    for identity in _list_identities():
        der = _identity_cert_der(identity)
        if der is None:
            continue
        try:
            cert = cx509.load_der_x509_certificate(der)
        except Exception:
            continue

        if not _is_personal_signing_cert(cert):
            sig_skip += 1
            continue

        model = _cert_to_model(cert)
        if can and model.dni and model.dni.lower() != can.lower():
            continue
        results.append(model)
        log.info(f"Identidad de Keychain encontrada: {model.common_name}")

    log.info(f"Keychain: {len(results)} identidades de firma, {sig_skip} descartadas por tipo")
    return results


def _find_identity_by_id(cert_id: str):
    for identity in _list_identities():
        der = _identity_cert_der(identity)
        if der is None:
            continue
        try:
            cert = cx509.load_der_x509_certificate(der)
        except Exception:
            continue
        if _cert_id_for(cert) == cert_id:
            return identity, cert
    raise KeyError(f"Identidad de Keychain no encontrada: {cert_id}")


def get_certificate_by_id_macos(cert_id: str) -> cx509.Certificate:
    _identity, cert = _find_identity_by_id(cert_id)
    return cert


def sign_message_keychain(data: bytes, digest_algorithm: str, cert_id: str) -> bytes:
    """Sign `data` (raw message, not pre-hashed) with the Keychain identity's
    private key. macOS shows its own native access-control prompt (the
    user's login password, or Touch ID) — there's no PIN parameter here."""
    identity, _cert = _find_identity_by_id(cert_id)

    status, private_key = S.SecIdentityCopyPrivateKey(identity, None)
    if status != 0 or private_key is None:
        raise RuntimeError(f"No se pudo acceder a la clave privada en el Keychain (status={status})")

    key_type = S.SecKeyCopyAttributes(private_key).get(S.kSecAttrKeyType)
    algo_name = digest_algorithm.upper().replace("-", "")
    table = _EC_ALGORITHMS if key_type == S.kSecAttrKeyTypeECSECPrimeRandom else _RSA_ALGORITHMS
    algorithm = getattr(S, table.get(algo_name, table["SHA256"]))

    signature, error = S.SecKeyCreateSignature(private_key, algorithm, data, None)
    if signature is None:
        raise RuntimeError(f"SecKeyCreateSignature falló: {error}")
    return bytes(signature)
