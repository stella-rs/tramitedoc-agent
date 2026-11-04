//! Cableado de puertos y servidores.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use td_application::{DesktopDeps, DesktopUseCases};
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

/// Puertos reemplazables en pruebas.
pub struct AgentDeps {
    pub deps: DesktopDeps,
}

impl AgentDeps {
    /// Implementaciones reales del sistema.
    pub fn system(cfg: &AgentConfig) -> Result<Self, td_domain::DomainError> {
        Ok(Self {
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
                clock: Arc::new(SystemClock),
            },
        })
    }
}

pub fn build_use_cases(cfg: &AgentConfig, deps: AgentDeps) -> DesktopUseCases {
    DesktopUseCases::new(
        deps.deps,
        PathBuf::from(&cfg.documents_path),
        VERSION,
        python_platform(),
    )
}

#[derive(Debug)]
pub enum RunError {
    /// No se pudo crear `documents_path` (el agente Python salía con código 1).
    Folders(td_domain::DomainError),
    /// El puerto WebSocket siguió ocupado tras los reintentos.
    Bind(std::io::Error),
}

/// Ejecuta el agente hasta Ctrl+C o hasta que la sesión de Windows deje de
/// ser la consola activa.
pub async fn run(cfg: AgentConfig, app: DesktopUseCases) -> Result<(), RunError> {
    if let Err(e) = app.initialize_folders().await {
        error!("Error inicializando carpetas: {e}");
        return Err(RunError::Folders(e));
    }

    let mut ws_cfg = ServerConfig::loopback(cfg.websocket_port);
    ws_cfg.allowed_origins = cfg.allowed_origins.clone();
    let ws = WsServer::bind(&ws_cfg).await.map_err(RunError::Bind)?;

    let (stop_tx, stop_rx) = watch::channel(false);
    let stopped = |mut rx: watch::Receiver<bool>| async move {
        let _ = rx.wait_for(|v| *v).await;
    };

    let ws_task = tokio::spawn(ws.serve(Dispatcher::new(app.clone()), stopped(stop_rx.clone())));
    let grpc_task = spawn_grpc(&cfg, app.clone(), stopped(stop_rx.clone())).await;
    let cleanup_task = tokio::spawn(scheduler::run_cleanup(app.clone(), cfg.cleanup_time()));

    tokio::select! {
        _ = tokio::signal::ctrl_c() => info!("Señal de interrupción recibida"),
        _ = session_watchdog() => info!("La sesion ya no es la consola activa (cambio de usuario); liberando el puerto."),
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
        if let Err(e) = td_grpc::serve(listener, app, tok, shutdown).await {
            error!("Servidor gRPC detenido con error: {e}");
        }
    }))
}

/// Se resuelve cuando la sesión deja de ser la consola activa (solo Windows).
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
