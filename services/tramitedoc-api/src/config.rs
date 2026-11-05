//! Configuration from environment variables (same as 1.x API mode `Config.from_env()`) plus an optional `.env`.

use std::net::SocketAddr;
use std::path::PathBuf;

pub const DEFAULT_TSL_URL: &str = "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml";
pub const CONTACT_EMAIL: &str = "otic@regionayacucho.gob.pe";

#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// `DATABASE_URL` (required).
    pub database_url: String,
    /// `TRAMITEDOC_API_HOST` (0.0.0.0) and `TRAMITEDOC_API_PORT` (8000).
    pub listen: SocketAddr,
    /// `TRAMITEDOC_LOG_LEVEL` or `LOG_LEVEL` (info).
    pub log_level: String,
    pub zitadel_issuer: String,
    pub zitadel_client_id: String,
    pub zitadel_project_id: String,
    /// `TSL_URL`: trust roots (INDECOPI).
    pub tsl_url: String,
    /// `LOGO_URL`: default logo when the request has none.
    pub logo_url: String,
    /// `TSA_URL`: RFC 3161 timestamp (empty = PAdES-B-B).
    pub tsa_url: String,
    /// `TRAMITEDOC_ASSETS_PATH`: installed `logo.png` / `logo-vb.png`.
    pub assets_path: PathBuf,
    /// `TRUST_ANCHORS`: comma-separated PEM/DER paths.
    pub trust_anchors: Vec<String>,
    /// `LTV` (true): PAdES-B-LT when there is a timestamp.
    pub ltv: bool,
    /// `VALIDATION_ONLINE` (true): online OCSP/CRL/AIA when validating.
    pub validation_online: bool,
    /// `TRAMITEDOC_AUTO_MIGRATE` (true): run DB migrations on startup, like the current `entrypoint.sh`.
    pub auto_migrate: bool,
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default().trim().to_string()
}

fn flag(name: &str, default: bool) -> bool {
    match var(name).to_ascii_lowercase().as_str() {
        "" => default,
        "1" | "true" | "yes" | "on" => true,
        _ => false,
    }
}

impl ApiConfig {
    pub fn from_env() -> Result<Self, String> {
        let port = match var("TRAMITEDOC_API_PORT").as_str() {
            "" => 8000,
            p => p
                .parse()
                .map_err(|_| format!("TRAMITEDOC_API_PORT inválido: {p}"))?,
        };
        let host = match var("TRAMITEDOC_API_HOST").as_str() {
            "" => "0.0.0.0".to_string(),
            h => h.to_string(),
        };
        let listen = format!("{host}:{port}")
            .parse()
            .map_err(|_| format!("TRAMITEDOC_API_HOST inválido: {host}"))?;
        let log_level = [var("TRAMITEDOC_LOG_LEVEL"), var("LOG_LEVEL")]
            .into_iter()
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "info".into());
        let assets_path = match var("TRAMITEDOC_ASSETS_PATH").as_str() {
            "" => std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(".config/tramitedoc/assets"),
            p => PathBuf::from(p),
        };
        Ok(Self {
            database_url: var("DATABASE_URL"),
            listen,
            log_level,
            zitadel_issuer: var("ZITADEL_ISSUER"),
            zitadel_client_id: var("ZITADEL_CLIENT_ID"),
            zitadel_project_id: var("ZITADEL_PROJECT_ID"),
            tsl_url: match var("TSL_URL").as_str() {
                "" => DEFAULT_TSL_URL.into(),
                u => u.into(),
            },
            logo_url: var("LOGO_URL"),
            tsa_url: var("TSA_URL"),
            assets_path,
            trust_anchors: var("TRUST_ANCHORS")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            ltv: flag("LTV", true),
            validation_online: flag("VALIDATION_ONLINE", true),
            auto_migrate: flag("TRAMITEDOC_AUTO_MIGRATE", true),
        })
    }
}
