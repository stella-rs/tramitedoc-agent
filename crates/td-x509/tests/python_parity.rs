//! td-x509 contra los valores que produce el agente Python
//! (`scripts/fase0/x509_expected.py` → `testdata/pki/expected.json`).

use std::path::PathBuf;

use serde_json::Value;
use td_domain::model::CertificateInfo;
use td_x509::{ParsedCert, filters, models};

fn pki() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/pki")
}

fn der(name: &str) -> Vec<u8> {
    let pem = std::fs::read_to_string(pki().join(format!("{name}.pem"))).unwrap();
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap()
}

fn as_json(m: &CertificateInfo) -> Value {
    serde_json::json!({
        "id": m.id, "subject": m.subject, "issuer": m.issuer, "serial_number": m.serial_number,
        "not_before": m.not_before, "not_after": m.not_after, "common_name": m.common_name,
        "source": m.source, "dni": m.dni,
    })
}

#[test]
fn matches_python_agent_for_every_test_certificate() {
    let expected: Value =
        serde_json::from_str(&std::fs::read_to_string(pki().join("expected.json")).unwrap())
            .unwrap();
    let mut failures = Vec::new();
    for (name, want) in expected.as_object().unwrap() {
        let cert = ParsedCert::from_der(&der(name)).unwrap();
        let mut check = |what: &str, got: Value, exp: &Value| {
            if &got != exp {
                failures.push(format!("{name} {what}\n  python: {exp}\n  rust:   {got}"));
            }
        };
        check(
            "dnie",
            as_json(&models::dnie(&cert, "dnie-v2-native", 0)),
            &want["dnie"],
        );
        check(
            "windows",
            as_json(&models::windows(&cert, 0)),
            &want["windows"],
        );
        check(
            "keychain",
            as_json(&models::keychain(&cert, 0)),
            &want["keychain"],
        );
        check(
            "is_signature_cert",
            filters::is_signature_cert(&cert).into(),
            &want["is_signature_cert"],
        );
        check(
            "is_personal_signing_cert",
            filters::is_personal_signing_cert(&cert).into(),
            &want["is_personal_signing_cert"],
        );
        let cn = cert.subject_attr(td_x509::name::OID_CN).unwrap_or_default();
        let serial = cert
            .subject_attr(td_x509::name::OID_SERIAL_NUMBER)
            .unwrap_or_default();
        let (signer, dni) = td_x509::dni::signer_name_and_dni(&cn, &serial);
        check(
            "human",
            serde_json::json!({"subject": cert.subject_human(), "issuer": cert.issuer_human(), "name_and_dni": [signer, dni]}),
            &want["human"],
        );
        let d = models::details(&cert);
        check(
            "details",
            serde_json::json!({"subject": d.subject, "issuer": d.issuer, "serial_number": d.serial_number, "signature_algo": d.signature_hash}),
            &want["details"],
        );
    }
    assert!(
        failures.is_empty(),
        "{} diferencias:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn trims_apdu_padding() {
    let padded = [der("fir"), vec![0x90, 0x00, 0xff, 0xff]].concat();
    let cert = ParsedCert::from_der(&padded).unwrap();
    assert_eq!(cert.der, der("fir"));
}

#[test]
fn tsl_three_levels() {
    use base64::Engine;
    let b64 = |n: &str| base64::engine::general_purpose::STANDARD.encode(der(n));
    let tsl = |certs: &[&str]| {
        let body: String = certs
            .iter()
            .map(|c| format!("<ds:X509Certificate>\n{}\n</ds:X509Certificate>", b64(c)))
            .collect();
        td_x509::tsl::parse(&format!(
            "<TrustServiceStatusList><ds:X509Data>{body}</ds:X509Data></TrustServiceStatusList>"
        ))
    };
    let fir = ParsedCert::from_der(&der("fir")).unwrap();
    let apple = ParsedCert::from_der(&der("apple-dev")).unwrap();

    let with_root = tsl(&["root-ca"]);
    assert_eq!(with_root.subject_ders.len(), 1);
    assert!(td_x509::tsl::issued_by_trusted(&fir, &with_root));
    assert!(!td_x509::tsl::issued_by_trusted(&apple, &with_root));
    // Fail-open: TSL vacía o no disponible.
    assert!(td_x509::tsl::issued_by_trusted(&apple, &Default::default()));
    // Nivel 3: misma organización (O=) aunque cambie el CN de la CA.
    let mut by_org = td_domain::model::TrustedIssuers::default();
    by_org.organizations.insert("stella projects test".into());
    assert!(td_x509::tsl::issued_by_trusted(&fir, &by_org));
}
