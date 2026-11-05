//! Signing report (ignored by default): signs the 17 reference cases with the test PKI (make test-sign) or real .pfx files (make test-real) and compares them with testdata/test/out.

mod common;
#[path = "signing_report/compare.rs"]
mod compare;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use compare::{compare, listing, validation_cell};
use serde_json::{Value, json};
use td_application::ValidationUseCases;
use td_ws::Dispatcher;
use td_ws::contract::{cases_dir, load_cases};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Reference cases in signing order (chained cases reuse earlier outputs from TEMP).
const CASES: &[&str] = &[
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
    "sign_membrete_document",
    "sign_document-second-signature",
    "sign_document-vb-stack",
    "sign_document-vb-orden",
];

const TSL_URL: &str = "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml";

fn testdata() -> PathBuf {
    common::repo_root().join("testdata")
}

/// Committed reference: the 17 cases signed with the test PKI, plus manifest.json.
fn reference_dir() -> PathBuf {
    testdata().join("test/out")
}

/// One signing run: certificates served as `fir.pfx`/`fau.pfx`, trust mode and output folder.
struct Run {
    title: String,
    fir: PathBuf,
    fau: PathBuf,
    password: String,
    tsa: String,
    /// INDECOPI TSL + online OCSP/CRL (real certificates) instead of the offline test root.
    online: bool,
    out: PathBuf,
    /// Rewrite the reference (testdata/test/out) instead of writing a comparison folder.
    update: bool,
}

/// Serves the source PDFs and logo like the capture, with `fir.pfx`/`fau.pfx` mapped to the run's certificates.
async fn serve(fir: PathBuf, fau: PathBuf) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let repo = common::repo_root();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                continue;
            };
            let (repo, fir, fau) = (repo.clone(), fir.clone(), fau.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/");
                let path = path.trim_start_matches('/');
                let file = match path {
                    "fir.pfx" => Some(fir),
                    "fau.pfx" => Some(fau),
                    "assets/logo.png" => Some(repo.join("configs/assets/logo.png")),
                    p if !p.contains("..") => Some(repo.join("testdata/pdf").join(p)),
                    _ => None,
                };
                let body = file.and_then(|p| std::fs::read(p).ok());
                let (status, body) = match body {
                    Some(b) => ("200 OK", b),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });
    base
}

fn materialize(request: &Value, http: &str, docs: &str, password: &str, tsa: &str) -> String {
    let mut request = request.clone();
    request["pfx_password"] = json!(password);
    if !tsa.is_empty() {
        request["tsa_url"] = json!(tsa);
    }
    serde_json::to_string(&request)
        .unwrap()
        .replace("<HTTP>", http)
        .replace("<DOCS>", &docs.replace('\\', "\\\\"))
}

