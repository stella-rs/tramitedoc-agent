//! Request field access with Python 1.x coercion semantics.

use serde_json::{Map, Value};
use td_application::Folder;

/// Access to the request's flat fields.
pub(super) struct Payload<'a>(pub(super) &'a Map<String, Value>);

impl Payload<'_> {
    /// Field as text; `""` when missing or `null`, numbers accepted as text (e.g. `"year": 2026`).
    pub(super) fn text(&self, key: &str) -> String {
        match self.0.get(key) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        }
    }

    /// `payload.get(key, default)`: the default applies only when the key is absent.
    pub(super) fn text_or(&self, key: &str, default: &str) -> String {
        self.0
            .get(key)
            .map(|_| self.text(key))
            .unwrap_or_else(|| default.into())
    }

    /// `float(payload.get(key, 0))`.
    pub(super) fn number(&self, key: &str) -> f64 {
        match self.0.get(key) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
            Some(Value::Bool(b)) => *b as u8 as f64,
            _ => 0.0,
        }
    }

    /// `bool(payload.get(key, False))` (Python truthiness).
    pub(super) fn truthy(&self, key: &str) -> bool {
        match self.0.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64() != Some(0.0),
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(o)) => !o.is_empty(),
        }
    }

    /// Non-empty field (equivalent to Python's `payload.get(key) or ...`).
    pub(super) fn opt(&self, key: &str) -> Option<String> {
        Some(self.text(key)).filter(|s| !s.is_empty())
    }

    /// `year or subfolder or <current year>`, with `TEMP` as the temporary folder.
    pub(super) fn legacy_folder(&self) -> Folder {
        Folder::from_legacy(
            self.opt("year")
                .or_else(|| self.opt("subfolder"))
                .as_deref(),
        )
    }
}
