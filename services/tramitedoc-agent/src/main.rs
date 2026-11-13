//! tramitedoc desktop agent: WebSocket (SGD web) + local gRPC.

// No console window on Windows (like `pyinstaller --noconsole`): Task Scheduler launches it and it logs to file.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use tramitedoc_agent::config::{self, AgentConfig, LoadOutcome};
use tramitedoc_agent::runtime::{self, AgentDeps, VERSION};
use tramitedoc_agent::{build_use_cases, env, logging, policy};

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

    // Single instance per session (Windows): Task Scheduler may launch it several times at once (logon, unlock, ...).
    let Some(_instance) = td_os::windows::acquire_single_instance("TramitedocAgentSingleton")
    else {
        println!("Tramitedoc Agent ya esta en ejecucion en esta sesion.");
        return;
    };

    let (mut cfg, outcome) = AgentConfig::load_or_create(&config::config_path());
    // Environment overrides config.json; the machine policy below still has the last word.
    let env_warnings = env::apply_process_env(&mut cfg);
    let machine_policy = policy::load(&policy::policy_path());
    logging::init(&config::log_path(), &cfg.log_level);
    if let LoadOutcome::Invalid(e) = &outcome {
        tracing::warn!("Error leyendo config ({e}). Usando valores por defecto.");
    }
    for w in env_warnings {
        tracing::warn!("Variable de entorno ignorada: {w}");
    }
    match machine_policy {
        Ok(Some(p)) => {
            p.apply(&mut cfg);
            tracing::info!(
                "Política del equipo aplicada: {}",
                policy::policy_path().display()
            );
        }
        Ok(None) => {}
        // A broken policy must not open the agent to every page: serve only local apps.
        Err(e) => {
            tracing::error!("Política del equipo ilegible ({e}): solo se atienden apps locales");
            cfg.allowed_origins.clear();
            cfg.trusted_apis.clear();
            cfg.confirm_signing = true;
        }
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
            // Port still busy after retries: almost always another instance (other session or upgrade), so exit cleanly.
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
