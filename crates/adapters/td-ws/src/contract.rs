//! Loads the contract fixtures (`contracts/ws/cases/*.json`).

use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A case captured from 1.x.
#[derive(Debug, Deserialize)]
pub struct Case {
    pub name: String,
    pub description: String,
    /// JSON object sent, or raw text for the invalid-JSON cases.
    pub request: Value,
    /// Normalized response (see markers `<DOCS>`, `<base64:N>`, ...).
    pub response: Value,
    #[serde(default)]
    pub side_effects: Option<Value>,
}

/// Fixture directory inside the repository.
pub fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../contracts/ws/cases")
}

/// Loads every case, sorted by name.
pub fn load_cases(dir: &Path) -> std::io::Result<Vec<Case>> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p)?;
            serde_json::from_str(&text).map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{}: {e}", p.display()),
                )
            })
        })
        .collect()
}
