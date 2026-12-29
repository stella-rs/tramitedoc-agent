//! Stamp box (`stamper/injector.py`): computed in rotated display space, converted to page space for `/Rect`.

use td_pades::PdfDocument;

use crate::data::{RECIBIDO_TITLE, StampData, StampStyle};
use crate::{label, metrics};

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

// Logo-only stamp
pub const SOLO_LOGO_H_PT: f64 = 40.0;
const SOLO_LOGO_MAX_W_PT: f64 = 160.0;

// Reception stamp (`recibido`)
pub const RECIBIDO_FONT_PT: f64 = 5.0;
pub const RECIBIDO_TITLE_PT: f64 = 9.0;
pub const RECIBIDO_LEAD_PT: f64 = 6.0;
pub const RECIBIDO_TITLE_GAP_PT: f64 = 2.0;
const RECIBIDO_DESCENT_PT: f64 = 1.5;
const RECIBIDO_LOGO_MAX_W_PT: f64 = 120.0;
/// Bold glyphs are wider than the regular metrics we have.
const BOLD_WIDTH_FACTOR: f64 = 1.1;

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
    /// Page `/Rotate` (0, 90, 180, 270).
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

/// `upper_right_y` (display space) of the highest V°B° that overlaps the new stamp horizontally.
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

/// Logo of `px` pixels at `height` pt keeping its aspect ratio, shrunk to at most `max_w` pt wide.
pub(crate) fn fit_logo(px: (u32, u32), height: f64, max_w: f64) -> (f64, f64) {
    let (w, h) = (px.0.max(1) as f64, px.1.max(1) as f64);
    let lw = height * w / h;
    if lw > max_w {
        (max_w, max_w * h / w)
    } else {
        (lw, height)
    }
}

/// `solo_logo` size in pt: 40 pt high, width from the logo's aspect ratio.
pub fn solo_logo_size(px: (u32, u32)) -> (f64, f64) {
    fit_logo(px, SOLO_LOGO_H_PT, SOLO_LOGO_MAX_W_PT)
}

/// `recibido` logo size in pt: as tall as the V°B° logo.
pub fn recibido_logo_size(px: (u32, u32)) -> (f64, f64) {
    fit_logo(px, LOGO_H_PT, RECIBIDO_LOGO_MAX_W_PT)
}

/// Width in pt of the bold `RECIBIDO` title.
pub fn recibido_title_width() -> f64 {
    metrics::line_width_pt(RECIBIDO_TITLE, RECIBIDO_TITLE_PT) * BOLD_WIDTH_FACTOR
}

/// (width, height) in pt of the reception stamp: logo, title, then the text lines.
pub fn recibido_size(data: &StampData) -> (f64, f64) {
    let lines = data.text_lines_recibido();
    let text_w = lines
        .iter()
        .map(|l| metrics::line_width_pt(l, RECIBIDO_FONT_PT))
        .fold(recibido_title_width(), f64::max);
    let logo = data.logo_size.map(recibido_logo_size);
    let logo_w = logo.map_or(0.0, |l| l.0);
    let logo_h = logo.map_or(0.0, |l| l.1 + LOGO_GAP_VB);
    let text_h = RECIBIDO_TITLE_PT
        + RECIBIDO_TITLE_GAP_PT
        + lines.len().saturating_sub(1) as f64 * RECIBIDO_LEAD_PT
        + RECIBIDO_FONT_PT
        + RECIBIDO_DESCENT_PT;
    (text_w.max(logo_w), logo_h + text_h)
}

