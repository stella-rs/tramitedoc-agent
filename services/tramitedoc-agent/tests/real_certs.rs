//! Real-certificate run (ignored by default): signs every golden case with each .pfx in testdata/real/certs and writes results + REPORT.md to testdata/real/out.

mod common;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use td_application::{SignatureListing, ValidationUseCases, signatures};
use td_ws::Dispatcher;
use td_ws::contract::{cases_dir, load_cases};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Golden cases in signing order (chained cases reuse earlier outputs from TEMP).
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

fn real_dir() -> PathBuf {
    common::repo_root().join("testdata/real")
}

/// Serves the source PDFs and logo like the capture, with `fir.pfx`/`fau.pfx` mapped to the real certificate.
async fn serve(pfx: PathBuf) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let repo = common::repo_root();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                continue;
            };
            let (repo, pfx) = (repo.clone(), pfx.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/");
                let path = path.trim_start_matches('/');
                let file = match path {
                    "fir.pfx" | "fau.pfx" => Some(pfx),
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

fn listing(path: &Path) -> Vec<SignatureListing> {
    std::fs::read(path)
        .ok()
        .and_then(|b| signatures::list(&b).ok())
        .unwrap_or_default()
}

/// Stamp corners (x0,y0), (x0,y1), (x1,y0), (x1,y1) of a `/Rect`.
fn corners(r: &[f64]) -> Vec<(f64, f64)> {
    match r {
        [x0, y0, x1, y1] => vec![(*x0, *y0), (*x0, *y1), (*x1, *y0), (*x1, *y1)],
        _ => Vec::new(),
    }
}

fn size(r: &[f64]) -> String {
    match r {
        [x0, y0, x1, y1] => format!("{:.1}×{:.1}", x1 - x0, y1 - y0),
        _ => "-".into(),
    }
}

/// Compares the layout with the golden PDF: errors (count, fields, V°B°, anchor corner) and notes (size follows the text).
fn compare(expected: &[SignatureListing], got: &[SignatureListing]) -> (Vec<String>, Vec<String>) {
    let (mut errors, mut notes) = (Vec::new(), Vec::new());
    if expected.len() != got.len() {
        errors.push(format!(
            "firmas: esperado {}, obtenido {}",
            expected.len(),
            got.len()
        ));
    }
    for (e, g) in expected.iter().zip(got) {
        let field = &e.field_name;
        if *field != g.field_name {
            errors.push(format!(
                "campo: esperado {field}, obtenido {}",
                g.field_name
            ));
        }
        if e.is_visto_bueno != g.is_visto_bueno {
            errors.push(format!(
                "{field}: V°B° esperado {}, obtenido {}",
                e.is_visto_bueno, g.is_visto_bueno
            ));
        }
        let close =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() <= 0.5 && (a.1 - b.1).abs() <= 0.5;
        let (ce, cg) = (corners(&e.rect), corners(&g.rect));
        if ce.len() == cg.len() && ce.iter().zip(&cg).all(|(a, b)| close(*a, *b)) {
            continue;
        }
        if ce.iter().zip(&cg).any(|(a, b)| close(*a, *b)) {
            notes.push(format!("{field}: {} → {}", size(&e.rect), size(&g.rect)));
        } else {
            errors.push(format!(
                "{field}: posición esperada {:?}, obtenida {:?}",
                e.rect, g.rect
            ));
        }
    }
    (errors, notes)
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

fn validation_cell(v: &Value) -> String {
    let sigs = v["signatures"].as_array().cloned().unwrap_or_default();
    let trusted = sigs.iter().all(|s| s["trust_chain_verified"] == true);
    let errors: Vec<String> = sigs
        .iter()
        .filter_map(|s| {
            s["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .map(String::from)
        })
        .collect();
    let verdict = if v["valid"] == true {
        "✅ válido"
    } else {
        "❌ no válido"
    };
    let chain = if trusted {
        "cadena INDECOPI ✅"
    } else {
        "cadena ❌"
    };
    if errors.is_empty() {
        format!("{verdict}, {chain}")
    } else {
        format!("{verdict}, {chain}: {}", errors.join("; "))
    }
}

async fn run_certificate(pfx: &Path, password: &str, tsa: &str, out: &Path) -> (usize, usize) {
    let http = serve(pfx.to_path_buf()).await;
    let trust: Arc<dyn td_domain::ports::TrustList> =
        Arc::new(td_net::tsl::TslClient::new(TSL_URL).unwrap());
    let mut agent = common::test_agent();
    let validation = ValidationUseCases {
        trust: trust.clone(),
        extra_anchors: Vec::new(),
        network: Some(Arc::new(td_net::revocation::HttpRevocation::new().unwrap())),
        ..common::test_validation(&agent.docs)
    };
    agent.signing.certificates = td_application::CertificateUseCases::new(Vec::new(), trust);
    agent.signing.ltv = Some(validation.clone());
    let dispatcher = Dispatcher::new(
        agent.app.clone(),
        agent.certs.clone(),
        agent.signing.clone(),
        validation,
    );
    let docs = agent.docs.display().to_string();

    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(common::repo_root().join("testdata/golden/manifest.json"))
            .unwrap(),
    )
    .unwrap();
    let golden: HashMap<String, (String, String)> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let s = |k: &str| f[k].as_str().unwrap_or("").to_string();
            (s("case"), (s("file"), s("description")))
        })
        .collect();
    let cases = load_cases(&cases_dir()).unwrap();

    let name = pfx.file_stem().unwrap().to_string_lossy().to_string();
    let mut report = format!(
        "# {name}\n\nTSA: {}\n\n",
        if tsa.is_empty() {
            "ninguna (PAdES-B-B)"
        } else {
            tsa
        }
    );
    report.push_str("| Caso | Descripción | Firma | Diseño vs esperado | Validación |\n| --- | --- | --- | --- | --- |\n");
    let (mut ok, mut total) = (0, 0);
    for case_name in CASES {
        let case = cases.iter().find(|c| c.name == *case_name).expect("caso");
        let (file, description) = golden.get(*case_name).cloned().unwrap_or_default();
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
        std::fs::copy(&produced, out.join(&file)).unwrap();
        let expected_path = common::repo_root().join("testdata/golden").join(&file);
        let stem = file.trim_end_matches(".pdf");
        std::fs::copy(&expected_path, out.join(format!("{stem}.esperado.pdf"))).unwrap();

        let (errors, notes) = compare(&listing(&expected_path), &listing(&produced));
        let layout = match (errors.is_empty(), notes.is_empty()) {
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
        "\n**{ok}/{total}** casos con la posición esperada y firma válida. El tamaño del sello se ajusta al nombre del firmante, que no es el del certificado de prueba."
    );
    std::fs::write(out.join("REPORT.md"), &report).unwrap();
    println!("{report}");
    (ok, total)
}

#[tokio::test]
#[ignore = "needs real certificates in testdata/real/certs and TD_REAL_PFX_PASSWORD (make test-real)"]
async fn real_certificates() {
    let password = std::env::var("TD_REAL_PFX_PASSWORD").expect("TD_REAL_PFX_PASSWORD");
    let tsa = std::env::var("TD_REAL_TSA_URL").unwrap_or_default();
    let certs = real_dir().join("certs");
    let mut pfx: Vec<PathBuf> = std::fs::read_dir(&certs)
        .unwrap_or_else(|_| panic!("crear {} con los .pfx", certs.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "pfx" || x == "p12"))
        .collect();
    pfx.sort();
    assert!(!pfx.is_empty(), "no hay .pfx en {}", certs.display());
    for path in &pfx {
        let out = real_dir().join("out").join(path.file_stem().unwrap());
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let (ok, total) = run_certificate(path, &password, &tsa, &out).await;
        println!(
            "{}: {ok}/{total} → {}",
            path.display(),
            out.join("REPORT.md").display()
        );
    }
}
