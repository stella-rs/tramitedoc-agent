//! Stamp Form XObjects (`vector_stamp.py`, `membrete_stamp.py`): unembedded Helvetica like 1.x, pyHanko `TextStamp` layout.

mod content;
mod logo;

use td_pades::Appearance;

use crate::bounds::{LOGO_GAP, LOGO_H_PT, LOGO_W_PT, StampBounds};
use crate::data::StampData;
use content::Builder;
pub use logo::Logo;

/// "Logical" (unrotated) box size.
fn logical(bounds: &StampBounds) -> (f64, f64) {
    if bounds.rotate == 90 || bounds.rotate == 270 {
        (bounds.height(), bounds.width())
    } else {
        (bounds.width(), bounds.height())
    }
}

/// Line height like pyHanko: `max(size + 1, round(size * 1.15))`.
fn leading(size: f64) -> f64 {
    (size + 1.0).max((size * 1.15).round())
}

/// Standard stamp (logo left, text right), V°B° (logo above, text below) or counter (`membrete_solo`).
pub fn render(data: &StampData, bounds: &StampBounds, logo: Option<&Logo>) -> Appearance {
    let mut b = Builder::new();
    if data.membrete_solo {
        // As in 1.x, the counter stamp is not counter-rotated.
        let (w, h) = (bounds.width(), bounds.height());
        let (size, lead) = (11.0, 14.0);
        let lines = data.text_lines_membrete();
        let top = (h + lines.len() as f64 * lead) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            b.text(
                "Helvetica-Bold",
                size,
                0.0,
                top - (i + 1) as f64 * lead + 0.25 * size,
                line,
            );
        }
        let _ = w;
        return b.finish(bounds, None);
    }

    let (w, h) = logical(bounds);
    if data.visto_bueno {
        let size = 5.0;
        let lead = leading(size);
        if let Some(logo) = logo {
            let lw = logo.width as f64 * LOGO_H_PT / logo.height as f64;
            b.image(logo, (w - lw) / 2.0, h - LOGO_H_PT, lw, LOGO_H_PT);
        }
        let lines = data.text_lines_vb();
        for (i, line) in lines.iter().enumerate() {
            let baseline = (lines.len() - 1 - i) as f64 * lead + 0.25 * size;
            b.text("Helvetica", size, 0.0, baseline, line);
        }
    } else {
        let size = 6.0;
        let lead = leading(size);
        let mut text_left = LOGO_GAP.trunc();
        if let Some(logo) = logo {
            let lh = logo.height as f64 * LOGO_W_PT / logo.width as f64;
            b.image(logo, 0.0, (h - lh) / 2.0, LOGO_W_PT, lh);
            text_left = (LOGO_W_PT + LOGO_GAP).trunc();
        }
        let lines = data.text_lines();
        let top = (h + lines.len() as f64 * lead) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            b.text(
                "Helvetica",
                size,
                text_left,
                top - (i + 1) as f64 * lead + 0.25 * size,
                line,
            );
        }
    }
    b.finish(bounds, Some((w, h)))
}

// Membrete (sign_membrete_document): top band with fixed coordinates

const SIG_FONT: f64 = 5.0;
const SIG_LEAD: f64 = 6.0;
const FECHA_FONT: f64 = 10.0;
const NOMBRE_FONT: f64 = 12.0;
const SIG_TOP_OFFSET: f64 = 3.0;
const FECHA_Y: f64 = 30.0;
const NOMBRE_Y: f64 = 13.0;
const NOMBRE_LEAD: f64 = 14.0;

/// `_wrap_nombre`: at most 2 lines that fit in `box_width`.
pub fn wrap_nombre(text: &str, box_width: f64) -> Vec<String> {
    let max_chars = ((box_width / (0.6 * NOMBRE_FONT)) as usize).max(1);
    let take = |s: &str| s.chars().take(max_chars).collect::<String>();
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word = take(word);
        let candidate = if current.is_empty() {
            word.clone()
        } else {
            format!("{current} {word}")
        };
        if candidate.chars().count() <= max_chars {
            current = candidate;
        } else {
            if !current.is_empty() {
                lines.push(current);
            }
            if lines.len() >= 2 {
                current = String::new();
                break;
            }
            current = word;
        }
    }
    if !current.is_empty() && lines.len() < 2 {
        lines.push(current);
    }
    if lines.is_empty() {
        vec![take(text)]
    } else {
        lines.into_iter().map(|l| take(&l)).collect()
    }
}

