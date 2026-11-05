//! Helpers shared by the agent integration tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use td_application::{
    CertificateUseCases, DesktopDeps, DesktopUseCases, SigningConfig, SigningUseCases,
    ValidationUseCases,
};
use td_domain::model::MachineInfo;
use td_domain::model::SignApp;
use td_domain::model::TrustedIssuers;
use td_domain::ports::MachineInfoProvider;
use td_domain::ports::{BoxFuture, Launcher, PdfConverter};
use td_domain::ports::{CertificateStore, TrustList};
use td_domain::{DomainError, Result};
use td_os::{LocalFileStore, SignAppScanner, SystemClock, SystemMachineInfo};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Records what would be opened instead of opening it.
#[derive(Default, Clone)]
pub struct RecordingLauncher(pub Arc<Mutex<Vec<PathBuf>>>);

impl Launcher for RecordingLauncher {
    fn open_file(&self, path: &Path) -> Result<()> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
    fn open_folder(&self, path: &Path) -> Result<()> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

/// No LibreOffice or Word (same as the capture stub).
pub struct NoConverter;

impl PdfConverter for NoConverter {
    fn convert<'a>(&'a self, _: &'a Path, _: &'a Path) -> BoxFuture<'a, Result<PathBuf>> {
        Box::pin(async {
            Err(DomainError::unavailable(
                "sin software de conversión (stub de prueba)",
            ))
        })
    }
}

/// TSL unavailable (fail-open).
pub struct NoTsl;

impl TrustList for NoTsl {
    fn trusted_issuers(&self) -> BoxFuture<'_, Arc<TrustedIssuers>> {
        Box::pin(async { Arc::new(TrustedIssuers::default()) })
    }
}

/// Fixed machine identity from the capture: the PAdES audit "Ubicación" includes user, IP and hostname.
pub struct CaptureMachine;

impl MachineInfoProvider for CaptureMachine {
    fn machine_info(&self) -> MachineInfo {
        MachineInfo {
            hostname: "td-capture".into(),
            username: "tester".into(),
            ip_address: "10.0.0.10".into(),
            ..Default::default()
        }
    }
}

pub struct TestAgent {
    pub app: DesktopUseCases,
    pub certs: CertificateUseCases,
    pub signing: SigningUseCases,
    pub validation: ValidationUseCases,
    pub docs: PathBuf,
    pub opened: Arc<Mutex<Vec<PathBuf>>>,
    _dir: tempfile::TempDir,
}

/// Agent with real ports (files, HTTP, clock, machine) except those opening windows or needing installed software.
pub fn test_agent() -> TestAgent {
    test_agent_with_stores(Vec::new())
}

pub fn test_agent_with_stores(stores: Vec<Arc<dyn CertificateStore>>) -> TestAgent {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("docs");
    std::fs::create_dir_all(docs.join("2020")).unwrap();
    std::fs::create_dir_all(docs.join("TEMP")).unwrap();
    let launcher = RecordingLauncher::default();
    let opened = launcher.0.clone();
    let deps = DesktopDeps {
        files: Arc::new(LocalFileStore),
        downloader: Arc::new(td_net::HttpDownloader::new().unwrap()),
        launcher: Arc::new(launcher),
        sign_apps: Arc::new(SignAppScanner::fixed(vec![SignApp {
            id: "refirma".into(),
            name: "ReFirma PDF".into(),
            path: "C:\\Program Files\\ReFirma\\ReFirma.exe".into(),
            version: "1.5.4".into(),
            is_default: true,
        }])),
        machine: Arc::new(SystemMachineInfo {
            agent_version: "0.1.0".into(),
            websocket_port: 8765,
        }),
        converter: Arc::new(NoConverter),
        clock: Arc::new(SystemClock),
    };
    let app = DesktopUseCases::new(
        deps,
        docs.clone(),
        "0.1.0",
        td_os::platform::python_platform(),
    );
    let certs = CertificateUseCases::new(stores, Arc::new(NoTsl));
    let signing = SigningUseCases {
        files: Arc::new(LocalFileStore),
        downloader: Arc::new(td_net::HttpDownloader::new().unwrap()),
        certificates: certs.clone(),
        pkcs12: Arc::new(td_pkcs12::Pkcs12Files),
        timestampers: Arc::new(td_net::tsa::HttpTimestampers),
        machine: Arc::new(CaptureMachine),
        clock: Arc::new(SystemClock),
        // Same as the capture (1.x 1.1.8 on macOS) so the PAdES "Ubicación" compares verbatim.
        config: SigningConfig {
            documents_path: docs.clone(),
            assets_dir: dir.path().join("sin-assets"),
            agent_version: "1.1.8".into(),
            os_name: "macOS".into(),
            contact_info: "otic@regionayacucho.gob.pe".into(),
            default_logo_url: String::new(),
            default_tsa_url: String::new(),
            storage: td_application::Storage::Disk,
        },
        ltv: None,
    };
    let validation = test_validation(&docs);
    TestAgent {
        app,
        certs,
        signing,
        validation,
        docs,
        opened,
        _dir: dir,
    }
}

