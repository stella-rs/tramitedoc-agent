//! Invariantes del protocolo WebSocket, verificadas sobre los fixtures
//! capturados del agente Python. Cuando exista el adaptador (fase 1), estos
//! mismos casos se reproducirán contra él.

use serde_json::Value;
use td_ws::contract::{cases_dir, load_cases};

#[test]
fn fixtures_load() {
    let cases = load_cases(&cases_dir()).expect("fixtures legibles");
    assert!(
        cases.len() >= 50,
        "se esperaban al menos 50 casos, hay {}",
        cases.len()
    );
}

#[test]
fn error_responses_have_no_action() {
    for case in load_cases(&cases_dir()).unwrap() {
        let r = &case.response;
        if r["status"] == "error" {
            assert!(
                r.get("action").is_none(),
                "{}: un error no lleva `action`",
                case.name
            );
            assert!(
                r["error"].is_string() && r["message"].is_string(),
                "{}",
                case.name
            );
            let keys = r.as_object().unwrap().len();
            assert_eq!(keys, 3, "{}: error = {{status, error, message}}", case.name);
        }
    }
}

#[test]
fn success_responses_echo_action() {
    for case in load_cases(&cases_dir()).unwrap() {
        let r = &case.response;
        if r["status"] == "success" {
            assert_eq!(r["action"], case.request["action"], "{}", case.name);
        } else {
            assert_eq!(r["status"], "error", "{}: status desconocido", case.name);
        }
    }
}

/// El agente actual omite los campos vacíos (`None`, `""`, `[]`, `{}`) en las
/// respuestas exitosas, pero conserva `false` y `0`. Ej.: sin firmas, la
/// respuesta trae `count: 0` y **no** trae `signatures`.
#[test]
fn success_responses_omit_empty_fields() {
    for case in load_cases(&cases_dir()).unwrap() {
        let Some(obj) = case.response.as_object() else {
            continue;
        };
        if obj["status"] != "success" {
            continue;
        }
        for (k, v) in obj {
            let empty = match v {
                Value::Null => true,
                Value::String(s) => s.is_empty(),
                Value::Array(a) => a.is_empty(),
                Value::Object(o) => o.is_empty(),
                _ => false,
            };
            assert!(!empty, "{}: campo vacío `{k}` presente", case.name);
        }
    }
}
