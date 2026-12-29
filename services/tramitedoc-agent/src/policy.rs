//! Installer-written machine policy: overrides the user's config.json so GPO/MDM control trusted APIs and updates.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::config::AgentConfig;

/// Only what an organization must control; absent fields leave the user's value.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MachinePolicy {
    /// No longer applied (2.0.0): web pages of any domain may use the agent. Read only to warn about old policies.
    pub allowed_origins: Option<serde_json::Value>,
    pub trusted_apis: Option<Vec<String>>,
    pub confirm_signing: Option<bool>,
    pub confirm_sites: Option<bool>,
    /// Signer contact stamped in signatures (the entity's support email).
    pub contact_email: Option<String>,
    pub update_url: Option<String>,
    pub update_channel: Option<String>,
    pub auto_update: Option<bool>,
    pub allow_unsigned_updates: Option<bool>,
}

/// `C:\Tramitedoc\policy.json` | `/Library/Application Support/tramitedoc/policy.json` | `/etc/tramitedoc/policy.json`.
pub fn policy_path() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Tramitedoc\policy.json")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support/tramitedoc/policy.json")
    } else {
        PathBuf::from("/etc/tramitedoc/policy.json")
    }
}

/// `Ok(None)` when there is no policy; an unreadable policy is an error (never silently ignored).
pub fn load(path: &Path) -> Result<Option<MachinePolicy>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl MachinePolicy {
    pub fn apply(self, cfg: &mut AgentConfig) {
        if let Some(v) = self.trusted_apis {
            cfg.trusted_apis = v;
        }
        if let Some(v) = self.confirm_signing {
            cfg.confirm_signing = v;
        }
        if let Some(v) = self.confirm_sites {
            cfg.confirm_sites = v;
        }
        if let Some(v) = self.contact_email {
            cfg.contact_email = v;
        }
        if let Some(v) = self.update_url {
            cfg.update_url = v;
        }
        if let Some(v) = self.update_channel {
            cfg.update_channel = v;
        }
        if let Some(v) = self.auto_update {
            cfg.auto_update = v;
        }
        // Only the policy (admin-written) can allow it: a user's config.json never reaches the SYSTEM/root updater anyway.
        cfg.allow_unsigned_updates = self.allow_unsigned_updates.unwrap_or(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_overrides_only_its_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("policy.json");
        assert_eq!(load(&path), Ok(None));
        std::fs::write(
            &path,
            r#"{"allowed_origins": ["https://sgd.gob.pe"], "confirm_signing": false, "contact_email": "oti@sgd.gob.pe"}"#,
        )
        .unwrap();
        let policy = load(&path).unwrap().unwrap();
        assert!(policy.allowed_origins.is_some(), "se lee para avisar");
        let mut cfg = AgentConfig {
            trusted_apis: vec!["https://api.gob.pe".into()],
            ..Default::default()
        };
        policy.apply(&mut cfg);
        assert!(!cfg.local_only, "allowed_origins ya no restringe");
        assert_eq!(cfg.trusted_apis, ["https://api.gob.pe"]);
        assert_eq!(cfg.contact_email, "oti@sgd.gob.pe");
        assert!(!cfg.confirm_signing);
        assert!(cfg.confirm_sites, "es otra opción");
        std::fs::write(&path, "{no es json").unwrap();
        assert!(load(&path).is_err());
    }
}
