//! Servidor de pruebas: casos de uso reales con repositorios en memoria,
//! administradores simulados (los mismos tokens de la captura) y un servidor
//! HTTP local con los PDFs y el PFX de prueba.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use td_application::server::ServerUseCases;
use td_application::server::memory::{MemoryAudit, MemoryKeys};
use td_domain::model::{MachineInfo, TrustedIssuers};
use td_domain::ports::{BoxFuture, MachineInfoProvider, TrustList};
use td_domain::server::{Admin, AdminAuthenticator};
use td_domain::{DomainError, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tramitedoc_api::{ApiConfig, ApiDeps};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Tokens de `contracts/rest/session.json` (`_fake_jwt` de la captura).
pub struct FakeAdmins;

impl AdminAuthenticator for FakeAdmins {
    fn authenticate<'a>(&'a self, token: &'a str) -> BoxFuture<'a, Result<Admin>> {
        Box::pin(async move {
            match token {
                "admin-token" => Ok(Admin {
                    subject: "admin-1".into(),
                }),
                "user-token" => Err(DomainError::forbidden("Se requiere rol admin")),
                "expired-token" => Err(DomainError::unauthenticated("Token expirado")),
                _ => Err(DomainError::unauthenticated(
                    "Token inválido: Not enough segments",
                )),
            }
        })
    }
}

pub struct NoTsl;

impl TrustList for NoTsl {
    fn trusted_issuers(&self) -> BoxFuture<'_, Arc<TrustedIssuers>> {
        Box::pin(async { Arc::new(TrustedIssuers::default()) })
    }
}

/// Identidad fija, la de la captura (va en la "Ubicación" PAdES).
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

/// Directorio servido: `source/*.pdf`, `fir.pfx` y `signed/` (salidas guardadas).
pub struct Www {
    pub dir: tempfile::TempDir,
    pub base: String,
}

impl Www {
    pub fn signed(&self) -> PathBuf {
        self.dir.path().join("signed")
    }
}

pub async fn serve_www() -> Www {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    std::fs::create_dir_all(dir.path().join("source")).unwrap();
    std::fs::create_dir_all(dir.path().join("signed")).unwrap();
    for e in std::fs::read_dir(root.join("testdata/pdf/source"))
        .unwrap()
        .flatten()
    {
        std::fs::copy(e.path(), dir.path().join("source").join(e.file_name())).unwrap();
    }
    std::fs::copy(
        root.join("testdata/pki/fir.p12"),
        dir.path().join("fir.pfx"),
    )
    .unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let served = dir.path().to_path_buf();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                continue;
            };
            let served = served.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/');
                let file = (!path.contains(".."))
                    .then(|| served.join(path))
                    .filter(|p| p.is_file());
                // Mismo texto que `http.server` de Python.
                let (head, body) = match file {
                    Some(p) => ("200 OK", std::fs::read(p).unwrap()),
                    None => ("404 File not found", b"not found".to_vec()),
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
    Www { dir, base }
}

pub fn test_config() -> ApiConfig {
    let mut cfg = ApiConfig::from_env().unwrap();
    cfg.tsa_url = String::new();
    cfg.logo_url = String::new();
    cfg.assets_path = repo_root().join("target/sin-assets");
    cfg.ltv = false;
    cfg
}

/// Casos de uso como los de la captura (agente Python 1.1.8 en macOS).
pub fn test_server(keys: Arc<MemoryKeys>) -> ServerUseCases {
    let pem = std::fs::read(repo_root().join("testdata/pki/root-ca.pem")).unwrap();
    let deps = ApiDeps {
        audit: Arc::new(MemoryAudit::new(keys.clone())),
        keys,
        admins: Arc::new(FakeAdmins),
        downloader: Arc::new(td_net::HttpDownloader::new().unwrap()),
        trust: Arc::new(NoTsl),
        revocation: None,
        machine: Arc::new(CaptureMachine),
        clock: Arc::new(td_os::SystemClock),
        extra_anchors: td_pades::validate::certificates_from(&pem)
            .into_iter()
            .map(td_domain::model::CertificateDer)
            .collect(),
    };
    let mut server = tramitedoc_api::use_cases(&test_config(), deps, "1.1.8");
    server.signing.config.os_name = "macOS".into();
    server
}

/// Levanta la app (REST + gRPC) en un puerto libre.
pub async fn spawn(server: ServerUseCases) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = tramitedoc_api::app(server).await;
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}
