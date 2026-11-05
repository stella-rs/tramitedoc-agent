//! TEMPORARY (do not commit): signs and validates with real .pfx files from TD_REAL_PFX_DIR / TD_REAL_PFX_PASSWORD.

mod common;

use std::sync::Arc;

use serde_json::{Value, json};
use td_application::ValidationUseCases;
use td_ws::Dispatcher;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Serves `/pfx/<i>` (the i-th .pfx) and `/a4.pdf`.
async fn serve(pfx: Vec<std::path::PathBuf>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let pdf = common::repo_root().join("testdata/pdf/source/a4-1p.pdf");
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                continue;
            };
            let (pfx, pdf) = (pfx.clone(), pdf.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let file = match path.strip_prefix("/pfx/") {
                    Some(i) => i.parse::<usize>().ok().and_then(|i| pfx.get(i).cloned()),
                    None if path == "/a4.pdf" => Some(pdf),
                    None => None,
                };
                let body = file.map(|p| std::fs::read(p).unwrap()).unwrap_or_default();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });
    base
}

fn summary(v: &Value) -> Value {
    let sigs: Vec<Value> = v["signatures"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| {
                    json!({"name": s["name"], "valid": s["valid"], "structural": s["structural_valid"],
                    "crypto": s["crypto_valid"], "trust_chain_verified": s["trust_chain_verified"], "error": s["error"]})
                })
                .collect()
        })
        .unwrap_or_default();
    json!({"status": v["status"], "valid": v["valid"], "message": v["message"], "signatures": sigs})
}

#[tokio::test]
async fn real_pfx_sign_and_validate() {
    let (Ok(dir), Ok(password)) = (
        std::env::var("TD_REAL_PFX_DIR"),
        std::env::var("TD_REAL_PFX_PASSWORD"),
    ) else {
        eprintln!("skipped: TD_REAL_PFX_DIR / TD_REAL_PFX_PASSWORD not set");
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn,td_application=info")
        .with_test_writer()
        .try_init();
    let mut pfx: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "pfx" || x == "p12"))
        .collect();
    pfx.sort();
    let http = serve(pfx.clone()).await;

    // Production trust: INDECOPI TSL online + OCSP/CRL, like the desktop binary.
    let trust: Arc<dyn td_domain::ports::TrustList> = Arc::new(
        td_net::tsl::TslClient::new("http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml").unwrap(),
    );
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

    for (i, path) in pfx.iter().enumerate() {
        println!("\n##### {}", path.file_name().unwrap().to_string_lossy());
        for (label, tsa) in [("B-B", ""), ("TSA", "http://timestamp.digicert.com")] {
            let file = format!("real-{i}-{label}.pdf");
            let req = json!({"action": "sign_document", "url": format!("{http}/a4.pdf"), "filename": file,
                "pfx_url": format!("{http}/pfx/{i}"), "pfx_password": password, "tsa_url": tsa,
                "cargo": "Prueba", "motivo": "Prueba de firma", "lugar": "Ayacucho, Peru"});
            let signed: Value =
                serde_json::from_str(&dispatcher.handle(&req.to_string()).await).unwrap();
            println!(
                "[{label}] sign: status={} message={} pages={}",
                signed["status"], signed["message"], signed["pages_stamped"]
            );
            if signed["status"] != "success" {
                continue;
            }
            let signed_name = signed["filename"].as_str().unwrap().to_string();
            let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("td-real-pfx");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::copy(
                agent.docs.join("TEMP").join(&signed_name),
                out.join(&signed_name),
            )
            .unwrap();
            let req = json!({"action": "validate_document", "filename": signed_name, "subfolder": "TEMP"});
            let v: Value =
                serde_json::from_str(&dispatcher.handle(&req.to_string()).await).unwrap();
            println!(
                "[{label}] validate: {}",
                serde_json::to_string_pretty(&summary(&v)).unwrap()
            );
        }
    }
}
