//! Wiring of ports and servers.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use td_application::{
    CertificateUseCases, DesktopDeps, DesktopUseCases, SigningConfig, SigningUseCases,
    ValidationUseCases,
};
use td_domain::ports::{CertificateStore, Clock, TrustList};
use td_os::platform::python_platform;
use td_os::{
    LocalFileStore, OfficeConverter, SignAppScanner, SystemClock, SystemLauncher, SystemMachineInfo,
};
use td_ws::{Dispatcher, ServerConfig, WsServer};
use tokio::sync::watch;
use tracing::{error, info, warn};

use crate::config::{self, AgentConfig};
use crate::{scheduler, token};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Ports replaceable in tests.
pub struct AgentDeps {
    pub deps: DesktopDeps,
    pub certificates: CertificateUseCases,
    pub pkcs12: Arc<dyn td_domain::ports::Pkcs12Opener>,
    pub timestampers: Arc<dyn td_domain::ports::TimestamperFactory>,
    pub trust: Arc<dyn TrustList>,
    pub revocation: Option<Arc<dyn td_domain::ports::RevocationSource>>,
}

/// Agent use cases.
#[derive(Clone)]
pub struct UseCases {
    pub app: DesktopUseCases,
    pub certs: CertificateUseCases,
    pub signing: SigningUseCases,
    pub validation: ValidationUseCases,
}

/// Extra roots from `config.json` (PEM or DER); unreadable ones are warned about.
fn load_anchors(paths: &[String]) -> Vec<td_domain::model::CertificateDer> {
    paths
        .iter()
        .flat_map(|p| match std::fs::read(p) {
            Ok(bytes) => td_pades::validate::certificates_from(&bytes),
            Err(e) => {
                warn!("No se pudo leer la raíz de confianza {p}: {e}");
                Vec::new()
            }
        })
        .map(td_domain::model::CertificateDer)
        .collect()
}

pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        _ => "Linux",
    }
}

/// Per-platform certificate sources, in 1.x order.
fn certificate_stores(
    trust: &Arc<dyn TrustList>,
    clock: &Arc<dyn Clock>,
) -> Vec<Arc<dyn CertificateStore>> {
    #[cfg(windows)]
    {
        vec![Arc::new(td_certstore_windows::WindowsStore::new(
            trust.clone(),
            clock.clone(),
        ))]
    }
    #[cfg(target_os = "macos")]
    {
        let _ = trust;
        vec![
            Arc::new(td_dnie::DnieStore::pcsc(clock.clone())) as Arc<dyn CertificateStore>,
            Arc::new(td_certstore_macos::KeychainStore::user(clock.clone())),
        ]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = trust;
        vec![Arc::new(td_dnie::DnieStore::pcsc(clock.clone()))]
    }
}

impl AgentDeps {
    /// Real system implementations.
    pub fn system(cfg: &AgentConfig) -> Result<Self, td_domain::DomainError> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let trust: Arc<dyn TrustList> = Arc::new(td_net::tsl::TslClient::new(cfg.tsl_url.clone())?);
        Ok(Self {
            pkcs12: Arc::new(td_pkcs12::Pkcs12Files),
            timestampers: Arc::new(td_net::tsa::HttpTimestampers),
            revocation: if cfg.validation_online {
                Some(Arc::new(td_net::revocation::HttpRevocation::new()?))
            } else {
                None
            },
            trust: trust.clone(),
            certificates: CertificateUseCases::new(certificate_stores(&trust, &clock), trust),
            deps: DesktopDeps {
                files: Arc::new(LocalFileStore),
                downloader: Arc::new(td_net::HttpDownloader::new()?),
                launcher: Arc::new(SystemLauncher),
                sign_apps: Arc::new(SignAppScanner::detect()),
                machine: Arc::new(SystemMachineInfo {
                    agent_version: VERSION.into(),
                    websocket_port: cfg.websocket_port,
                }),
                converter: Arc::new(OfficeConverter),
                clock,
            },
        })
    }
}

pub fn build_use_cases(cfg: &AgentConfig, deps: AgentDeps) -> UseCases {
    let validation = ValidationUseCases {
        files: deps.deps.files.clone(),
        downloader: deps.deps.downloader.clone(),
        trust: deps.trust.clone(),
        extra_anchors: load_anchors(&cfg.trust_anchors),
        network: deps.revocation.clone(),
        clock: deps.deps.clock.clone(),
        documents_path: PathBuf::from(&cfg.documents_path),
    };
    let signing = SigningUseCases {
        files: deps.deps.files.clone(),
        downloader: deps.deps.downloader.clone(),
        certificates: deps.certificates.clone(),
        pkcs12: deps.pkcs12,
        timestampers: deps.timestampers,
        machine: deps.deps.machine.clone(),
        clock: deps.deps.clock.clone(),
        config: SigningConfig {
            documents_path: PathBuf::from(&cfg.documents_path),
            assets_dir: config::assets_path(),
            agent_version: VERSION.into(),
            os_name: os_name().into(),
            contact_info: cfg.contact_email.clone(),
            default_logo_url: cfg.logo_url.clone(),
            default_tsa_url: cfg.tsa_url.clone(),
            storage: td_application::Storage::Disk,
        },
        ltv: cfg.ltv.then(|| validation.clone()),
    };
    let app = DesktopUseCases::new(
        deps.deps,
        PathBuf::from(&cfg.documents_path),
        VERSION,
        python_platform(),
    );
    UseCases {
        app,
        certs: deps.certificates,
        signing,
        validation,
    }
}