async fn run_signing(run: &Run) -> (usize, usize) {
    if !run.update {
        let _ = std::fs::remove_dir_all(&run.out);
    }
    std::fs::create_dir_all(&run.out).unwrap();
    let (out, password, tsa) = (&run.out, run.password.as_str(), run.tsa.as_str());
    let http = serve(run.fir.clone(), run.fau.clone()).await;
    let mut agent = common::test_agent();
    let mut validation = common::test_validation(&agent.docs);
    if run.online {
        let trust: Arc<dyn td_domain::ports::TrustList> =
            Arc::new(td_net::tsl::TslClient::new(TSL_URL).unwrap());
        validation = ValidationUseCases {
            trust: trust.clone(),
            extra_anchors: Vec::new(),
            network: Some(Arc::new(td_net::revocation::HttpRevocation::new().unwrap())),
            ..validation
        };
        agent.signing.certificates = td_application::CertificateUseCases::new(Vec::new(), trust);
        agent.signing.ltv = Some(validation.clone());
    }
    let dispatcher = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        validation,
    );
    let docs = agent.docs.display().to_string();
    let reference = reference_dir();
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(reference.join("manifest.json")).unwrap())
            .unwrap();
    let cases_info: HashMap<String, (String, String)> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let s = |k: &str| f[k].as_str().unwrap_or("").to_string();
            (s("case"), (s("file"), s("description")))
        })
        .collect();
    let cases = load_cases(&cases_dir()).unwrap();

    let trust_label = if run.online {
        "TSL de INDECOPI y OCSP/CRL en línea"
    } else {
        "raíz de prueba (sin red)"
    };
    let tsa_label = if tsa.is_empty() {
        "ninguna (PAdES-B-B)"
    } else {
        tsa
    };
    let mut report = format!(
        "# {}\n\nConfianza: {trust_label}. TSA: {tsa_label}.\n\n",
        run.title
    );
    report.push_str("| Caso | Descripción | Firma | Diseño vs esperado | Validación |\n| --- | --- | --- | --- | --- |\n");
    let (mut ok, mut total) = (0, 0);
    for case_name in CASES {
        let case = cases.iter().find(|c| c.name == *case_name).expect("caso");
        let (file, description) = cases_info.get(*case_name).cloned().unwrap_or_default();
        total += 1;
        let raw = dispatcher
            .handle(&materialize(&case.request, &http, &docs, password, tsa))
            .await;
        let signed: Value = serde_json::from_str(&raw).unwrap();
        if signed["status"] != "success" {
            let _ = writeln!(
                report,
                "| `{case_name}` | {description} | ❌ {} | | |",
                signed["message"]
            );
            continue;
        }
        let produced = agent
            .docs
            .join("TEMP")
            .join(signed["filename"].as_str().unwrap());
        let expected_path = reference.join(&file);
        let expected = listing(&expected_path);
        if !run.update {
            let stem = file.trim_end_matches(".pdf");
            std::fs::copy(&expected_path, out.join(format!("{stem}.esperado.pdf"))).unwrap();
        }
        std::fs::copy(&produced, out.join(&file)).unwrap();

        let is_new = run.update && expected.is_empty();
        let (errors, notes) = if is_new {
            (Vec::new(), Vec::new())
        } else {
            compare(&expected, &listing(&produced))
        };
        let layout = match (errors.is_empty(), notes.is_empty()) {
            _ if is_new => "🆕 nuevo en la referencia".to_string(),
            (true, true) => "✅ igual".to_string(),
            (true, false) => format!(
                "✅ misma posición; tamaño según el texto: {}",
                notes.join("; ")
            ),
            (false, _) => format!("❌ {}", errors.join("; ")),
        };
        let req = json!({"action": "validate_document", "filename": signed["filename"], "subfolder": "TEMP"});
        let v: Value = serde_json::from_str(&dispatcher.handle(&req.to_string()).await).unwrap();
        if errors.is_empty() && v["valid"] == true {
            ok += 1;
        }
        let pages = signed["pages_stamped"].as_u64().unwrap_or(0);
        let _ = writeln!(
            report,
            "| `{file}` | {description} | ✅ {pages} pág. | {layout} | {} |",
            validation_cell(&v)
        );
    }
    let _ = writeln!(
        report,
        "\n**{ok}/{total}** casos con la posición esperada y firma válida. El tamaño del sello se ajusta al texto (nombre del firmante)."
    );
    std::fs::write(out.join("REPORT.md"), &report).unwrap();
    println!("{report}\n→ {}", out.join("REPORT.md").display());
    (ok, total)
}

#[tokio::test]
#[ignore = "on demand: make test-sign (UPDATE=1 rewrites testdata/test/out)"]
async fn test_pki() {
    let pki = testdata().join("test/pki");
    let update = std::env::var("TD_UPDATE_REFERENCE").is_ok_and(|v| v == "1");
    let run = Run {
        title: "PKI de prueba (fir.p12, fau.p12)".into(),
        fir: pki.join("fir.p12"),
        fau: pki.join("fau.p12"),
        password: "prueba123".into(),
        tsa: String::new(),
        online: false,
        out: if update {
            reference_dir()
        } else {
            common::repo_root().join("target/test-sign")
        },
        update,
    };
    let (ok, total) = run_signing(&run).await;
    assert_eq!(ok, total, "ver {}", run.out.join("REPORT.md").display());
}

#[tokio::test]
#[ignore = "needs real certificates in testdata/real/certs and TD_REAL_PFX_PASSWORD (make test-real)"]
async fn real_certificates() {
    let password = std::env::var("TD_REAL_PFX_PASSWORD").expect("TD_REAL_PFX_PASSWORD");
    let tsa = std::env::var("TD_REAL_TSA_URL").unwrap_or_default();
    let certs = testdata().join("real/certs");
    let mut pfx: Vec<PathBuf> = std::fs::read_dir(&certs)
        .unwrap_or_else(|_| panic!("crear {} con los .pfx", certs.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "pfx" || x == "p12"))
        .collect();
    pfx.sort();
    assert!(!pfx.is_empty(), "no hay .pfx en {}", certs.display());
    for path in pfx {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let run = Run {
            title: name.clone(),
            fir: path.clone(),
            fau: path,
            password: password.clone(),
            tsa: tsa.clone(),
            online: true,
            out: testdata().join("real/out").join(&name),
            update: false,
        };
        run_signing(&run).await;
    }
}