/// Minimal HTTP server with the capture's content: `/*.pdf` (test PDFs), `/fir.pfx`, `/fau.pfx` and `/assets/logo.png`.
pub async fn serve_testdata() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let repo = repo_root();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                continue;
            };
            let repo = repo.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .to_string();
                let mapped = match path.as_str() {
                    "fir.pfx" => repo.join("testdata/test/pki/fir.p12"),
                    "fau.pfx" => repo.join("testdata/test/pki/fau.p12"),
                    "assets/logo.png" => repo.join("configs/assets/logo.png"),
                    p => repo.join("testdata/pdf").join(p),
                };
                let file = (!path.contains(".."))
                    .then_some(mapped)
                    .filter(|p| p.is_file());
                let (head, body) = match file {
                    Some(p) => ("200 OK", std::fs::read(p).unwrap()),
                    None => ("404 Not Found", b"not found".to_vec()),
                };
                let resp = format!(
                    "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });
    base
}

// Response normalization (the same one applied when capturing the fixtures).

use base64::Engine as _;
use serde_json::{Map, Value};

const VOLATILE: &[&str] = &[
    "hostname",
    "username",
    "ip_address",
    "mac_address",
    "platform_release",
    "platform_version",
    "architecture",
];

pub struct Norm {
    pub docs: String,
    pub http: String,
    pub year: String,
}

impl Norm {
    /// Same normalization as the `contracts/ws/cases/` fixtures.
    pub fn value(&self, v: &Value, key: &str) -> Value {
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

    pub fn text(&self, s: &str, key: &str) -> String {
        if VOLATILE.contains(&key) {
            return format!("<{}>", key.to_uppercase());
        }
        match key {
            "version" | "agent_version" => return "<VERSION>".into(),
            "platform" => return "<PLATFORM>".into(),
            // PDF signing date (`^D?:?\d{14}[-+Z]`).
            "date" if is_pdf_date(s) => return "<PDF_DATE>".into(),
            // Strict: `certificate_details` uses `data` for JSON as text.
            "data" if s.len() > 64 => {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(s) {
                    return format!("<base64:{}>", bytes.len());
                }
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

fn is_pdf_date(s: &str) -> bool {
    let s = s
        .strip_prefix("D:")
        .or_else(|| s.strip_prefix(':'))
        .unwrap_or(s);
    s.len() > 14
        && s[..14].bytes().all(|b| b.is_ascii_digit())
        && matches!(s.as_bytes()[14], b'-' | b'+' | b'Z')
}

/// Offline validation that trusts only the test CA.
pub fn test_validation(docs: &Path) -> ValidationUseCases {
    let pem = std::fs::read(repo_root().join("testdata/test/pki/root-ca.pem")).unwrap();
    ValidationUseCases {
        files: Arc::new(LocalFileStore),
        downloader: Arc::new(td_net::HttpDownloader::new().unwrap()),
        trust: Arc::new(NoTsl),
        extra_anchors: td_pades::validate::certificates_from(&pem)
            .into_iter()
            .map(td_domain::model::CertificateDer)
            .collect(),
        network: None,
        clock: Arc::new(SystemClock),
        documents_path: docs.to_path_buf(),
    }
}
