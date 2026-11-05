//! Fixtures de certificados (`contracts/ws/cases/`) contra el agente Rust,
//! con la tarjeta DNIe simulada y un Keychain en memoria que aplica las
//! mismas reglas que `KeychainStore` (el Keychain real se prueba en
//! `td-certstore-macos/tests/real_keychain.rs`).

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::Norm;
use rsa::pkcs8::DecodePrivateKey;
use td_dnie::sim::SimulatedCard;
use td_dnie::{CardTransport, DnieStore};
use td_domain::model::{CertificateDer, CertificateInfo};
use td_domain::ports::{BoxFuture, CertificateStore, Signer};
use td_domain::{DomainError, Result};
use td_os::SystemClock;
use td_ws::Dispatcher;
use td_ws::contract::{cases_dir, load_cases};
use td_x509::models::KEYCHAIN_PREFIX;
use td_x509::{ParsedCert, filters, models};

const PHASE2: &[&str] = &[
    "list_certificates",
    "list_certificates-can",
    "list_certificates-no-card",
    "list_certificates-empty",
    "certificate_details-dnie",
    "certificate_details-keychain",
    "certificate_details-unknown-keychain",
    "certificate_details-unknown",
    "certificate_details-no-card",
    "certificate_details-missing-id",
];

/// Mismo contenido que el Keychain simulado al capturar los fixtures.
const KEYCHAIN_CERTS: &[&str] = &["fau", "apple-dev", "root-ca", "noku", "expired"];

fn pki(name: &str) -> String {
    std::fs::read_to_string(common::repo_root().join("testdata/pki").join(name)).unwrap()
}

fn der(name: &str) -> Vec<u8> {
    use base64::Engine;
    let b64: String = pki(&format!("{name}.pem"))
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap()
}

struct MemoryKeychain {
    certs: Vec<ParsedCert>,
    present: Arc<AtomicBool>,
}

impl MemoryKeychain {
    fn all(&self) -> Vec<ParsedCert> {
        if self.present.load(Ordering::SeqCst) {
            self.certs.clone()
        } else {
            Vec::new()
        }
    }
}

impl CertificateStore for MemoryKeychain {
    fn name(&self) -> &'static str {
        "Keychain (memoria)"
    }
    fn list<'a>(&'a self, can: &'a str) -> BoxFuture<'a, Result<Vec<CertificateInfo>>> {
        Box::pin(async move {
            let now = chrono::Utc::now().timestamp();
            Ok(self
                .all()
                .iter()
                .filter(|c| filters::is_personal_signing_cert(c))
                .map(|c| models::keychain(c, now))
                .filter(|m| models::matches_can(m, can))
                .collect())
        })
    }
    fn find<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<CertificateDer>>> {
        Box::pin(async move {
            if !id.starts_with(KEYCHAIN_PREFIX) {
                return Ok(None);
            }
            self.all()
                .into_iter()
                .find(|c| format!("{KEYCHAIN_PREFIX}{}", c.sha1_hex()) == id)
                .map(|c| Some(CertificateDer(c.der)))
                .ok_or_else(|| {
                    DomainError::not_found(format!("'Identidad de Keychain no encontrada: {id}'"))
                })
        })
    }
    fn signer<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<Box<dyn Signer>>>> {
        Box::pin(async { Ok(None) })
    }
}

#[tokio::test]
async fn phase2_fixtures_match_python_agent() {
    let card_present = Arc::new(AtomicBool::new(true));
    let keychain_present = Arc::new(AtomicBool::new(true));

    let key = rsa::RsaPrivateKey::from_pkcs8_pem(&pki("fir.key.pem")).unwrap();
    let card_file = [der("fir"), vec![0x90, 0x00, 0xff, 0xff]].concat();
    let present = card_present.clone();
    let opener = Arc::new(move || -> Result<Box<dyn CardTransport + Send>> {
        if !present.load(Ordering::SeqCst) {
            return Err(DomainError::unavailable(
                "No se detectó ningún lector de tarjetas",
            ));
        }
        Ok(Box::new(SimulatedCard::v2(card_file.clone(), key.clone())))
    });
    let stores: Vec<Arc<dyn CertificateStore>> = vec![
        Arc::new(DnieStore::with_opener(opener, Arc::new(SystemClock))),
        Arc::new(MemoryKeychain {
            certs: KEYCHAIN_CERTS
                .iter()
                .map(|n| ParsedCert::from_der(&der(n)).unwrap())
                .collect(),
            present: keychain_present.clone(),
        }),
    ];

    let agent = common::test_agent_with_stores(stores);
    let dispatcher = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    );
    let norm = Norm {
        docs: agent.docs.display().to_string(),
        http: "<sin http>".into(),
        year: "<sin año>".into(),
    };

    let all = load_cases(&cases_dir()).unwrap();
    let mut failures = Vec::new();
    for name in PHASE2 {
        let case = all
            .iter()
            .find(|c| c.name == *name)
            .unwrap_or_else(|| panic!("falta el fixture {name}"));
        card_present.store(
            !matches!(
                *name,
                "list_certificates-no-card"
                    | "list_certificates-empty"
                    | "certificate_details-no-card"
            ),
            Ordering::SeqCst,
        );
        keychain_present.store(*name != "list_certificates-empty", Ordering::SeqCst);

        let raw = dispatcher
            .handle(&serde_json::to_string(&case.request).unwrap())
            .await;
        let got = norm.value(&serde_json::from_str(&raw).unwrap(), "");
        if got != case.response {
            failures.push(format!(
                "{name}\n  esperado: {}\n  obtenido: {got}",
                case.response
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} diferencias con la versión 1.x:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
