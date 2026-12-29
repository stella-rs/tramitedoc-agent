//! `APP__SECTION__KEY` environment overrides: config.json < environment < machine policy.

use crate::config::AgentConfig;

pub const PREFIX: &str = "APP__";

/// Applies every recognized variable of the process environment; returns one warning per ignored variable.
pub fn apply_process_env(cfg: &mut AgentConfig) -> Vec<String> {
    apply(cfg, std::env::vars())
}

/// Applies `(name, value)` pairs; unknown names and unparsable values are skipped with a warning.
pub fn apply(
    cfg: &mut AgentConfig,
    vars: impl IntoIterator<Item = (String, String)>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for (name, value) in vars {
        let Some(key) = name.strip_prefix(PREFIX) else {
            continue;
        };
        if let Err(e) = set(cfg, &key.to_ascii_uppercase(), value.trim()) {
            warnings.push(format!("{name}: {e}"));
        }
    }
    warnings
}

fn set(cfg: &mut AgentConfig, key: &str, v: &str) -> Result<(), String> {
    match key {
        // Local servers.
        "SERVER__WS_PORT" => cfg.websocket_port = port(v)?,
        "SERVER__GRPC_PORT" => cfg.grpc_port = port(v)?,
        // Who may use the agent.
        "SECURITY__TRUSTED_APIS" => cfg.trusted_apis = list(v),
        "SECURITY__CONFIRM_SIGNING" => cfg.confirm_signing = boolean(v)?,
        "SECURITY__CONFIRM_SITES" => cfg.confirm_sites = boolean(v)?,
        // Documents folder.
        "DOCUMENTS__PATH" => cfg.documents_path = non_empty(v)?,
        "DOCUMENTS__AUTO_CREATE_YEAR_FOLDERS" => cfg.auto_create_year_folders = boolean(v)?,
        "DOCUMENTS__TEMP_CLEANUP_HOUR" => {
            let probe = AgentConfig {
                temp_cleanup_hour: v.into(),
                ..AgentConfig::default()
            };
            probe.cleanup_time().ok_or("se espera HH:MM")?;
            cfg.temp_cleanup_hour = v.into();
        }
        // Logging.
        "LOG__LEVEL" => cfg.log_level = non_empty(v)?,
        // Signature appearance and timestamping.
        "SIGNING__TSA_URL" => cfg.tsa_url = v.into(),
        "SIGNING__LTV" => cfg.ltv = boolean(v)?,
        "SIGNING__LOGO_URL" => cfg.logo_url = v.into(),
        "SIGNING__CONTACT_EMAIL" => cfg.contact_email = v.into(),
        // Signature validation and trust.
        "VALIDATION__TSL_URL" => cfg.tsl_url = non_empty(v)?,
        "VALIDATION__TRUST_ANCHORS" => cfg.trust_anchors = list(v),
        "VALIDATION__ONLINE" => cfg.validation_online = boolean(v)?,
        // Automatic updates (allow_unsigned_updates is policy-only).
        "UPDATE__URL" => cfg.update_url = non_empty(v)?,
        "UPDATE__CHANNEL" => {
            if !matches!(v, "latest" | "beta") {
                return Err(format!("canal latest|beta: {v:?}"));
            }
            cfg.update_channel = v.into();
        }
        "UPDATE__AUTO" => cfg.auto_update = boolean(v)?,
        _ => return Err("variable desconocida".into()),
    }
    Ok(())
}

fn port(v: &str) -> Result<u16, String> {
    v.parse().map_err(|_| format!("puerto inválido: {v:?}"))
}

fn boolean(v: &str) -> Result<bool, String> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(format!("se espera true/false: {v:?}")),
    }
}

/// Comma-separated; empty string = empty list.
fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn non_empty(v: &str) -> Result<String, String> {
    if v.is_empty() {
        Err("no puede estar vacío".into())
    } else {
        Ok(v.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn overrides_grouped_fields() {
        let mut cfg = AgentConfig::default();
        let warnings = apply(
            &mut cfg,
            vars(&[
                ("APP__SERVER__WS_PORT", "9000"),
                ("APP__SERVER__GRPC_PORT", "0"),
                (
                    "APP__SECURITY__TRUSTED_APIS",
                    " https://a.gob.pe , https://b.gob.pe ,",
                ),
                ("APP__SECURITY__CONFIRM_SIGNING", "off"),
                ("APP__SECURITY__CONFIRM_SITES", "0"),
                ("APP__DOCUMENTS__TEMP_CLEANUP_HOUR", "03:15"),
                ("APP__VALIDATION__TRUST_ANCHORS", ""),
                ("APP__log__level", "debug"),
                ("PATH", "/usr/bin"),
            ]),
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((cfg.websocket_port, cfg.grpc_port), (9000, 0));
        assert_eq!(cfg.trusted_apis, ["https://a.gob.pe", "https://b.gob.pe"]);
        assert!(!cfg.confirm_signing && !cfg.confirm_sites);
        assert_eq!(cfg.cleanup_time(), Some((3, 15)));
        assert!(cfg.trust_anchors.is_empty());
        assert_eq!(cfg.log_level, "debug");
    }

    #[test]
    fn invalid_values_keep_the_previous_one() {
        let mut cfg = AgentConfig::default();
        let warnings = apply(
            &mut cfg,
            vars(&[
                ("APP__SERVER__WS_PORT", "70000"),
                ("APP__SIGNING__LTV", "quizás"),
                ("APP__DOCUMENTS__TEMP_CLEANUP_HOUR", "25:00"),
                ("APP__DOCUMENTS__PATH", "  "),
                ("APP__NOPE", "x"),
            ]),
        );
        assert_eq!(warnings.len(), 5);
        assert_eq!(cfg, AgentConfig::default());
    }
}
