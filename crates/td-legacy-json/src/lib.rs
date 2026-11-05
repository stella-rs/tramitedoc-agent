//! Formato JSON de la versión 1.x para firmas y validación.
//!
//! Presentación compartida por los adaptadores de entrada: el WebSocket
//! (`list_document_signatures`, `validate_document`) y la API REST del
//! servidor (`/api/signatures`, `/api/validate`) devolvían en la 1.x el
//! mismo diccionario. Vive aparte para que ningún adaptador dependa de otro.

use serde_json::{Map, Value, json};
use td_application::{SignatureListing, ValidatedSignature};
use td_pades::validate::{Coverage, Revocation};

/// `round(x, 1)` de Python (redondeo correcto del valor binario).
fn round1(x: f64) -> f64 {
    format!("{x:.1}").parse().unwrap_or(x)
}

/// Ancho o alto del `/Rect` redondeado a 0.1 (0 si no hay rectángulo).
fn size(r: &[f64], a: usize, b: usize) -> Value {
    if r.len() == 4 {
        json!(round1(r[a] - r[b]))
    } else {
        json!(0)
    }
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// `{"signatures": [...], "count": N}`.
pub fn signatures(list: &[SignatureListing]) -> Map<String, Value> {
    let items: Vec<Value> = list
        .iter()
        .map(|s| {
            json!({
                "field_name": s.field_name, "name": s.name, "dni": s.dni, "subject": s.subject,
                "issuer": s.issuer, "serial": s.serial, "location": s.location, "reason": s.reason,
                "date": s.date, "rect": s.rect, "is_visto_bueno": s.is_visto_bueno, "valid": s.valid,
                "width_pt": size(&s.rect, 2, 0), "height_pt": size(&s.rect, 3, 1),
            })
        })
        .collect();
    obj(json!({"signatures": items, "count": list.len()}))
}

/// Mismo formato que la versión 1.x, pero `crypto_valid` exige que el
/// documento no haya sido alterado y `trust_chain_verified` es real.
pub fn validation(results: &[ValidatedSignature]) -> Map<String, Value> {
    let mut overall = true;
    let mut message = "Documento válido".to_string();
    let items: Vec<Value> = results
        .iter()
        .map(|r| {
            let (l, c) = (&r.listing, &r.check);
            let crypto_valid = c.intact
                && c.signature_valid
                && c.coverage != Coverage::Partial
                && c.revocation != Revocation::Revoked;
            let valid = c.structural_valid && crypto_valid;
            let error = if valid {
                String::new()
            } else if !c.structural_valid {
                "Firma estructuralmente inválida".into()
            } else {
                c.problems.join("; ")
            };
            if !valid {
                overall = false;
                message = if c.structural_valid {
                    format!("Signature {} crypto invalid: {error}", l.field_name)
                } else {
                    format!("Signature {} tampered", l.field_name)
                };
            }
            json!({
                "field_name": l.field_name, "name": l.name, "dni": l.dni, "location": l.location,
                "reason": l.reason, "date": l.date, "is_visto_bueno": l.is_visto_bueno, "valid": valid,
                "structural_valid": c.structural_valid, "crypto_valid": crypto_valid,
                "trust_chain_verified": c.trusted, "error": error,
                "width_pt": size(&l.rect, 2, 0), "height_pt": size(&l.rect, 3, 1),
            })
        })
        .collect();
    obj(json!({"valid": overall, "signatures": items, "count": results.len(), "message": message}))
}