/// Membrete stamp (`MembreteStamp`): signature block top right, place/date + document name on the left.
pub fn render_membrete(data: &StampData, bounds: &StampBounds, logo: Option<&Logo>) -> Appearance {
    let (w, h) = (bounds.width(), bounds.height());
    let mut b = Builder::new();
    let sig_lines = data.text_lines();
    let max_chars = sig_lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(35);
    let sig_text_w = max_chars as f64 * 0.55 * SIG_FONT;
    let txt_x = match logo {
        Some(logo) => {
            let disp_h = logo.height as f64 * LOGO_W_PT / logo.width as f64;
            let sig_block_w = LOGO_W_PT + LOGO_GAP + sig_text_w;
            let sig_x = (w - sig_block_w - 4.0).max(w * 0.45);
            b.image(logo, sig_x, h - disp_h - SIG_TOP_OFFSET, LOGO_W_PT, disp_h);
            sig_x + LOGO_W_PT + LOGO_GAP
        }
        None => w * 0.55,
    };
    for (i, line) in sig_lines.iter().enumerate() {
        let y = h - SIG_FONT - SIG_TOP_OFFSET - i as f64 * SIG_LEAD;
        if y < 0.0 {
            break;
        }
        b.text("Helvetica", SIG_FONT, txt_x, y, line);
    }
    let nombre_lines = if data.nombre_doc.is_empty() {
        Vec::new()
    } else {
        wrap_nombre(&data.nombre_doc, w)
    };
    let nombre_top = NOMBRE_Y + nombre_lines.len().saturating_sub(1) as f64 * NOMBRE_LEAD;
    if !data.lugar_y_fecha.is_empty() {
        b.text(
            "Helvetica",
            FECHA_FONT,
            2.0,
            nombre_top + (FECHA_Y - NOMBRE_Y),
            &data.lugar_y_fecha,
        );
    }
    for (i, line) in nombre_lines.iter().enumerate() {
        b.text(
            "Helvetica-Bold",
            NOMBRE_FONT,
            2.0,
            nombre_top - i as f64 * NOMBRE_LEAD,
            line,
        );
    }
    b.finish(bounds, None)
}

#[cfg(test)]
mod tests {
    use super::content::pdf_text;
    use super::*;

    #[test]
    fn encodes_winansi() {
        assert_eq!(
            pdf_text("Señal (V° B°) — €"),
            "(Se\\361al \\(V\\260 B\\260\\) \\227 \\200)"
        );
        assert_eq!(pdf_text("Ω"), "(?)");
    }

    #[test]
    fn wrap_nombre_like_python() {
        assert_eq!(
            wrap_nombre("CARTA N° 000078-2025-GRA/GG-ORADM", 482.0),
            ["CARTA N° 000078-2025-GRA/GG-ORADM"]
        );
        assert_eq!(wrap_nombre("A B C D E F", 15.0), ["A", "B"]);
        assert_eq!(wrap_nombre("A B C D E F", 22.0), ["A B", "C D"]);
        assert_eq!(
            wrap_nombre("SUPERCALIFRAGILISTICO EXTRA", 40.0),
            ["SUPER", "EXTRA"]
        );
    }

    #[test]
    fn logo_resizes_and_keeps_alpha() {
        let logo = Logo::from_png(include_bytes!("../../../../configs/assets/logo.png")).unwrap();
        assert_eq!((logo.width, logo.height), (300, 275));
        let img = logo.to_image(25.0, 22.9);
        assert_eq!((img.width, img.height), (150, 137));
        assert!(img.alpha.is_some());
    }
}
