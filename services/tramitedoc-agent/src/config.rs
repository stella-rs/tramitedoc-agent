//! `config.json` del agente. Mismas rutas y campos que el agente Python, más
//! los campos nuevos de la versión Rust (`grpc_port`, `allowed_origins`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_WS_PORT: u16 = 8765;
pub const DEFAULT_GRPC_PORT: u16 = 8766;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AgentConfig {
    pub websocket_port: u16,
    pub documents_path: String,
    pub temp_cleanup_hour: String,
    pub auto_create_year_folders: bool,
    pub log_level: String,
    pub tsl_url: String,
    pub logo_url: String,
    pub tsa_url: String,
    /// gRPC local (127.0.0.1). 0 = desactivado.
    pub grpc_port: u16,
    /// Orígenes permitidos para el WebSocket. Vacío = cualquiera (compatibilidad).
    pub allowed_origins: Vec<String>,
    /// `/ContactInfo` de las firmas.
    pub contact_email: String,
    /// Raíces de confianza adicionales a la TSL (rutas a certificados PEM o DER).
    pub trust_anchors: Vec<String>,
    /// Con TSA, agregar información de validación a largo plazo (PAdES-B-LT).
    pub ltv: bool,
    /// Validar consultando AIA, OCSP y CRL en línea.
    pub validation_online: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            websocket_port: DEFAULT_WS_PORT,
            documents_path: default_documents_path().display().to_string(),
            temp_cleanup_hour: "02:00".into(),
            auto_create_year_folders: true,
            log_level: "info".into(),
            tsl_url: "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml".into(),
            logo_url: String::new(),
            tsa_url: String::new(),
            grpc_port: DEFAULT_GRPC_PORT,
            allowed_origins: Vec::new(),
            contact_email: "otic@regionayacucho.gob.pe".into(),
            trust_anchors: Vec::new(),
            ltv: true,
            validation_online: true,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    /// No existía: se crearon los valores por defecto (y se intentó guardar).
    Created,
    /// No se pudo leer o interpretar: valores por defecto, sin sobrescribir.
    Invalid(String),
}

impl AgentConfig {
    /// Como `Config.load()` en Python: si no existe se crea; si está dañado se
    /// usan los valores por defecto sin tocar el archivo.
    pub fn load_or_create(path: &Path) -> (Self, LoadOutcome) {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<AgentConfig>(&text) {
                Ok(mut cfg) => {
                    if cfg.documents_path.is_empty() {
                        cfg.documents_path = default_documents_path().display().to_string();
                    }
                    (cfg, LoadOutcome::Loaded)
                }
                Err(e) => (Self::default(), LoadOutcome::Invalid(e.to_string())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let cfg = Self::default();
                if let Err(e) = cfg.save(path) {
                    eprintln!("No se pudo guardar config: {e}");
                }
                (cfg, LoadOutcome::Created)
            }
            Err(e) => (Self::default(), LoadOutcome::Invalid(e.to_string())),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)? + "\n")
    }

    /// `HH:MM` de la limpieza diaria de TEMP; `None` si el formato es inválido.
    pub fn cleanup_time(&self) -> Option<(u32, u32)> {
        let (h, m) = self.temp_cleanup_hour.split_once(':')?;
        let (h, m) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
        (h < 24 && m < 60).then_some((h, m))
    }
}

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// `%LOCALAPPDATA%\Tramitedoc` | `~/Library/Application Support/tramitedoc` | `~/.config/tramitedoc`.
/// Estado por usuario: nunca una ruta compartida entre usuarios de Windows.
pub fn state_dir() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(r"AppData\Local"))
            .join("Tramitedoc")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/tramitedoc")
    } else {
        home().join(".config/tramitedoc")
    }
}

pub fn config_path() -> PathBuf {
    state_dir().join("config.json")
}

pub fn log_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library/Logs/tramitedoc/agent.log")
    } else {
        state_dir().join("logs").join("agent.log")
    }
}

/// Archivo con el token del gRPC local.
pub fn grpc_token_path() -> PathBuf {
    state_dir().join("grpc-token")
}

/// Logos instalados (`logo.png`, `logo-vb.png`), en las mismas rutas que el agente Python.
pub fn assets_path() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Tramitedoc\assets")
    } else {
        state_dir().join("assets")
    }
}

pub fn default_documents_path() -> PathBuf {
    home().join("Documents").join("TDOCUMENTOS")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_python_config_and_fills_new_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"websocket_port": 9000, "documents_path": "/x/TDOC", "temp_cleanup_hour": "03:30",
                "auto_create_year_folders": true, "log_level": "debug"}"#,
        )
        .unwrap();
        let (cfg, outcome) = AgentConfig::load_or_create(&path);
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(
            (cfg.websocket_port, cfg.documents_path.as_str()),
            (9000, "/x/TDOC")
        );
        assert_eq!(cfg.cleanup_time(), Some((3, 30)));
        assert_eq!(cfg.grpc_port, DEFAULT_GRPC_PORT);
        assert!(cfg.allowed_origins.is_empty());
    }

    #[test]
    fn creates_when_missing_and_keeps_invalid_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.json");
        assert_eq!(AgentConfig::load_or_create(&path).1, LoadOutcome::Created);
        assert!(path.exists());

        std::fs::write(&path, "{roto").unwrap();
        assert!(matches!(
            AgentConfig::load_or_create(&path).1,
            LoadOutcome::Invalid(_)
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{roto");
    }

    #[test]
    fn cleanup_time_validation() {
        let mut cfg = AgentConfig::default();
        for (raw, want) in [
            ("02:00", Some((2, 0))),
            ("24:00", None),
            ("2", None),
            ("ab:cd", None),
        ] {
            cfg.temp_cleanup_hour = raw.into();
            assert_eq!(cfg.cleanup_time(), want, "{raw}");
        }
    }
}
