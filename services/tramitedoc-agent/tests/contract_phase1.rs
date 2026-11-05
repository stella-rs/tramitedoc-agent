//! Replays the phase 1 fixtures (`contracts/ws/cases/`) against the Rust agent and compares with 1.x's responses.

mod common;

use base64::Engine;
use common::Norm;
use serde_json::Value;
use td_ws::Dispatcher;
use td_ws::contract::{Case, cases_dir, load_cases};

/// Same order as the capture (some cases depend on earlier ones).
const PHASE1: &[&str] = &[
    "protocol-invalid-json",
    "protocol-not-object",
    "protocol-unknown-command",
    "protocol-missing-action",
    "health_check",
    "get_machine_info",
    "list_sign_apps",
    "download_to_temp",
    "download_to_temp-missing-params",
    "download_and_open",
    "download_and_open-subfolder-ignored",
    "open_base64_doc",
    "open_base64_doc-missing-data",
    "read_file",
    "read_file-not-found",
    "open_folder",
    "open_folder-root",
    "open_folder-not-found",
    "convert_to_pdf-fallback",
    "convert_to_pdf-no-fallback",
];

/// Request ready to send: substitutes `<HTTP>` and `<base64:N>` (N = size of testdata/pdf/a4-1p.pdf).
fn materialize(case: &Case, http: &str) -> String {
    let a4 = std::fs::read(common::repo_root().join("testdata/pdf/a4-1p.pdf")).unwrap();
    match &case.request {
        Value::String(raw) => raw.clone(),
        req => {
            let text = serde_json::to_string(req).unwrap().replace("<HTTP>", http);
            text.replace(
                &format!("<base64:{}>", a4.len()),
                &base64::engine::general_purpose::STANDARD.encode(&a4),
            )
        }
    }
}

fn setup(name: &str, docs: &std::path::Path) {
    let a4 = std::fs::read(common::repo_root().join("testdata/pdf/a4-1p.pdf")).unwrap();
    match name {
        "convert_to_pdf-fallback" => {
            std::fs::write(docs.join("2020/informe.docx"), b"PK\x03\x04 docx de prueba").unwrap();
            std::fs::write(docs.join("2020/informe.pdf"), &a4).unwrap();
        }
        "convert_to_pdf-no-fallback" => {
            std::fs::write(docs.join("2020/solo.docx"), b"PK\x03\x04 docx de prueba").unwrap()
        }
        _ => {}
    }
}

#[tokio::test]
async fn phase1_fixtures_match_python_agent() {
    let agent = common::test_agent();
    let http = common::serve_testdata().await;
    let dispatcher = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    );
    let norm = Norm {
        docs: agent.docs.display().to_string(),
        http: http.clone(),
        year: chrono::Local::now().format("%Y").to_string(),
    };

    let all = load_cases(&cases_dir()).unwrap();
    let mut failures = Vec::new();
    for name in PHASE1 {
        let case = all
            .iter()
            .find(|c| c.name == *name)
            .unwrap_or_else(|| panic!("falta el fixture {name}"));
        setup(name, &agent.docs);
        agent.opened.lock().unwrap().clear();

        let raw = dispatcher.handle(&materialize(case, &http)).await;
        let got = norm.value(&serde_json::from_str(&raw).unwrap(), "");
        if got != case.response {
            failures.push(format!(
                "{name}\n  esperado: {}\n  obtenido: {}",
                case.response, got
            ));
        }

        let opened: Vec<Value> = agent
            .opened
            .lock()
            .unwrap()
            .iter()
            .map(|p| Value::String(norm.text(&p.display().to_string(), "path")))
            .collect();
        let expected = case
            .side_effects
            .as_ref()
            .and_then(|s| s.get("opened"))
            .cloned()
            .unwrap_or(Value::Array(vec![]));
        if Value::Array(opened.clone()) != expected {
            failures.push(format!(
                "{name} (abiertos)\n  esperado: {expected}\n  obtenido: {opened:?}"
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

#[test]
fn every_phase1_command_has_fixtures() {
    // A phase 1 case added to the capturer must be listed in PHASE1.
    let prefixes = [
        "protocol-",
        "health_check",
        "get_machine_info",
        "list_sign_apps",
        "download_",
        "open_",
        "read_file",
        "convert_to_pdf",
    ];
    let all = load_cases(&cases_dir()).unwrap();
    let missing: Vec<_> = all
        .iter()
        .filter(|c| {
            prefixes.iter().any(|p| c.name.starts_with(p)) && !PHASE1.contains(&c.name.as_str())
        })
        .map(|c| c.name.clone())
        .collect();
    assert!(
        missing.is_empty(),
        "fixtures de fase 1 sin reproducir: {missing:?}"
    );
}
