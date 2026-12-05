//! Agent `config.json`: same paths and fields as 1.x plus the Rust-only ones (`grpc_port`, `allowed_origins`, `trusted_apis`).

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
    /// Local gRPC (127.0.0.1); 0 = disabled.
    pub grpc_port: u16,
    /// Web pages that may use the agent: empty or `*` = any domain (the default, one installer for every institution);
    /// `https://sgd.example.gob.pe` or `https://*.gob.pe` restrict them.
    pub allowed_origins: Vec<String>,
    /// Only local apps, whatever `allowed_origins` says (unreadable machine policy); never saved.
    #[serde(skip)]
    pub local_only: bool,
    /// Signature `/ContactInfo`; empty = omitted.
    pub contact_email: String,
    /// Trust roots in addition to the TSL (paths to PEM or DER certificates).
    pub trust_anchors: Vec<String>,
    /// With a TSA, add long-term validation info (PAdES-B-LT).
    pub ltv: bool,
    /// Validate by querying AIA, OCSP and CRL online.
    pub validation_online: bool,
    /// tramitedoc-api base URLs whose DNIe sign sessions this agent accepts; empty = none.
    pub trusted_apis: Vec<String>,
    /// Ask the user in a native dialog before a web page (not a local app) signs.
    pub confirm_signing: bool,
    /// Update server: `<update_url>/<update_channel>.json` and `v<version>/` (the R2 bucket's domain).
    pub update_url: String,
    /// `latest` (everyone) or `beta` (pilot group).
    pub update_channel: String,
    /// Let the installed update task apply new versions (the machine policy decides on managed PCs).
    pub auto_update: bool,
    /// Accept unsigned updates while the installed agent is unsigned (betas only); only the machine policy sets it.
    #[serde(skip)]
    pub allow_unsigned_updates: bool,
}

pub const DEFAULT_UPDATE_URL: &str = "https://sign.stella.org.pe";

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
            local_only: false,
            contact_email: String::new(),
            trust_anchors: Vec::new(),
            ltv: true,
            validation_online: true,
            trusted_apis: Vec::new(),
            confirm_signing: true,
            update_url: DEFAULT_UPDATE_URL.into(),
            update_channel: "latest".into(),
            auto_update: true,
            allow_unsigned_updates: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    /// Didn't exist: defaults were created (and saving was attempted).
    Created,
    /// Couldn't be read or parsed: defaults, without overwriting.
    Invalid(String),
}

impl AgentConfig {
    /// Like 1.x `Config.load()`: created if missing; if corrupt, defaults are used without touching the file.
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

    /// `HH:MM` of the daily TEMP cleanup; `None` if the format is invalid.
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

/// Per-user dir (never shared): `%LOCALAPPDATA%\Tramitedoc` | `~/Library/Application Support/tramitedoc` | `~/.config/tramitedoc`.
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

/// File holding the local gRPC token.
pub fn grpc_token_path() -> PathBuf {
    state_dir().join("grpc-token")
}

/// Installed logos (`logo.png`, `logo-vb.png`) at the same paths as 1.x.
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
