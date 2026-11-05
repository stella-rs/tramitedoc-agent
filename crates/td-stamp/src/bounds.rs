//! Caja del sello en coordenadas de página (`stamper/injector.py`).
//!
//! Toda la aritmética de posición se hace en espacio de *visualización*
//! (la página como la muestra el visor, ya rotada) y luego se convierte a
//! espacio de página sin rotar, que es el que usa `/Rect`.

use td_pades::PdfDocument;

use crate::StampData;
use crate::metrics;

pub const LOGO_GAP: f64 = 2.0;
pub const LOGO_GAP_VB: f64 = 2.0;
pub const DEFAULT_STAMP_X: f64 = 0.75;
pub const DEFAULT_STAMP_Y: f64 = 0.02;
pub const DEFAULT_VB_STAMP_X: f64 = 0.01;
pub const DEFAULT_VB_STAMP_Y: f64 = 0.85;

const CHARS_PER_PT: f64 = 3.3;
const LINE_HEIGHT_PT: f64 = 8.0;
const MEMBRETE_LINE_H_PT: f64 = 18.0;
const MEMBRETE_CHARS_PER_PT: f64 = 12.0 * 0.6;
const FONT_SIZE_VB_PT: f64 = 5.0;
pub const LOGO_W_PT: f64 = 25.0;
pub const LOGO_H_PT: f64 = 30.0;
const VB_GAP_PT: f64 = 5.0;
const VB_SLOT_H_PT: f64 = 70.0;

// Membrete (`membrete_stamp.py`)
const STAMP_H: f64 = 140.0;
const APA_MARGIN: f64 = 85.0;
const TOP_MARGIN: f64 = 10.0;
const RIGHT_MARGIN: f64 = 28.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StampBounds {
    pub llx: f64,
    pub lly: f64,
    pub urx: f64,
    pub ury: f64,
    /// `/Rotate` de la página (0, 90, 180, 270).
    pub rotate: i32,
}

impl StampBounds {
    pub fn rect(&self) -> [f64; 4] {
        [self.llx, self.lly, self.urx, self.ury]
    }
    pub fn width(&self) -> f64 {
        self.urx - self.llx
    }
    pub fn height(&self) -> f64 {
        self.ury - self.lly
    }
}

fn forward(x: f64, y: f64, w: f64, h: f64, rotate: i32) -> (f64, f64) {
    match rotate {
        90 => (y, w - x),
        180 => (w - x, h - y),
        270 => (h - y, x),
        _ => (x, y),
    }
}

fn inverse(x: f64, y: f64, w: f64, h: f64, rotate: i32) -> (f64, f64) {
    match rotate {
        90 => (w - y, x),
        180 => (w - x, h - y),
        270 => (y, h - x),
        _ => (x, y),
    }
}

fn transform_box(
    b: [f64; 4],
    w: f64,
    h: f64,
    rotate: i32,
    f: fn(f64, f64, f64, f64, i32) -> (f64, f64),
) -> [f64; 4] {
    if rotate == 0 {
        return b;
    }
    let pts = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])]
        .map(|(x, y)| f(x, y, w, h, rotate));
    let xs = pts.map(|p| p.0);
    let ys = pts.map(|p| p.1);
    [
        xs.into_iter().fold(f64::MAX, f64::min),
        ys.into_iter().fold(f64::MAX, f64::min),
        xs.into_iter().fold(f64::MIN, f64::max),
        ys.into_iter().fold(f64::MIN, f64::max),
    ]
}

fn bounds(display: [f64; 4], w: f64, h: f64, rotate: i32) -> StampBounds {
    let [llx, lly, urx, ury] = transform_box(display, w, h, rotate, inverse);
    StampBounds {
        llx,
        lly,
        urx,
        ury,
        rotate,
    }
}

