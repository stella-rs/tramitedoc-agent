//! Base64 encoding and Python-compatible lenient decoding.

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use td_domain::{DomainError, Result};

pub fn encode_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Like Python's non-strict `base64.b64decode`: accepts a data-URI prefix, skips non-alphabet chars, tolerates missing padding.
pub fn decode_base64_lenient(data: &str) -> Result<Vec<u8>> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let payload = data.split_once(";base64,").map_or(data, |(_, rest)| rest);
    let clean: String = payload
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/')
        .collect();
    LENIENT
        .decode(clean.as_bytes())
        .map_err(|e| DomainError::invalid(format!("Invalid base64-encoded string: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_like_python() {
        assert_eq!(decode_base64_lenient("aG9sYQ==").unwrap(), b"hola");
        assert_eq!(decode_base64_lenient("aG9sYQ").unwrap(), b"hola");
        assert_eq!(
            decode_base64_lenient("data:application/pdf;base64,aG9s\nYQ==").unwrap(),
            b"hola"
        );
    }
}