/// `calculate_bounds`: always uses page 1 size and rotation (like 1.x), even when signing another page.
pub fn calculate(doc: &PdfDocument, data: &StampData) -> StampBounds {
    let geo = doc.geometry(0);
    let (raw_w, raw_h, rotate) = (geo.width, geo.height, geo.rotate);
    let (disp_w, disp_h) = if rotate == 90 || rotate == 270 {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };

    let is_default = data.stamp_x == 0.0 && data.stamp_y == 0.0;
    let vb = data.effective_style() == StampStyle::VistoBueno;
    let (sx, sy) = match (is_default, vb) {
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

    if vb {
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

    let fixed = match data.effective_style() {
        StampStyle::SoloLogo => data.logo_size.map(solo_logo_size),
        StampStyle::Recibido => Some(recibido_size(data)),
        _ => None,
    };
    if let Some((w, h)) = fixed {
        let x = sx * disp_w;
        let y = disp_h - sy * disp_h - h;
        return bounds([x, y, x + w, y + h], raw_w, raw_h, rotate);
    }

    let lines = data.text_lines();
    let block_h = lines.len() as f64 * LINE_HEIGHT_PT;
    let x = sx * disp_w;
    let y = disp_h - sy * disp_h - block_h;
    let max_len = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let text_w = max_len as f64 * CHARS_PER_PT;
    let plain_w = LOGO_W_PT + LOGO_GAP + text_w;
    let (x, w) = match label::logo_label(data) {
        Some(l) => l.place(x, &lines, disp_w, is_default.then_some(plain_w)),
        None => (x, plain_w),
    };
    bounds([x, y, x + w, y + block_h], raw_w, raw_h, rotate)
}

/// `calculate_membrete_bounds`: top band of page 1.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::sample;

    /// Embedded at compile time: the core crates do no I/O, not even in tests (CI rule).
    fn a4() -> PdfDocument {
        PdfDocument::parse(include_bytes!("../../../test/pdf/a4-1p.pdf")).unwrap()
    }

    fn close(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn solo_logo_box_follows_logo_aspect() {
        let doc = a4();
        let geo = doc.geometry(0);
        let mut d = sample(StampStyle::SoloLogo);
        d.logo_size = Some((300, 150));
        let b = calculate(&doc, &d);
        assert!((b.height() - SOLO_LOGO_H_PT).abs() < 1e-9);
        assert!((b.width() - 80.0).abs() < 1e-9);
        assert!((b.llx - DEFAULT_STAMP_X * geo.width).abs() < 1e-9);
        assert!((b.ury - (geo.height - DEFAULT_STAMP_Y * geo.height)).abs() < 1e-9);
        d.logo_size = Some((2000, 100));
        assert_eq!(solo_logo_size((2000, 100)), (SOLO_LOGO_MAX_W_PT, 8.0));
        // Custom position works like firma.
        d.stamp_x = 0.1;
        d.stamp_y = 0.5;
        let b = calculate(&doc, &d);
        assert!((b.llx - 0.1 * geo.width).abs() < 1e-9);
        assert!((b.ury - 0.5 * geo.height).abs() < 1e-9);
    }

    #[test]
    fn solo_logo_without_logo_is_firma() {
        let doc = a4();
        let firma = calculate(&doc, &sample(StampStyle::Firma));
        let solo = calculate(&doc, &sample(StampStyle::SoloLogo));
        assert!(close(firma.rect(), solo.rect()));
    }

    #[test]
    fn recibido_box_fits_logo_and_text() {
        let doc = a4();
        let mut d = sample(StampStyle::Recibido);
        let (w0, h0) = recibido_size(&d);
        let b = calculate(&doc, &d);
        assert!((b.width() - w0).abs() < 1e-9 && (b.height() - h0).abs() < 1e-9);
        let lines = d.text_lines_recibido().len() as f64;
        assert!(h0 >= RECIBIDO_TITLE_PT + lines * RECIBIDO_FONT_PT);
        assert!(w0 >= recibido_title_width());
        d.logo_size = Some((300, 275));
        let (w1, h1) = recibido_size(&d);
        assert!((h1 - h0 - (LOGO_H_PT + LOGO_GAP_VB)).abs() < 1e-9);
        assert!(w1 >= w0);
        // Similar footprint to a V°B° stamp.
        let mut vb = sample(StampStyle::VistoBueno);
        vb.visto_bueno = true;
        let vb = calculate(&doc, &vb);
        assert!(h1 < vb.height() * 1.5 && w1 < vb.width() * 1.5, "{w1}x{h1}");
        d.cargo = "Jefe de Oficina".into();
        assert!(recibido_size(&d).1 > h1);
    }
}