/// `upper_right_y` (en espacio de visualización) del V°B° más alto que se
/// superpone horizontalmente con el nuevo sello.
fn highest_vb_top(
    doc: &PdfDocument,
    disp_w: f64,
    x: f64,
    width: f64,
    raw_w: f64,
    raw_h: f64,
    rotate: i32,
) -> Option<f64> {
    let threshold = disp_w * 0.4;
    doc.signature_fields()
        .into_iter()
        .filter_map(|f| {
            let rect = f.rect?;
            let [llx, _, urx, ury] = transform_box(rect, raw_w, raw_h, rotate, forward);
            let is_vb = f.name.starts_with("VistoDigital")
                || f.name.starts_with("VistoBueno")
                || (!f.name.starts_with("FirmaDigital") && llx < threshold);
            (is_vb && llx < x + width && urx > x).then_some(ury)
        })
        .fold(None, |acc: Option<f64>, y| {
            Some(acc.map_or(y, |a| a.max(y)))
        })
}

/// `calculate_bounds`: siempre con las dimensiones y rotación de la página 1
/// (como el agente Python), aunque se firme otra página.
pub fn calculate(doc: &PdfDocument, data: &StampData) -> StampBounds {
    let geo = doc.geometry(0);
    let (raw_w, raw_h, rotate) = (geo.width, geo.height, geo.rotate);
    let (disp_w, disp_h) = if rotate == 90 || rotate == 270 {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };

    let is_default = data.stamp_x == 0.0 && data.stamp_y == 0.0;
    let (sx, sy) = match (is_default, data.visto_bueno) {
        (true, true) => (DEFAULT_VB_STAMP_X, DEFAULT_VB_STAMP_Y),
        (true, false) => (DEFAULT_STAMP_X, DEFAULT_STAMP_Y),
        _ => (data.stamp_x, data.stamp_y),
    };

    if data.membrete_solo {
        let lines = data.text_lines_membrete();
        let block_h = (lines.len() + 1) as f64 * MEMBRETE_LINE_H_PT;
        let x = sx * disp_w;
        let y = disp_h - sy * disp_h - block_h;
        let max_len = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let text_w = ((max_len + 1) as f64 * MEMBRETE_CHARS_PER_PT).max(160.0);
        return bounds([x, y, x + text_w, y + block_h], raw_w, raw_h, rotate);
    }

    if data.visto_bueno {
        let lines = data.text_lines_vb();
        let (text_w, block_h, _) = metrics::text_bounds_vb(&lines, FONT_SIZE_VB_PT);
        let stamp_h = block_h + LOGO_H_PT + LOGO_GAP_VB;
        let x = sx * disp_w;
        let total_w = LOGO_W_PT.max(text_w);
        let intended = disp_h - sy * disp_h - stamp_h;
        let y = if data.vb_orden > 0 && is_default {
            let slot_base = disp_h - sy * disp_h - VB_SLOT_H_PT;
            slot_base + (data.vb_orden - 1) as f64 * (VB_SLOT_H_PT + VB_GAP_PT)
        } else {
            match highest_vb_top(doc, disp_w, x, total_w, raw_w, raw_h, rotate) {
                Some(top) if intended < top => top + VB_GAP_PT,
                _ => intended,
            }
        };
        return bounds([x, y, x + total_w, y + stamp_h], raw_w, raw_h, rotate);
    }

    let lines = data.text_lines();
    let block_h = lines.len() as f64 * LINE_HEIGHT_PT;
    let x = sx * disp_w;
    let y = disp_h - sy * disp_h - block_h;
    let max_len = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let text_w = max_len as f64 * CHARS_PER_PT;
    bounds(
        [x, y, x + LOGO_W_PT + LOGO_GAP + text_w, y + block_h],
        raw_w,
        raw_h,
        rotate,
    )
}

/// `calculate_membrete_bounds`: banda superior de la página 1.
pub fn membrete(doc: &PdfDocument) -> StampBounds {
    let geo = doc.geometry(0);
    StampBounds {
        llx: APA_MARGIN,
        lly: geo.height - TOP_MARGIN - STAMP_H,
        urx: geo.width - RIGHT_MARGIN,
        ury: geo.height - TOP_MARGIN,
        rotate: 0,
    }
}