#[derive(Debug)]
pub enum RunError {
    /// Couldn't create `documents_path` (1.x exited with code 1).
    Folders(td_domain::DomainError),
    /// The WebSocket port stayed busy after retries.
    Bind(std::io::Error),
}

/// Runs the agent until Ctrl+C or until the Windows session stops being the active console.
pub async fn run(cfg: AgentConfig, uc: UseCases) -> Result<(), RunError> {
    let UseCases {
        app,
        certs,
        signing,
        validation,
    } = uc;
    if let Err(e) = app.initialize_folders().await {
        error!("Error inicializando carpetas: {e}");
        return Err(RunError::Folders(e));
    }

    let mut ws_cfg = ServerConfig::loopback(cfg.websocket_port);
    ws_cfg.local_only = cfg.local_only;
    let ws = WsServer::bind(&ws_cfg).await.map_err(RunError::Bind)?;

    let (stop_tx, stop_rx) = watch::channel(false);
    let stopped = |mut rx: watch::Receiver<bool>| async move {
        let _ = rx.wait_for(|v| *v).await;
    };

    let mut dispatcher = Dispatcher::new(
        app.clone(),
        certs.clone(),
        signing.clone(),
        validation.clone(),
    );
    let confirmer: Option<std::sync::Arc<dyn td_domain::ports::SignConfirmer>> = cfg
        .confirm_signing
        .then(|| std::sync::Arc::new(td_os::OsConfirmer) as _);
    if let Some(c) = &confirmer {
        dispatcher = dispatcher.with_confirmer(c.clone());
    }
    if cfg.confirm_sites {
        let path = config::sites_path();
        info!("Páginas permitidas por el usuario: {}", path.display());
        dispatcher = dispatcher.with_sites(std::sync::Arc::new(td_os::FileSites { path }));
    }
    let journal = config::log_path().with_file_name("signatures.jsonl");
    info!("Registro local de firmas: {}", journal.display());
    dispatcher =
        dispatcher.with_journal(std::sync::Arc::new(td_os::JsonlJournal { path: journal }));
    match td_net::sessions::HttpSessionClient::new() {
        Ok(client) => {
            dispatcher = dispatcher.with_sessions(td_application::SessionSigning {
                signing: signing.clone(),
                client: std::sync::Arc::new(client),
                trusted_apis: cfg.trusted_apis.clone(),
                confirmer,
            })
        }
        Err(e) => error!("Firma por sesión deshabilitada: {e}"),
    }
    let ws_task = tokio::spawn(ws.serve(dispatcher, stopped(stop_rx.clone())));
    let grpc_task = spawn_grpc(
        &cfg,
        app.clone(),
        certs,
        signing,
        validation,
        stopped(stop_rx.clone()),
    )
    .await;
    let cleanup_task = tokio::spawn(scheduler::run_cleanup(app.clone(), cfg.cleanup_time()));

    tokio::select! {
        _ = tokio::signal::ctrl_c() => info!("Señal de interrupción recibida"),
        _ = session_watchdog() => info!("La sesion ya no es la consola activa (cambio de usuario); liberando el puerto."),
        _ = crate::update::binary_replaced() => info!("El binario del agente fue actualizado; reiniciando con la nueva versión."),
    }

    let _ = stop_tx.send(true);
    cleanup_task.abort();
    let _ = ws_task.await;
    if let Some(t) = grpc_task {
        let _ = t.await;
    }
    info!("Agente detenido");
    Ok(())
}

async fn spawn_grpc(
    cfg: &AgentConfig,
    app: DesktopUseCases,
    certs: CertificateUseCases,
    signing: SigningUseCases,
    validation: ValidationUseCases,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Option<tokio::task::JoinHandle<()>> {
    if cfg.grpc_port == 0 {
        info!("gRPC local desactivado (grpc_port = 0)");
        return None;
    }
    let listener =
        match tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, cfg.grpc_port)).await {
            Ok(l) => l,
            Err(e) => {
                warn!(
                    "No se pudo iniciar gRPC en 127.0.0.1:{} ({e}); se continúa solo con WebSocket",
                    cfg.grpc_port
                );
                return None;
            }
        };
    let tok = token::generate();
    if let Err(e) = token::write(&config::grpc_token_path(), &tok) {
        warn!("No se pudo guardar el token gRPC ({e}); gRPC desactivado");
        return None;
    }
    Some(tokio::spawn(async move {
        if let Err(e) =
            td_grpc::serve(listener, app, certs, signing, validation, tok, shutdown).await
        {
            error!("Servidor gRPC detenido con error: {e}");
        }
    }))
}

/// Resolves when the session stops being the active console (Windows only).
async fn session_watchdog() {
    if !cfg!(windows) {
        return std::future::pending().await;
    }
    loop {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if !td_os::windows::is_console_session_active() {
            return;
        }
    }
}
