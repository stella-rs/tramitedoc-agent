//! Configuración por variables de entorno (las mismas del agente Python en
//! modo API, `Config.from_env()`), más un `.env` opcional.

use std::net::SocketAddr;
use std::path::PathBuf;

pub const DEFAULT_TSL_URL: &str = "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml";
pub const CONTACT_EMAIL: &str = "otic@regionayacucho.gob.pe";

#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// `DATABASE_URL` (obligatoria).
    pub database_url: String,
    /// `TRAMITEDOC_API_HOST` (0.0.0.0) y `TRAMITEDOC_API_PORT` (8000).
    pub listen: SocketAddr,
    /// `TRAMITEDOC_LOG_LEVEL` o `LOG_LEVEL` (info).
    pub log_level: String,
    pub zitadel_issuer: String,
    pub zitadel_client_id: String,
    pub zitadel_project_id: String,
    /// `TSL_URL`: raíces de confianza (INDECOPI).
    pub tsl_url: String,
    /// `LOGO_URL`: logo por defecto si la petición no trae uno.
    pub logo_url: String,
    /// `TSA_URL`: sello de tiempo RFC 3161 (vacío = PAdES-B-B).
    pub tsa_url: String,
    /// `TRAMITEDOC_ASSETS_PATH`: `logo.png` / `logo-vb.png` instalados.
    pub assets_path: PathBuf,
    /// `TRUST_ANCHORS`: rutas PEM/DER separadas por comas.
    pub trust_anchors: Vec<String>,
    /// `LTV` (true): PAdES-B-LT cuando hay sello de tiempo.
    pub ltv: bool,
    /// `VALIDATION_ONLINE` (true): OCSP/CRL/AIA en línea al validar.
    pub validation_online: bool,
    /// `TRAMITEDOC_AUTO_MIGRATE` (true): migrar al iniciar, como el `entrypoint.sh` actual.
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
