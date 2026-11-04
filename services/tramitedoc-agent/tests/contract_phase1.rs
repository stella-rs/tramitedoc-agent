//! Reproduce los fixtures de la fase 1 (`contracts/ws/cases/`) contra el
//! agente Rust y compara con lo que respondió el agente Python.

mod common;

use base64::Engine;
use serde_json::{Map, Value};
use td_ws::Dispatcher;
use td_ws::contract::{Case, cases_dir, load_cases};

/// Mismo orden que la captura (algunos casos dependen de los anteriores).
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

const VOLATILE: &[&str] = &[
    "hostname",
    "username",
    "ip_address",
    "mac_address",
    "platform_release",
    "platform_version",
    "architecture",
];

struct Norm {
    docs: String,
    http: String,
    year: String,
}

impl Norm {
    /// Puerto de `_normalize()` de `scripts/fase0/capture_ws.py`.
    fn value(&self, v: &Value, key: &str) -> Value {
        match v {
            Value::Object(m) => Value::Object(
                m.iter()
                    .map(|(k, v)| (k.clone(), self.value(v, k)))
                    .collect::<Map<_, _>>(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(|v| self.value(v, key)).collect()),
            Value::String(s) => Value::String(self.text(s, key)),
            other => other.clone(),
        }
    }

    fn text(&self, s: &str, key: &str) -> String {
        if VOLATILE.contains(&key) {
            return format!("<{}>", key.to_uppercase());
        }
        match key {
            "version" | "agent_version" => return "<VERSION>".into(),
            "platform" => return "<PLATFORM>".into(),
            "data" if s.len() > 64 => {
                let n = base64::engine::general_purpose::STANDARD
                    .decode(s)
                    .unwrap()
                    .len();
                return format!("<base64:{n}>");
            }
            _ => {}
        }
        let mut out = s
            .replace(&self.docs, "<DOCS>")
            .replace(&self.http, "<HTTP>");
        if out.contains("<DOCS>") {
            out = out.replace('\\', "/");
        }
        out.replace(&format!("<DOCS>/{}", self.year), "<DOCS>/<YEAR>")
    }
}

/// Request listo para enviar: sustituye `<HTTP>` y `<base64:N>`.
fn materialize(case: &Case, http: &str) -> String {
    let a4 = std::fs::read(common::repo_root().join("testdata/pdf/source/a4-1p.pdf")).unwrap();
    match &case.request {
        Value::String(raw) => raw.clone(),
        req => {
            let text = serde_json::to_string(req).unwrap().replace("<HTTP>", http);
            text.replace(
                "<base64:758>",
                &base64::engine::general_purpose::STANDARD.encode(&a4),
            )
        }
    }
}

fn setup(name: &str, docs: &std::path::Path) {
    let a4 = std::fs::read(common::repo_root().join("testdata/pdf/source/a4-1p.pdf")).unwrap();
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
    let dispatcher = Dispatcher::new(agent.app.clone());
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
        "{} diferencias con el agente Python:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn every_phase1_command_has_fixtures() {
    // Si se agrega un caso de fase 1 al capturador, debe entrar en PHASE1.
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
