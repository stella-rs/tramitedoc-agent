//! Inline logo (`logo_base64`) for `sign_document` and `sign_membrete_document`.

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde_json::Value;

use super::Failure;
use super::params::Payload;

/// Maximum decoded logo size (512 KB).
pub(super) const MAX_LOGO_BYTES: usize = 512 * 1024;

/// Strict alphabet; padding optional.
const STRICT: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// `logo_base64` decoded: `None` when absent, `null` or `""`; error when not valid base64 or over 512 KB.
pub(super) fn inline_logo(p: &Payload<'_>) -> Result<Option<Vec<u8>>, Failure> {
    let raw = match p.0.get("logo_base64") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => return Ok(None),
        Some(Value::String(s)) => s.trim(),
        Some(_) => return Err(invalid("logo_base64 debe ser un texto en base64")),
    };
    // Optional data URL prefix (`data:image/png;base64,`).
    let payload = match raw.strip_prefix("data:") {
        Some(rest) => match rest.split_once(";base64,") {
            Some((_, b64)) => b64,
            None => return Err(not_base64()),
        },
        None => raw,
    };
    let clean: String = payload
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    // Reject before decoding: the encoded form of MAX_LOGO_BYTES is 4 * ceil(MAX / 3) chars.
    if clean.len() > MAX_LOGO_BYTES.div_ceil(3) * 4 {
        return Err(too_large());
    }
    let bytes = STRICT.decode(clean.as_bytes()).map_err(|_| not_base64())?;
    if bytes.is_empty() {
        return Err(not_base64());
    }
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(too_large());
    }
    Ok(Some(bytes))
}

fn invalid(message: &str) -> Failure {
    Failure {
        kind: "invalid_params",
        message: message.into(),
    }
}

fn not_base64() -> Failure {
    invalid("logo_base64 no es un base64 válido")
}

fn too_large() -> Failure {
    invalid("logo_base64 supera el tamaño máximo de 512 KB")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    fn decode(v: Value) -> Result<Option<Vec<u8>>, Failure> {
        let mut m = Map::new();
        m.insert("logo_base64".into(), v);
        inline_logo(&Payload(&m))
    }

    fn message(r: Result<Option<Vec<u8>>, Failure>) -> String {
        let f = r.expect_err("se esperaba error");
        assert_eq!(f.kind, "invalid_params");
        f.message
    }

    #[test]
    fn absent_or_empty_is_none() {
        assert!(inline_logo(&Payload(&Map::new())).unwrap().is_none());
        assert!(decode(Value::Null).unwrap().is_none());
        assert!(decode(json!("  ")).unwrap().is_none());
    }

    #[test]
    fn decodes_plain_and_data_url() {
        let png = b"\x89PNG\r\n\x1a\n".to_vec();
        assert_eq!(decode(json!("iVBORw0KGgo=")).unwrap(), Some(png.clone()));
        assert_eq!(decode(json!("iVBORw0KGgo")).unwrap(), Some(png.clone()));
        let url = "data:image/png;base64,iVBO\nRw0KGgo=";
        assert_eq!(decode(json!(url)).unwrap(), Some(png));
    }

    #[test]
    fn invalid_base64_is_rejected() {
        for bad in [
            json!("no es base64!"),
            json!("data:image/png,abc"),
            json!(42),
        ] {
            assert!(message(decode(bad)).contains("logo_base64"));
        }
        assert!(message(decode(json!("data:image/png;base64,"))).contains("válido"));
    }

    #[test]
    fn size_limit() {
        let max = base64::engine::general_purpose::STANDARD.encode(vec![0u8; MAX_LOGO_BYTES]);
        assert_eq!(decode(json!(max)).unwrap().unwrap().len(), MAX_LOGO_BYTES);
        let over = base64::engine::general_purpose::STANDARD.encode(vec![0u8; MAX_LOGO_BYTES + 1]);
        assert!(message(decode(json!(over))).contains("512 KB"));
    }
}
