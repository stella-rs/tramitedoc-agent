//! `tramitedoc-api [serve | migrate | create-key --name N [--check-domains]
//! [--expires-at ISO] | list-keys | --version]`
//!
//! Mismos comandos que el agente Python (`tramitedoc-agent api`, `migrate`,
//! `create-key`, `list-keys`).

use std::process::ExitCode;
use std::sync::Arc;

use td_application::server::ServerUseCases;
use td_domain::server::ApiKeyRepository;
use td_net::zitadel::{ZitadelConfig, ZitadelVerifier};
use td_os::{SystemClock, SystemMachineInfo};
use td_postgres::Postgres;
use tramitedoc_api::{ApiConfig, ApiDeps, VERSION, app, load_anchors, use_cases};

const USAGE: &str = "Uso: tramitedoc-api [serve | migrate | create-key --name NOMBRE [--check-domains] [--expires-at ISO8601] | list-keys | --version]";

enum Command {
    Serve,
    Migrate,
    CreateKey {
        name: String,
        check_domains: bool,
        expires_at: Option<String>,
    },
    ListKeys,
}

fn parse(args: &[String]) -> Result<Command, String> {
    match args.first().map(String::as_str) {
        None | Some("serve" | "api") => Ok(Command::Serve),
        Some("migrate") => Ok(Command::Migrate),
        Some("list-keys") => Ok(Command::ListKeys),
        Some("create-key") => {
            let (mut name, mut check_domains, mut expires_at) = (None, false, None);
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--name" => name = it.next().cloned(),
                    "--check-domains" => check_domains = true,
                    "--expires-at" => expires_at = it.next().cloned(),
                    other => return Err(format!("argumento desconocido: {other}")),
                }
            }
            let name = name
                .filter(|n| !n.trim().is_empty())
                .ok_or("create-key requiere --name")?;
            Ok(Command::CreateKey {
                name,
                check_domains,
                expires_at,
            })
        }
        Some(other) => Err(format!("comando desconocido: {other}")),
    }
}

fn init_logging(level: &str) {
    let filter = tracing_subscriber::EnvFilter::try_new(format!(
        "{level},sqlx=warn,hyper=warn,h2=warn,tower=warn"
    ))
    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

async fn connect(cfg: &ApiConfig) -> Result<Postgres, String> {
    if cfg.database_url.is_empty() {
        return Err("DATABASE_URL es requerido".into());
    }
    Postgres::connect(&cfg.database_url)
        .await
        .map_err(|e| e.to_string())
}

fn server_use_cases(cfg: &ApiConfig, db: Postgres) -> Result<ServerUseCases, String> {
    let db = Arc::new(db);
    let e = |e: td_domain::DomainError| e.to_string();
    let deps = ApiDeps {
        keys: db.clone(),
        audit: db,
        admins: Arc::new(
            ZitadelVerifier::new(ZitadelConfig {
                issuer: cfg.zitadel_issuer.clone(),
                client_id: cfg.zitadel_client_id.clone(),
                project_id: cfg.zitadel_project_id.clone(),
            })
            .map_err(e)?,
        ),
        downloader: Arc::new(td_net::HttpDownloader::new().map_err(e)?),
        trust: Arc::new(td_net::tsl::TslClient::new(cfg.tsl_url.clone()).map_err(e)?),
        revocation: if cfg.validation_online {
            Some(Arc::new(
                td_net::revocation::HttpRevocation::new().map_err(e)?,
            ))
        } else {
            None
        },
        machine: Arc::new(SystemMachineInfo {
            agent_version: VERSION.into(),
            websocket_port: 0,
        }),
        clock: Arc::new(SystemClock),
        extra_anchors: load_anchors(&cfg.trust_anchors),
    };
    Ok(use_cases(cfg, deps, VERSION))
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("Señal de apagado recibida");
}

async fn run(cmd: Command, cfg: ApiConfig) -> Result<(), String> {
    let db = connect(&cfg).await?;
    match cmd {
        Command::Migrate => {
            db.migrate().await.map_err(|e| e.to_string())?;
            println!("Migraciones completadas.");
        }
        Command::ListKeys => {
            let keys = db.list().await.map_err(|e| e.to_string())?;
            if keys.is_empty() {
                println!("No hay API keys registradas.");
            } else {
                println!("\n{:<38} {:<25} {:<8} Último uso", "ID", "Nombre", "Activa");
                println!("{}", "-".repeat(90));
                for k in keys {
                    let last = k
                        .last_used_at
                        .and_then(chrono::DateTime::from_timestamp_micros)
                        .map_or("nunca".into(), |t| t.format("%Y-%m-%d %H:%M").to_string());
                    let active = if k.is_active { "sí" } else { "no" };
                    println!("{:<38} {:<25} {active:<8} {last}", k.id, k.name);
                }
                println!();
            }
        }
        Command::CreateKey {
            name,
            check_domains,
            expires_at,
        } => {
            let expires_at = match expires_at {
                None => None,
                Some(s) => Some(
                    td_http::format::parse_iso(&s)
                        .ok_or_else(|| format!("--expires-at debe ser ISO 8601: {s}"))?,
                ),
            };
            let server = server_use_cases(&cfg, db)?;
            let (raw, _) = server
                .create_key(&name, check_domains, expires_at)
                .await
                .map_err(|e| e.to_string())?;
            println!("\nAPI Key creada para '{name}':");
            println!("  {raw}");
            println!("\nGuarda esta clave en un lugar seguro, no podrás verla de nuevo.\n");
        }
        Command::Serve => {
            if cfg.auto_migrate {
                tracing::info!("Ejecutando migraciones...");
                db.migrate().await.map_err(|e| e.to_string())?;
            }
            if cfg.zitadel_project_id.is_empty() {
                tracing::warn!(
                    "ZITADEL_PROJECT_ID no configurado: los endpoints de administración responderán 500"
                );
            }
            let server = server_use_cases(&cfg, db.clone())?;
            let listener = tokio::net::TcpListener::bind(cfg.listen)
                .await
                .map_err(|e| format!("No se pudo escuchar en {}: {e}", cfg.listen))?;
            tracing::info!(
                "Iniciando Tramitedoc API v{VERSION} (Rust) en {} (REST + gRPC)",
                cfg.listen
            );
            axum::serve(listener, app(server).await)
                .with_graceful_shutdown(shutdown())
                .await
                .map_err(|e| e.to_string())?;
            db.close().await;
            tracing::info!("Servidor detenido");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("--version" | "-V")) {
        println!("tramitedoc-api {VERSION}");
        return ExitCode::SUCCESS;
    }
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let cmd = match parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let _ = dotenvy::dotenv();
    let cfg = match ApiConfig::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error: {e}");
            return ExitCode::FAILURE;
        }
    };
    init_logging(&cfg.log_level);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime de tokio");
    match rt.block_on(run(cmd, cfg)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
