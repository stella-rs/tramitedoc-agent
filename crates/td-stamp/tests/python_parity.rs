//! td-stamp against 1.x values (frozen in `test/stamp/expected.json`).

use std::path::PathBuf;

use serde_json::Value;
use td_pades::{PdfDocument, SigningTime};
use td_stamp::{StampData, calculate, membrete, textwrap};

/// V°B° width tolerance: 1.x measures with hinted FreeType (PIL), here with TTF metrics (see `metrics.rs`).
const VB_WIDTH_TOLERANCE_PT: f64 = 1.25;

fn test_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test")
}

fn expected() -> Value {
    serde_json::from_str(&std::fs::read_to_string(test_dir().join("stamp/expected.json")).unwrap())
        .unwrap()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

#[test]
fn textwrap_like_python() {
    let exp = expected();
    for case in exp["wrap"].as_array().unwrap() {
        let want: Vec<String> = case["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            textwrap::wrap(
                case["text"].as_str().unwrap(),
                case["width"].as_u64().unwrap() as usize
            ),
            want,
            "{case}"
        );
    }
}

#[test]
fn bounds_and_lines_like_python() {
    let exp = expected();
    let fecha = SigningTime {
        unix: exp["fecha_unix"].as_i64().unwrap(),
        utc_offset_minutes: -300,
    };
    let mut docs = std::collections::HashMap::new();
    let mut failures = Vec::new();
    let mut worst_vb: f64 = 0.0;
    for case in exp["cases"].as_array().unwrap() {
        let pdf = case["pdf"].as_str().unwrap();
        let doc = docs.entry(pdf.to_string()).or_insert_with(|| {
            PdfDocument::parse(&std::fs::read(test_dir().join(pdf)).unwrap()).unwrap()
        });
        let v = &case["variant"];
        let data = StampData {
            nombre_completo: s(case, "name"),
            cargo: s(v, "cargo"),
            motivo: v
                .get("motivo")
                .and_then(Value::as_str)
                .unwrap_or("Soy el autor del documento")
                .into(),
            fecha,
            visto_bueno: v
                .get("visto_bueno")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            stamp_x: f(v, "stamp_x"),
            stamp_y: f(v, "stamp_y"),
            vb_orden: v.get("vb_orden").and_then(Value::as_u64).unwrap_or(0) as u32,
            lugar_y_fecha: s(v, "lugar_y_fecha"),
            nombre_doc: s(v, "nombre_doc"),
            membrete_solo: v
                .get("membrete_solo")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            style: Default::default(),
            logo_size: None,
            logo_label: false,
        };
        let lines = if data.membrete_solo {
            data.text_lines_membrete()
        } else if data.visto_bueno {
            data.text_lines_vb()
        } else {
            data.text_lines()
        };
        let want_lines: Vec<String> = case["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().into())
            .collect();
        if lines != want_lines {
            failures.push(format!(
                "{pdf} {v} líneas\n  python: {want_lines:?}\n  rust:   {lines:?}"
            ));
            continue;
        }
        let b = calculate(doc, &data);
        let want: Vec<f64> = case["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let got = b.rect();
        let tol = |i: usize| {
            if data.visto_bueno && (i == 0 || i == 2) {
                VB_WIDTH_TOLERANCE_PT
            } else {
                1e-6
            }
        };
        let diff = (0..4).map(|i| (got[i] - want[i]).abs()).collect::<Vec<_>>();
        if data.visto_bueno {
            worst_vb = worst_vb.max(diff.iter().cloned().fold(0.0, f64::max));
        }
        // A V°B° on a rotated page swaps axes: the tolerance applies to the width axis.
        let ok = if data.visto_bueno && b.rotate != 0 {
            diff.iter().all(|d| *d <= VB_WIDTH_TOLERANCE_PT)
        } else {
            (0..4).all(|i| diff[i] <= tol(i))
        };
        if !ok || b.rotate as i64 != case["rotate"].as_i64().unwrap() {
            failures.push(format!(
                "{pdf} {} {v}\n  python: {want:?}\n  rust:   {got:?}",
                s(case, "name")
            ));
        }
    }
    eprintln!("mayor diferencia en cajas V°B°: {worst_vb:.2} pt");
    assert!(
        failures.is_empty(),
        "{} diferencias:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn membrete_bounds_like_python() {
    let exp = expected();
    for (pdf, want) in exp["membrete"].as_object().unwrap() {
        let doc = PdfDocument::parse(&std::fs::read(test_dir().join(pdf)).unwrap()).unwrap();
        let got = membrete(&doc).rect();
        let want: Vec<f64> = want
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        assert!(
            (0..4).all(|i| (got[i] - want[i]).abs() < 1e-6),
            "{pdf}: {want:?} vs {got:?}"
        );
    }
}
