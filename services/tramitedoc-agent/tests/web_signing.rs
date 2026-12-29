//! Web-page signing: remote origins need user approval (fake dialog), local apps don't; every attempt is logged.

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
        http: common::serve_test_files().await,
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

const PAGE: Option<&str> = Some("https://cualquiera.example");

impl Env {
    async fn send(&self, origin: Option<&str>, cmd: Value) -> Value {
        serde_json::from_str(&self.d.handle_from(origin, &cmd.to_string()).await).unwrap()
    }
}

/// Any web page reaches the agent: opening a program for it would be running code on the PC.
#[tokio::test]
async fn a_page_cannot_make_the_agent_open_a_program() {
    let e = env(true).await;
    let docs = e._agent.app.documents_path().to_path_buf();
    let url = format!("{}/a4-1p.pdf", e.http);
    for filename in ["factura.exe", "factura.pdf.hta", "TEMP/x.command", "x.bat"] {
        for cmd in [
            json!({"action": "open_base64_doc", "filename": filename, "data": "TVo="}),
            json!({"action": "download_and_open", "filename": filename, "url": url}),
            json!({"action": "download_to_temp", "filename": filename, "url": url}),
        ] {
            let v = e.send(PAGE, cmd).await;
            assert_eq!(v["status"], "error", "{filename}: {v}");
            assert!(
                v["message"].as_str().unwrap().contains("no permitido"),
                "{v}"
            );
        }
        assert!(!docs.join("TEMP").join(filename).exists());
    }
}

/// `local_path` is for files the agent downloaded; the rest of the disk belongs to local apps.
#[tokio::test]
async fn a_page_only_reaches_the_documents_folder() {
    let e = env(true).await;
    let secret = common::repo_root().join("test/out/a4-default[F].pdf");
    let secret = secret.to_str().unwrap();
    let pfx = format!("{}/fir.pfx", e.http);
    for action in [
        "validate_document",
        "list_document_signatures",
        "sign_document",
    ] {
        let cmd = json!({
            "action": action, "local_path": secret, "filename": "x.pdf",
            "pfx_url": pfx, "pfx_password": "prueba123",
        });
        let v = e.send(PAGE, cmd).await;
        assert_eq!(v["status"], "error", "{action}: {v}");
        assert!(
            v["message"]
                .as_str()
                .unwrap()
                .contains("carpeta de documentos"),
            "{v}"
        );
    }
    assert!(e.dialog.asked.lock().unwrap().is_empty());

    let list = json!({"action": "list_document_signatures", "local_path": secret});
    let v = e.send(Some("tauri://localhost"), list).await;
    assert_eq!(v["status"], "success", "la app local sí: {v}");

    // The SGD flow: download to TEMP and sign the path the agent returned.
    let url = format!("{}/a4-1p.pdf", e.http);
    let download = json!({"action": "download_to_temp", "url": url, "filename": "o.pdf"});
    let saved = e.send(PAGE, download).await;
    let sign = json!({
        "action": "sign_document", "local_path": saved["path"], "filename": "o.pdf",
        "pfx_url": pfx, "pfx_password": "prueba123",
    });
    let v = e.send(PAGE, sign).await;
    assert_eq!(v["status"], "success", "{v}");
}
