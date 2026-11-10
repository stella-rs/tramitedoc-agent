//! Signing from web pages: remote origins need the user's approval (fake dialog), local apps don't, and every attempt is logged locally.

mod common;

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use td_domain::Result;
use td_domain::model::{JournalEntry, SignApproval};
use td_domain::ports::{BoxFuture, SignConfirmer, SignatureJournal};
use td_ws::Dispatcher;

/// Answers `yes` and remembers what was asked.
struct FakeDialog {
    yes: bool,
    asked: Mutex<Vec<SignApproval>>,
}

impl SignConfirmer for FakeDialog {
    fn confirm<'a>(&'a self, a: &'a SignApproval) -> BoxFuture<'a, Result<bool>> {
        self.asked.lock().unwrap().push(a.clone());
        Box::pin(async move { Ok(self.yes) })
    }
}

#[derive(Default)]
struct MemoryJournal(Mutex<Vec<JournalEntry>>);

impl SignatureJournal for MemoryJournal {
    fn record(&self, e: JournalEntry) -> BoxFuture<'_, Result<()>> {
        self.0.lock().unwrap().push(e);
        Box::pin(async { Ok(()) })
    }
}

struct Env {
    d: Dispatcher,
    dialog: Arc<FakeDialog>,
    journal: Arc<MemoryJournal>,
    http: String,
    _agent: common::TestAgent,
}

async fn env(yes: bool) -> Env {
    let agent = common::test_agent();
    let dialog = Arc::new(FakeDialog {
        yes,
        asked: Mutex::new(Vec::new()),
    });
    let journal = Arc::new(MemoryJournal::default());
    let d = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    )
    .with_confirmer(dialog.clone())
    .with_journal(journal.clone());
    Env {
        d,
        dialog,
        journal,
        http: common::serve_testdata().await,
        _agent: agent,
    }
}

impl Env {
    async fn sign(&self, origin: Option<&str>) -> Value {
        let cmd = json!({
            "action": "sign_document", "url": format!("{}/a4-1p.pdf", self.http), "filename": "oficio.pdf",
            "pfx_url": format!("{}/fir.pfx", self.http), "pfx_password": "prueba123", "page_mode": "first",
        });
        serde_json::from_str(&self.d.handle_from(origin, &cmd.to_string()).await).unwrap()
    }
}

#[tokio::test]
async fn remote_page_signs_after_the_user_approves() {
    let e = env(true).await;
    let v = e.sign(Some("https://sgd.example")).await;
    assert_eq!(v["status"], "success", "{v}");
    let asked = e.dialog.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].origin, "https://sgd.example");
    assert_eq!(asked[0].filename, "oficio.pdf");
    assert!(
        asked[0].certificate.contains(".pfx de 127.0.0.1"),
        "{:?}",
        asked[0]
    );
    let log = e.journal.0.lock().unwrap().clone();
    assert_eq!(log.len(), 1);
    let l = &log[0];
    assert!(l.success && l.action == "sign_document" && l.origin == "https://sgd.example");
    assert_eq!(
        (l.dni.as_str(), l.pages, l.sha256.len()),
        ("12345678", 1, 64)
    );
}

#[tokio::test]
async fn refusal_stops_the_signature_and_is_logged() {
    let e = env(false).await;
    let v = e.sign(Some("https://sgd.example")).await;
    assert_eq!(v["status"], "error", "{v}");
    assert!(
        v["message"].as_str().unwrap().contains("no autorizó"),
        "{v}"
    );
    let log = e.journal.0.lock().unwrap().clone();
    assert!(!log[0].success && log[0].error.contains("no autorizó"));
}

#[tokio::test]
async fn local_apps_and_native_clients_are_not_asked() {
    let e = env(false).await;
    for origin in [
        Some("tauri://localhost"),
        Some("http://localhost:1420"),
        None,
    ] {
        let v = e.sign(origin).await;
        assert_eq!(v["status"], "success", "{origin:?}: {v}");
    }
    assert!(e.dialog.asked.lock().unwrap().is_empty());
    assert_eq!(e.journal.0.lock().unwrap().len(), 3);
}
