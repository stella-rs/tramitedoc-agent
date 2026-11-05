//! Firma y listado de firmas (`contracts/ws/cases/`) contra el agente Rust.
//!
//! Los PDFs firmados son distintos de los de pyHanko, así que en las
//! respuestas de firma no se comparan `data` ni `size`. Sí se compara todo lo
//! demás, y `list_document_signatures` sobre los PDFs firmados por Rust debe
//! devolver lo mismo que devolvió la 1.x sobre los suyos (campos, firmante,
//! motivo, ubicación, V°B°, `/Rect`, tamaños).
//!
//! Los PDFs firmados quedan en `target/tmp/td-signed/` para validarlos con
//! un validador externo (Adobe Acrobat, FirmaPerú).

mod common;

use base64::Engine;
use common::Norm;
use serde_json::Value;
use td_ws::Dispatcher;
use td_ws::contract::{cases_dir, load_cases};

/// Mismo orden que la captura (las firmas encadenadas usan salidas anteriores).
const PHASE3: &[&str] = &[
    "sign_document-missing-params",
    "sign_document-missing-signer",
    "sign_document-bad-pfx-password",
    "sign_document-a4-default",
    "sign_document-3p-last",
    "sign_document-3p-first",
    "sign_document-3p-all",
    "sign_document-3p-list",
    "sign_document-position",
    "sign_document-letter",
    "sign_document-rotated",
    "sign_document-form",
    "sign_document-utf8",
    "sign_document-fau",
    "sign_document-visto-bueno",
    "sign_document-membrete-solo",
    "sign_document-broken-xref",
    "sign_membrete_document",
    "sign_membrete_document-missing-fields",
    "sign_document-second-signature",
    "sign_document-vb-stack",
    "sign_document-vb-orden",
    "list_document_signatures-a4-default-F",
    "list_document_signatures-3p-all-F",
    "list_document_signatures-vb-stack-F",
    "list_document_signatures-a4-second-F",
    "list_document_signatures-unsigned",
    "list_document_signatures-missing-params",
    // Fase 4: validación sobre los PDFs firmados por Rust.
    "validate_document-a4-default-F",
    "validate_document-3p-all-F",
    "validate_document-vb-stack-F",
    "validate_document-a4-second-F",
    "validate_document-unsigned",
    "validate_document-tampered",
];

/// Diferencias intencionales con la versión 1.x (ver `contracts/ws/README.md`).
const DEVIATIONS: &[(&str, &str)] = &[
    (
        "sign_document-tsa",
        "Rust firma PAdES-B-T sin LTV; la 1.x fallaba al no poder validar la cadena",
    ),
    (
        "sign_document-broken-xref",
        "mensaje propio: la 1.x no podía contar páginas; Rust detecta la xref dañada",
    ),
    (
        "sign_document-bad-pfx-password",
        "el detalle del error lo da la biblioteca PKCS#12; se compara el prefijo",
    ),
];

fn materialize(request: &Value, http: &str, docs: &str) -> String {
    serde_json::to_string(request)
        .unwrap()
        .replace("<HTTP>", http)
        .replace("<DOCS>", &docs.replace('\\', "\\\\"))
}

#[tokio::test]
async fn phase3_fixtures_match_python_agent() {
    let agent = common::test_agent();
    let http = common::serve_testdata().await;
    let dispatcher = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        agent.validation.clone(),
    );
    let docs = agent.docs.display().to_string();
    let norm = Norm {
        docs: docs.clone(),
        http: http.clone(),
        year: "<sin año>".into(),
    };

    let all = load_cases(&cases_dir()).unwrap();
    let mut failures = Vec::new();
    for name in PHASE3 {
        let case = all
            .iter()
            .find(|c| c.name == *name)
            .unwrap_or_else(|| panic!("falta el fixture {name}"));
        if *name == "validate_document-tampered" {
            // Mismo cambio que `_tamper()` de la captura: un byte dentro de lo firmado.
            let mut bytes = std::fs::read(agent.docs.join("TEMP/a4-default[F].pdf")).unwrap();
            let i = bytes.windows(8).position(|w| w == b"Pagina 1").unwrap();
            bytes[i..i + 8].copy_from_slice(b"PAGINA 9");
            std::fs::write(agent.docs.join("TEMP/tampered.pdf"), bytes).unwrap();
        }
        let raw = dispatcher
            .handle(&materialize(&case.request, &http, &docs))
            .await;
        let got_raw: Value = serde_json::from_str(&raw).unwrap();
        let mut got = norm.value(&got_raw, "");
        let mut want = case.response.clone();

        if want["status"] == "success"
            && want["action"]
                .as_str()
                .is_some_and(|a| a.starts_with("sign"))
        {
            // data y size dependen de los bytes del PDF: se verifica que sean coherentes.
            let data = base64::engine::general_purpose::STANDARD
                .decode(got_raw["data"].as_str().unwrap_or(""))
                .unwrap_or_default();
            if data.len() as u64 != got_raw["size"].as_u64().unwrap_or(0)
                || !data.starts_with(b"%PDF")
            {
                failures.push(format!("{name}: data/size incoherentes"));
            }
            for v in [&mut got, &mut want] {
                v["data"] = Value::Null;
                v["size"] = Value::Null;
            }
        }
        match *name {
            "sign_document-bad-pfx-password" => {
                let prefix = "No se pudo cargar el PFX (contraseña incorrecta?): ";
                if got["error"] != want["error"]
                    || !got["message"].as_str().unwrap_or("").starts_with(prefix)
                {
                    failures.push(format!("{name}\n  obtenido: {got}"));
                }
                continue;
            }
            "validate_document-tampered" => {
                let sig = &got["signatures"][0];
                let ok = got["valid"] == false
                    && sig["structural_valid"] == true
                    && sig["crypto_valid"] == false
                    && sig["error"].as_str().unwrap_or("").contains("modificado")
                    && got["message"]
                        .as_str()
                        .unwrap_or("")
                        .starts_with("Signature FirmaDigital1 crypto invalid");
                if !ok {
                    failures.push(format!(
                        "{name}: se esperaba detectar la alteración\n  obtenido: {got}"
                    ));
                }
                continue;
            }
            "sign_document-broken-xref" => {
                if got["error"] != want["error"]
                    || !got["message"]
                        .as_str()
                        .unwrap_or("")
                        .starts_with("No se pudo leer el PDF")
                {
                    failures.push(format!("{name}\n  obtenido: {got}"));
                }
                continue;
            }
            _ => {}
        }
        if got != want {
            failures.push(format!("{name}\n  esperado: {want}\n  obtenido: {got}"));
        }
    }

    // Salidas para validar a mano (Adobe Acrobat, FirmaPerú).
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("td-signed");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    for entry in std::fs::read_dir(agent.docs.join("TEMP"))
        .unwrap()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains("[F]") {
            std::fs::copy(entry.path(), out.join(name)).unwrap();
        }
    }
    eprintln!("PDFs firmados por Rust en {}", out.display());
    eprintln!("Diferencias intencionales: {DEVIATIONS:?}");
    assert!(
        failures.is_empty(),
        "{} diferencias con la versión 1.x:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
