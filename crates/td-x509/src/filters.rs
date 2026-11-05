//! Qué certificados son aptos para firmar (`certificates/common.py`, `macos.py`).

use crate::ParsedCert;
use crate::name::{OID_CN, OID_O};

/// `is_signature_cert`: no CA; Key Usage con digitalSignature o
/// nonRepudiation; sin Key Usage, la convención de nombre de RENIEC.
pub fn is_signature_cert(cert: &ParsedCert) -> bool {
    if cert.is_ca() {
        return false;
    }
    if cert.key_usage_allows_signing() == Some(true) {
        return true;
    }
    let Some(cn) = cert.subject_attr(OID_CN) else {
        return false;
    };
    let cn = cn.to_uppercase();
    if cn.contains(" HARD") {
        return cn.contains(" FIR ");
    }
    cn.contains(" FAU ") || cn.contains(" SOFT")
}

/// Keychain de macOS: además, descarta firma de código y emisores Apple
/// (cualquier Mac de desarrollo trae varios con digitalSignature).
pub fn is_personal_signing_cert(cert: &ParsedCert) -> bool {
    is_signature_cert(cert)
        && !cert.has_code_signing_eku()
        && !cert
            .issuer_attrs(OID_O)
            .iter()
            .any(|o| o.to_uppercase().contains("APPLE"))
}
