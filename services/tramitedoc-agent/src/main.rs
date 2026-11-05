//! Agente de escritorio de tramitedoc: WebSocket (SGD web) + gRPC local.

// Sin ventana de consola en Windows (como `pyinstaller --noconsole`): lo lanza
// el Programador de tareas en cada sesión y registra en su archivo de log.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use tramitedoc_agent::config::{self, AgentConfig, LoadOutcome};
use tramitedoc_agent::runtime::{self, AgentDeps, VERSION};
use tramitedoc_agent::{build_use_cases, logging};

fn main() {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        None | Some("serve") => {}
        Some("--version" | "-V") => return println!("tramitedoc-agent {VERSION}"),
        Some(other) => {
            eprintln!(
                "Uso: tramitedoc-agent [serve | --version]  (argumento desconocido: {other})"
            );
            std::process::exit(2);
        }
    }

    // Instancia única por sesión (Windows): el Programador de tareas puede
    // lanzar el agente varias veces casi a la vez (inicio, desbloqueo, ...).
    let Some(_instance) = td_os::windows::acquire_single_instance("TramitedocAgentSingleton")
    else {
        println!("Tramitedoc Agent ya esta en ejecucion en esta sesion.");
        return;
    };

    let (cfg, outcome) = AgentConfig::load_or_create(&config::config_path());
    logging::init(&config::log_path(), &cfg.log_level);
    if let LoadOutcome::Invalid(e) = &outcome {
        tracing::warn!("Error leyendo config ({e}). Usando valores por defecto.");
    }
    tracing::info!("Iniciando Tramitedoc Agent v{VERSION} (Rust)");
    tracing::info!("Ruta de documentos: {}", cfg.documents_path);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime de tokio");
    let code = rt.block_on(async {
        let deps = match AgentDeps::system(&cfg) {
            Ok(d) => d,
            Err(e) => {
                tracing::error!("No se pudo inicializar el agente: {e}");
                return 1;
            }
        };
        let uc = build_use_cases(&cfg, deps);
        match runtime::run(cfg, uc).await {
            Ok(()) => 0,
            Err(runtime::RunError::Folders(_)) => 1,
            // Puerto ocupado tras los reintentos: casi siempre otra instancia
            // (otra sesión, o la versión anterior durante una actualización).
            // Es un estado esperado: se cierra sin error.
            Err(runtime::RunError::Bind(e)) => {
                tracing::warn!(
                    "No se pudo iniciar el servidor WebSocket ({e}); probablemente otra instancia ya esta escuchando en el puerto. Cerrando."
                );
                0
            }
        }
    });
    std::process::exit(code);
}
