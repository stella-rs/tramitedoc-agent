//! `logo_label`: the logo of a `firma` stamp followed by a bar and «Firma Digital», drawn as text.

use crate::bounds::fit_logo;
use crate::data::{StampData, StampStyle};
use crate::metrics::line_width_pt;

pub const LABEL_LINES: [&str; 2] = ["Firma", "Digital"];
pub const LABEL_FONT: &str = "Helvetica-Bold";
pub const LABEL_FONT_PT: f64 = 8.5;
pub const LABEL_LEAD_PT: f64 = 9.0;
pub const BAR_W_PT: f64 = 0.9;
pub const BAR_H_PT: f64 = 20.0;
/// Logo height: a wide logo is shrunk to [`LOGO_MAX_W_PT`].
pub const LABEL_LOGO_H_PT: f64 = 26.0;
const LOGO_MAX_W_PT: f64 = 40.0;
/// Size of the signer's text in the `firma` stamp.
pub const FIRMA_FONT_PT: f64 = 6.0;
const GAP_PT: f64 = 3.0;
/// Between the label and the signer's text.
const TEXT_GAP_PT: f64 = 4.0;
/// Width of «Digital» (the widest line) in ems, from the Helvetica-Bold AFM metrics.
const LABEL_W_EM: f64 = 3.056;

/// Horizontal layout (pt from the left edge of the stamp).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogoLabel {
    pub logo: (f64, f64),
    pub bar_x: f64,
    pub label_x: f64,
    /// Where the signer's text starts.
    pub text_x: f64,
}

impl LogoLabel {
    /// (x, width) of the stamp box, wide enough for the measured `lines` (the plain stamp estimates them and can
    /// clip the last letter). At the default position it keeps the right edge of the plain stamp (`plain_w`
    /// wide) and grows to the left; an explicit `x` only moves to stay on the page.
    pub fn place(&self, x: f64, lines: &[String], page_w: f64, plain_w: Option<f64>) -> (f64, f64) {
        let text_w = lines
            .iter()
            .map(|l| line_width_pt(l, FIRMA_FONT_PT))
            .fold(0.0, f64::max);
        let w = self.text_x + text_w;
        let x = match plain_w {
            Some(plain_w) => x + plain_w - w,
            None => x.min(page_w - w),
        };
        (x.max(0.0), w)
    }
}

/// The label of this stamp: only `firma` with a logo to draw.
pub fn logo_label(data: &StampData) -> Option<LogoLabel> {
    if !data.logo_label || data.membrete_solo || data.effective_style() != StampStyle::Firma {
        return None;
    }
    let logo = fit_logo(data.logo_size?, LABEL_LOGO_H_PT, LOGO_MAX_W_PT);
    let bar_x = logo.0 + GAP_PT;
    let label_x = bar_x + BAR_W_PT + GAP_PT;
    Some(LogoLabel {
        logo,
        bar_x,
        label_x,
        text_x: label_x + LABEL_W_EM * LABEL_FONT_PT + TEXT_GAP_PT,
    })
}

#[cfg(test)]
mod tests {
    use td_pades::PdfDocument;

    use super::*;
    use crate::calculate;
    use crate::data::tests::sample;

    fn a4() -> PdfDocument {
        PdfDocument::parse(include_bytes!("../../../test/pdf/a4-1p.pdf")).unwrap()
    }

    fn labelled(style: StampStyle) -> StampData {
        let mut d = sample(style);
        d.logo_label = true;
        d.logo_size = Some((353, 400));
        d
    }

    #[test]
    fn grows_to_the_left_at_the_default_position() {
        let doc = a4();
        let plain = calculate(&doc, &sample(StampStyle::Firma));
        let b = calculate(&doc, &labelled(StampStyle::Firma));
        assert!((b.urx - plain.urx).abs() < 1e-9 && (b.ury - plain.ury).abs() < 1e-9);
        assert!(b.width() > plain.width() + 25.0, "{}", b.width());
        assert!(b.height() >= LABEL_LOGO_H_PT);
    }

    #[test]
    fn box_fits_the_measured_text() {
        let doc = a4();
        let mut d = labelled(StampStyle::Firma);
        d.nombre_completo = "QUISPE HUAMANMARCA MWWM FIR 12345678 hard".into();
        let l = logo_label(&d).unwrap();
        let b = calculate(&doc, &d);
        for line in d.text_lines() {
            assert!(l.text_x + line_width_pt(&line, FIRMA_FONT_PT) <= b.width() + 1e-9);
        }
    }

    #[test]
    fn explicit_position_is_kept_inside_the_page() {
        let doc = a4();
        let page = doc.geometry(0).width;
        let mut d = labelled(StampStyle::Firma);
        (d.stamp_x, d.stamp_y) = (0.1, 0.5);
        assert!((calculate(&doc, &d).llx - 0.1 * page).abs() < 1e-9);
        d.stamp_x = 0.75;
        assert!(calculate(&doc, &d).urx <= page);
    }

    #[test]
    fn only_firma_with_a_logo_has_it() {
        assert!(logo_label(&labelled(StampStyle::Firma)).is_some());
        for style in [
            StampStyle::VistoBueno,
            StampStyle::SoloLogo,
            StampStyle::Recibido,
        ] {
            assert_eq!(logo_label(&labelled(style)), None);
        }
        let mut d = labelled(StampStyle::Firma);
        d.logo_size = None;
        assert_eq!(logo_label(&d), None);
        assert_eq!(logo_label(&sample(StampStyle::Firma)), None);
    }

    #[test]
    fn wide_logo_is_shrunk() {
        let mut d = labelled(StampStyle::Firma);
        d.logo_size = Some((1200, 400));
        let l = logo_label(&d).unwrap();
        assert!((l.logo.0 - LOGO_MAX_W_PT).abs() < 1e-9 && l.logo.1 < 14.0);
    }
}
