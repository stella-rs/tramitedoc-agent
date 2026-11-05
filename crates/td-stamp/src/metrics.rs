//! Medición de texto del V°B° (`injector._get_text_bounds_vb`).
//!
//! Python mide con PIL + FreeType (métricas *hinted* a 20 px). Aquí se usan
//! las métricas del TTF: avances redondeados a 20 px y el *bearing* izquierdo
//! del primer glifo. Diferencia medida contra PIL en 3.000 cadenas: mediana
//! 0 pt, máximo 1,25 pt (ver `docs/plan-migracion-rust.md`).

use std::sync::OnceLock;

/// La misma fuente que usaba el agente Python, incrustada en el binario
/// (en Python, si faltaba el archivo, el V°B° se medía mal).
static FONT_DATA: &[u8] = include_bytes!("../../../configs/assets/LiberationSans-Regular.ttf");

const RENDER_SCALE: f64 = 4.0;
/// Debe coincidir con `vector_stamp._font_factory` (estimación de pyHanko).
const PYHANKO_AVG_WIDTH: f64 = 0.55;
const LINE_HEIGHT_FACTOR: f64 = 1.15;

struct Font {
    upem: f64,
    font: skrifa::FontRef<'static>,
}

fn font() -> &'static Font {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        let font = skrifa::FontRef::new(FONT_DATA).expect("LiberationSans incrustada");
        let upem = font
            .metrics(Size::unscaled(), LocationRef::default())
            .units_per_em as f64;
        Font { upem, font }
    })
}

/// Ancho en pt de `line` a `font_size_pt`, como lo calcula el agente Python.
pub fn line_width_pt(line: &str, font_size_pt: f64) -> f64 {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    let f = font();
    let charmap = f.font.charmap();
    let metrics = f
        .font
        .glyph_metrics(Size::unscaled(), LocationRef::default());
    let px = (font_size_pt * RENDER_SCALE).trunc();
    let scale = px / f.upem;
    let mut width_px = 0.0;
    for c in line.chars() {
        let adv = charmap
            .map(c)
            .and_then(|g| metrics.advance_width(g))
            .unwrap_or(0.0) as f64;
        width_px += (adv * scale).round();
    }
    if let Some(first) = line.chars().next().filter(|c| *c != ' ')
        && let Some(lsb) = charmap
            .map(first)
            .and_then(|g| metrics.left_side_bearing(g))
    {
        let x0 = (lsb as f64 * scale).floor();
        if x0 < 0.0 {
            width_px -= x0;
        }
    }
    let measured = width_px / RENDER_SCALE;
    measured.max(PYHANKO_AVG_WIDTH * font_size_pt * line.chars().count() as f64)
}

/// (ancho máximo, alto del bloque, alto de línea) en pt.
pub fn text_bounds_vb(lines: &[String], font_size_pt: f64) -> (f64, f64, f64) {
    let max_w = lines
        .iter()
        .map(|l| line_width_pt(l, font_size_pt))
        .fold(0.0, f64::max);
    let line_h = font_size_pt * LINE_HEIGHT_FACTOR;
    (max_w, lines.len() as f64 * line_h, line_h)
}
