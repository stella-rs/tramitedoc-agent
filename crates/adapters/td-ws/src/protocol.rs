//! Formato de mensajes del protocolo WebSocket.

use serde::Serialize;
use serde_json::{Map, Value};

/// `{"status": "success", "action": ..., ...campos}`. Igual que `_ok()` en
/// Python, omite los campos de primer nivel vacíos (`null`, `""`, `[]`, `{}`)
/// pero conserva `false` y `0`.
pub fn ok(action: &str, fields: Map<String, Value>) -> String {
    let mut resp = Map::new();
    resp.insert("status".into(), "success".into());
    resp.insert("action".into(), action.into());
    for (k, v) in fields {
        if !is_empty(&v) {
            resp.insert(k, v);
        }
    }
    to_python_json(&Value::Object(resp))
}

/// `{"status": "error", "error": <tipo>, "message": <texto>}` (sin `action`).
pub fn error(kind: &str, message: &str) -> String {
    let mut resp = Map::new();
    resp.insert("status".into(), "error".into());
    resp.insert("error".into(), kind.into());
    resp.insert("message".into(), message.into());
    to_python_json(&Value::Object(resp))
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Serializa como `json.dumps(obj, ensure_ascii=False)` de Python: separadores
/// `", "` y `": "`, sin escapar caracteres no ASCII.
pub fn to_python_json<T: Serialize>(value: &T) -> String {
    let mut out = Vec::with_capacity(256);
    let mut ser = serde_json::Serializer::with_formatter(&mut out, PythonFormatter);
    value
        .serialize(&mut ser)
        .expect("serializar a memoria no falla");
    String::from_utf8(out).expect("serde_json produce UTF-8")
}

/// Como `json.dumps(obj)` de Python con `ensure_ascii=True` (el valor por
/// defecto): además escapa todo lo no ASCII como `\uXXXX`.
pub fn to_python_json_ascii<T: Serialize>(value: &T) -> String {
    let mut out = String::new();
    for c in to_python_json(value).chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// `str(datetime)` de Python para una fecha UTC: `2026-01-01 00:00:00+00:00`.
pub fn py_datetime_str(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S+00:00").to_string())
        .unwrap_or_default()
}

/// `datetime.isoformat()` de Python para una fecha UTC: `2026-01-01T00:00:00+00:00`.
pub fn py_isoformat(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|d| d.format("%Y-%m-%dT%H:%M:%S+00:00").to_string())
        .unwrap_or_default()
}

struct PythonFormatter;

impl serde_json::ser::Formatter for PythonFormatter {
    fn begin_array_value<W: ?Sized + std::io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_key<W: ?Sized + std::io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b": ")
    }
}

/// Valor de `action` como lo formatea Python en `f"... {action}"`.
pub fn action_text(v: Option<&Value>) -> String {
    match v {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "None".into(),
        Some(Value::Bool(true)) => "True".into(),
        Some(Value::Bool(false)) => "False".into(),
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn python_separators_and_unicode() {
        let s = to_python_json(&json!({"a": [1, 2], "b": {"c": "ñ"}, "d": 1.5}));
        assert_eq!(s, r#"{"a": [1, 2], "b": {"c": "ñ"}, "d": 1.5}"#);
    }

    #[test]
    fn ok_drops_empty_keeps_false_and_zero() {
        let s = ok(
            "x",
            fields(json!({"e": "", "l": [], "o": {}, "n": null, "f": false, "z": 0, "k": "v"})),
        );
        assert_eq!(
            s,
            r#"{"status": "success", "action": "x", "f": false, "z": 0, "k": "v"}"#
        );
    }

    #[test]
    fn error_shape() {
        assert_eq!(
            error("invalid_json", "Failed to parse command"),
            r#"{"status": "error", "error": "invalid_json", "message": "Failed to parse command"}"#
        );
    }

    #[test]
    fn ascii_json_like_python() {
        // json.dumps({"a": "ñ😀"}) == '{"a": "\\u00f1\\ud83d\\ude00"}'
        assert_eq!(
            to_python_json_ascii(&json!({"a": "ñ😀"})),
            r#"{"a": "\u00f1\ud83d\ude00"}"#
        );
        assert_eq!(py_datetime_str(1767225600), "2026-01-01 00:00:00+00:00");
        assert_eq!(py_isoformat(1767225600), "2026-01-01T00:00:00+00:00");
    }

    #[test]
    fn action_text_like_python() {
        assert_eq!(action_text(None), "");
        assert_eq!(action_text(Some(&json!(null))), "None");
        assert_eq!(action_text(Some(&json!(5))), "5");
        assert_eq!(action_text(Some(&json!(true))), "True");
    }
}
