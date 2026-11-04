//! Utilidades compartidas por las pruebas de integración del agente.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use td_application::{DesktopDeps, DesktopUseCases};
use td_domain::model::SignApp;
use td_domain::ports::{BoxFuture, Launcher, PdfConverter};
use td_domain::{DomainError, Result};
use td_os::{LocalFileStore, SignAppScanner, SystemClock, SystemMachineInfo};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Registra lo que se abre en lugar de abrirlo.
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

/// Sin LibreOffice ni Word (igual que el stub de la captura).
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

pub struct TestAgent {
    pub app: DesktopUseCases,
    pub docs: PathBuf,
    pub opened: Arc<Mutex<Vec<PathBuf>>>,
    _dir: tempfile::TempDir,
}

/// Agente con puertos reales (archivos, HTTP, reloj, equipo) salvo lo que
/// abriría ventanas o depende del software instalado.
pub fn test_agent() -> TestAgent {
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
    TestAgent {
        app,
        docs,
        opened,
        _dir: dir,
    }
}

/// Servidor HTTP mínimo que sirve `testdata/pdf/source/` bajo `/source/`.
pub async fn serve_testdata() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let root = repo_root().join("testdata/pdf");
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                continue;
            };
            let root = root.clone();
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
                let file = (!path.contains(".."))
                    .then(|| root.join(&path))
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
