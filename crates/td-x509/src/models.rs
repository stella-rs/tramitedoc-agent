//! Construcción de `CertificateInfo` / `CertificateDetails` con las reglas de
//! cada almacén del agente Python.

use td_domain::model::{CertificateDer, CertificateDetails, CertificateInfo};

use crate::ParsedCert;
use crate::dni;
use crate::name::OID_SERIAL_NUMBER;

fn base(cert: &ParsedCert, id: String, dni: String, source: &str, now: i64) -> CertificateInfo {
    CertificateInfo {
        id,
        subject: cert.subject_rfc4514(),
        issuer: cert.issuer_rfc4514(),
        serial_number: cert.serial_hex(),
        not_before: cert.not_before(),
        not_after: cert.not_after(),
        common_name: cert.common_name(),
        is_valid: cert.is_valid_at(now),
        source: source.into(),
        dni,
        der: CertificateDer(cert.der.clone()),
    }
}

fn dni_or_serial_id(dni: &str, cert: &ParsedCert) -> String {
    if dni.is_empty() {
        cert.serial_hex()
    } else {
        format!("{dni}-{}", cert.serial_hex())
    }
}

/// DNIe (`unix.py`): DNI solo desde el CN; id `<dni>-<serial hex>`.
pub fn dnie(cert: &ParsedCert, source: &str, now: i64) -> CertificateInfo {
    let dni = dni::from_cn(&cert.common_name());
    base(cert, dni_or_serial_id(&dni, cert), dni, source, now)
}

/// Almacén MY de Windows (`windows.py`): DNI desde serialNumber, luego CN,
/// luego los bytes crudos; id `<dni>-<serial hex>`.
pub fn windows(cert: &ParsedCert, now: i64) -> CertificateInfo {
    let mut dni = cert
        .subject_attr(OID_SERIAL_NUMBER)
        .map(|s| dni::from_serial(&s))
        .unwrap_or_default();
    if dni.is_empty() {
        dni = dni::from_cn(&cert.common_name());
    }
    if dni.is_empty() {
        dni = dni::from_raw(&cert.der);
    }
    base(
        cert,
        dni_or_serial_id(&dni, cert),
        dni,
        "windows-capi-my-store",
        now,
    )
}

pub const KEYCHAIN_PREFIX: &str = "keychain-";

/// Keychain de macOS (`macos.py`): DNI desde serialNumber, luego CN; id
/// `keychain-<sha1 del DER>`.
pub fn keychain(cert: &ParsedCert, now: i64) -> CertificateInfo {
    let mut dni = cert
        .subject_attr(OID_SERIAL_NUMBER)
        .map(|s| dni::from_serial(&s))
        .unwrap_or_default();
    if dni.is_empty() {
        dni = dni::from_cn(&cert.common_name());
    }
    base(
        cert,
        format!("{KEYCHAIN_PREFIX}{}", cert.sha1_hex()),
        dni,
        "macos-keychain",
        now,
    )
}

/// Filtro por CAN del agente Python: solo descarta si el certificado tiene
/// DNI y no coincide.
pub fn matches_can(info: &CertificateInfo, can: &str) -> bool {
    can.is_empty() || info.dni.is_empty() || info.dni.eq_ignore_ascii_case(can)
}

pub fn details(cert: &ParsedCert) -> CertificateDetails {
    CertificateDetails {
        subject: cert.subject_rfc4514(),
        issuer: cert.issuer_rfc4514(),
        serial_number: cert.serial_decimal(),
        not_before: cert.not_before(),
        not_after: cert.not_after(),
        signature_hash: cert.signature_hash_name(),
    }
}
