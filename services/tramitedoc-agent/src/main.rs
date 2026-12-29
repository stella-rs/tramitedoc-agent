//! tramitedoc desktop agent: WebSocket (SGD web) + local gRPC, and `update` for the installed update task.

// No console window on Windows (like `pyinstaller --noconsole`): Task Scheduler launches it and it logs to file.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::Path;

use tramitedoc_agent::config::{self, AgentConfig, LoadOutcome};
use tramitedoc_agent::runtime::{self, AgentDeps, VERSION};
use tramitedoc_agent::update::{self, Outcome};
use tramitedoc_agent::{build_use_cases, env, logging, policy};

const USAGE: &str = "Uso: tramitedoc-agent [serve | update [--check] | --version]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => serve(),
        Some("update") => std::process::exit(update_command(&args)),
        Some("--version" | "-V") => println!("tramitedoc-agent {VERSION}"),
        Some(other) => {
            eprintln!("{USAGE}  (argumento desconocido: {other})");
            std::process::exit(2);
        }
    }
}

/// config.json, then environment, then the machine policy (last word); logging goes to `log_file`.
fn load_config(log_file: &Path) -> AgentConfig {
    let (mut cfg, outcome) = AgentConfig::load_or_create(&config::config_path());
    let env_warnings = env::apply_process_env(&mut cfg);
    let machine_policy = policy::load(&policy::policy_path());
    logging::init(log_file, &cfg.log_level);
    if let LoadOutcome::Invalid(e) = &outcome {
        tracing::warn!("Error leyendo config ({e}). Usando valores por defecto.");
    }
    for w in env_warnings {
        tracing::warn!("Variable de entorno ignorada: {w}");
    }
    match machine_policy {
        Ok(Some(p)) => {
            if p.allowed_origins.is_some() {
                tracing::warn!(
                    "allowed_origins de la política ya no se usa: se aceptan páginas web de cualquier dominio"
                );
            }
            p.apply(&mut cfg);
            tracing::info!(
                "Política del equipo aplicada: {}",
                policy::policy_path().display()
            );
        }
        Ok(None) => {}
        // A broken policy must not open the agent to every page: serve only local apps (and do not update).
        Err(e) => {
            tracing::error!("Política del equipo ilegible ({e}): solo se atienden apps locales");
            cfg.local_only = true;
            cfg.trusted_apis.clear();
            cfg.confirm_signing = true;
            cfg.confirm_sites = true;
            cfg.auto_update = false;
        }
    }
    cfg
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime de tokio")
}

/// Exit code: 0 up to date / updated / disabled, 1 error, 2 bad arguments; `--check` prints and exits 10 when one is available.
fn update_command(args: &[String]) -> i32 {
    let check_only = match args.get(1).map(String::as_str) {
        None => false,
        Some("--check") => true,
        Some(other) => {
            eprintln!("{USAGE}  (argumento desconocido: {other})");
            return 2;
        }
    };
    #[cfg(windows)]
    if !check_only && let Some(code) = update::relaunch_from_copy(&args[..1]) {
        return code;
    }
    let log = if check_only {
        config::log_path()
    } else {
        update::log_path()
    };
    let cfg = load_config(&log);
    match runtime().block_on(update::run(&cfg, check_only)) {
        Ok(Outcome::Disabled) => {
            tracing::info!("Actualización automática desactivada (auto_update)");
            0
        }
        Ok(Outcome::UpToDate { latest }) => {
            tracing::info!(
                "v{VERSION} está al día (canal {}: v{latest})",
                cfg.update_channel
            );
            println!(
                "Al día: v{VERSION} (canal {}: v{latest})",
                cfg.update_channel
            );
            0
        }
        Ok(Outcome::Available { version }) => {
            println!("Nueva versión disponible: v{version} (instalada: v{VERSION})");
            10
        }
        Ok(Outcome::Installed { version }) => {
            println!("Actualizado a v{version}");
            0
        }
        Err(e) => {
            tracing::error!("No se pudo actualizar: {e}");
            eprintln!("No se pudo actualizar: {e}");
            1
        }
    }
}

fn serve() {
    // Single instance per session (Windows): Task Scheduler may launch it several times at once (logon, unlock, ...).
    let Some(_instance) = td_os::windows::acquire_single_instance("TramitedocAgentSingleton")
    else {
        println!("Tramitedoc Agent ya esta en ejecucion en esta sesion.");
        return;
    };

    let cfg = load_config(&config::log_path());
    tracing::info!("Iniciando Tramitedoc Agent v{VERSION} (Rust)");
    tracing::info!("Ruta de documentos: {}", cfg.documents_path);

    let code = runtime().block_on(async {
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
