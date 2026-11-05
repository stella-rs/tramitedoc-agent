//! Layout comparison against the reference PDFs (testdata/test/out) and the validation summary for REPORT.md.

use std::path::Path;

use serde_json::Value;
use td_application::{SignatureListing, signatures};

pub fn listing(path: &Path) -> Vec<SignatureListing> {
    std::fs::read(path)
        .ok()
        .and_then(|b| signatures::list(&b).ok())
        .unwrap_or_default()
}

/// Stamp corners (x0,y0), (x0,y1), (x1,y0), (x1,y1) of a `/Rect`.
fn corners(r: &[f64]) -> Vec<(f64, f64)> {
    match r {
        [x0, y0, x1, y1] => vec![(*x0, *y0), (*x0, *y1), (*x1, *y0), (*x1, *y1)],
        _ => Vec::new(),
    }
}

fn size(r: &[f64]) -> String {
    match r {
        [x0, y0, x1, y1] => format!("{:.1}×{:.1}", x1 - x0, y1 - y0),
        _ => "-".into(),
    }
}

/// Compares the layout with the reference PDF: errors (count, fields, V°B°, anchor corner) and notes (size follows the text).
pub fn compare(
    expected: &[SignatureListing],
    got: &[SignatureListing],
) -> (Vec<String>, Vec<String>) {
    let (mut errors, mut notes) = (Vec::new(), Vec::new());
    if expected.len() != got.len() {
        errors.push(format!(
            "firmas: esperado {}, obtenido {}",
            expected.len(),
            got.len()
        ));
    }
    for (e, g) in expected.iter().zip(got) {
        let field = &e.field_name;
        if *field != g.field_name {
            errors.push(format!(
                "campo: esperado {field}, obtenido {}",
                g.field_name
            ));
        }
        if e.is_visto_bueno != g.is_visto_bueno {
            errors.push(format!(
                "{field}: V°B° esperado {}, obtenido {}",
                e.is_visto_bueno, g.is_visto_bueno
            ));
        }
        let close =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() <= 0.5 && (a.1 - b.1).abs() <= 0.5;
        let (ce, cg) = (corners(&e.rect), corners(&g.rect));
        if ce.len() == cg.len() && ce.iter().zip(&cg).all(|(a, b)| close(*a, *b)) {
            continue;
        }
        if ce.iter().zip(&cg).any(|(a, b)| close(*a, *b)) {
            notes.push(format!("{field}: {} → {}", size(&e.rect), size(&g.rect)));
        } else {
            errors.push(format!(
                "{field}: posición esperada {:?}, obtenida {:?}",
                e.rect, g.rect
            ));
        }
    }
    (errors, notes)
}

pub fn validation_cell(v: &Value) -> String {
    let sigs = v["signatures"].as_array().cloned().unwrap_or_default();
    let trusted = sigs.iter().all(|s| s["trust_chain_verified"] == true);
    let errors: Vec<String> = sigs
        .iter()
        .filter_map(|s| {
            s["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .map(String::from)
        })
        .collect();
    let verdict = if v["valid"] == true {
        "✅ válido"
    } else {
        "❌ no válido"
    };
    let chain = if trusted {
        "cadena de confianza ✅"
    } else {
        "cadena de confianza ❌"
    };
    if errors.is_empty() {
        format!("{verdict}, {chain}")
    } else {
        format!("{verdict}, {chain}: {}", errors.join("; "))
    }
}
