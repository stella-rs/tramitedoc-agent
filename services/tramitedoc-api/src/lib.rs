//! Signing server: 1.x-compatible REST and gRPC (`tramitedoc.v1`) on the **same port**; gRPC needs HTTP/2 (h2c or an HTTP/2 proxy).

pub mod config;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use td_application::server::ServerUseCases;
use td_application::{
    CertificateUseCases, SigningConfig, SigningUseCases, Storage, ValidationUseCases,
};
use td_domain::model::CertificateDer;
use td_domain::ports::{Clock, Downloader, MachineInfoProvider, TrustList};
use td_domain::server::{AdminAuthenticator, ApiKeyRepository, AuditLog};

pub use config::ApiConfig;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Ports replaceable in tests.
pub struct ApiDeps {
    pub keys: Arc<dyn ApiKeyRepository>,
    pub audit: Arc<dyn AuditLog>,
    pub admins: Arc<dyn AdminAuthenticator>,
    pub downloader: Arc<dyn Downloader>,
    pub trust: Arc<dyn TrustList>,
    pub revocation: Option<Arc<dyn td_domain::ports::RevocationSource>>,
    pub machine: Arc<dyn MachineInfoProvider>,
    pub clock: Arc<dyn Clock>,
    pub extra_anchors: Vec<CertificateDer>,
}

/// "Windows" | "macOS" | "Linux" (for the PAdES audit "Ubicación").
pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        _ => "Linux",
    }
}

/// PEM/DER certificates from `TRUST_ANCHORS`; unreadable ones are warned about.
pub fn load_anchors(paths: &[String]) -> Vec<CertificateDer> {
    paths
        .iter()
        .flat_map(|p| match std::fs::read(p) {
            Ok(bytes) => td_pades::validate::certificates_from(&bytes),
            Err(e) => {
                tracing::warn!("No se pudo leer la raíz de confianza {p}: {e}");
                Vec::new()
            }
        })
        .map(CertificateDer)
        .collect()
}

pub fn use_cases(cfg: &ApiConfig, deps: ApiDeps, agent_version: &str) -> ServerUseCases {
    let validation = ValidationUseCases {
        files: Arc::new(td_os::LocalFileStore),
        downloader: deps.downloader.clone(),
        trust: deps.trust.clone(),
        extra_anchors: deps.extra_anchors,
        network: deps.revocation,
        clock: deps.clock.clone(),
        documents_path: PathBuf::new(),
    };
    let pkcs12: Arc<dyn td_domain::ports::Pkcs12Opener> = Arc::new(td_pkcs12::Pkcs12Files);
    let signing = SigningUseCases {
        files: Arc::new(td_os::LocalFileStore),
        downloader: deps.downloader.clone(),
        // No machine certificates: the server signs only with PKCS#12.
        certificates: CertificateUseCases::new(Vec::new(), deps.trust),
        pkcs12: pkcs12.clone(),
        timestampers: Arc::new(td_net::tsa::HttpTimestampers),
        machine: deps.machine,
        clock: deps.clock.clone(),
        config: SigningConfig {
            documents_path: PathBuf::new(),
            assets_dir: cfg.assets_path.clone(),
            agent_version: agent_version.into(),
            os_name: os_name().into(),
            contact_info: config::CONTACT_EMAIL.into(),
            default_logo_url: cfg.logo_url.clone(),
            default_tsa_url: cfg.tsa_url.clone(),
            storage: Storage::Memory,
        },
        ltv: cfg.ltv.then(|| validation.clone()),
    };
    ServerUseCases {
        keys: deps.keys,
        audit: deps.audit,
        admins: deps.admins,
        signing,
        validation,
        downloader: deps.downloader,
        pkcs12,
        clock: deps.clock,
        random: Arc::new(td_os::OsRandom),
    }
}

async fn access_log(req: Request, next: Next) -> Response {
    let (method, path) = (req.method().clone(), req.uri().path().to_string());
    let start = Instant::now();
    let resp = next.run(req).await;
    tracing::info!(
        "{method} {path} {} ({} ms)",
        resp.status().as_u16(),
        start.elapsed().as_millis()
    );
    resp
}

/// gRPC services mounted next to the REST API (`/{service}/{method}`).
pub const GRPC_SERVICES: [&str; 6] = [
    "tramitedoc.v1.SystemService",
    "tramitedoc.v1.SigningService",
    "tramitedoc.v1.DocumentService",
    "tramitedoc.v1.AdminService",
    "grpc.health.v1.Health",
    "grpc.reflection.v1.ServerReflection",
];

/// REST (`/api/*`) + gRPC mounted by service prefix (not `merge`) so any other route keeps the REST JSON 404.
pub async fn app(server: ServerUseCases) -> axum::Router {
    let grpc = td_grpc::server::api_routes(server.clone(), VERSION)
        .await
        .into_axum_router();
    let mut app = td_http::router(server, VERSION);
    for service in GRPC_SERVICES {
        app = app.route_service(
            &format!("/{service}/{{*method}}"),
            grpc.clone().into_service(),
        );
    }
    app.layer(axum::middleware::from_fn(access_log))
}
