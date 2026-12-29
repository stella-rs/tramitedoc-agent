//! Stamp data and its text lines (`stamper/models.py`).

use td_domain::{DomainError, Result};
use td_pades::SigningTime;

use crate::textwrap::wrap;

const MAX_CHARS: usize = 35;
const MAX_CHARS_VB: usize = 26;
const MAX_CHARS_RECIBIDO: usize = 32;

/// Title line of the reception stamp.
pub const RECIBIDO_TITLE: &str = "RECIBIDO";

/// Look of a document stamp (the counter `membrete_solo` and the letterhead are separate).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StampStyle {
    /// Logo left, text right.
    #[default]
    Firma,
    /// Logo above, text below; stackable on the left.
    VistoBueno,
    /// Only the logo image.
    SoloLogo,
    /// Reception stamp: logo, `RECIBIDO`, date, receiver and title.
    Recibido,
}

impl StampStyle {
    /// `stamp_style` value; empty keeps the legacy `visto_bueno` switch.
    pub fn parse(value: &str, visto_bueno: bool) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" if visto_bueno => Ok(Self::VistoBueno),
            "" | "firma" => Ok(Self::Firma),
            "visto_bueno" => Ok(Self::VistoBueno),
            "solo_logo" => Ok(Self::SoloLogo),
            "recibido" => Ok(Self::Recibido),
            _ => Err(DomainError::invalid(format!(
                "stamp_style inválido: \"{value}\" (valores: firma, visto_bueno, solo_logo, recibido)"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Firma => "firma",
            Self::VistoBueno => "visto_bueno",
            Self::SoloLogo => "solo_logo",
            Self::Recibido => "recibido",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StampData {
    /// Signer's full CN (e.g. "PEREZ JUAN FIR 12345678 hard").
    pub nombre_completo: String,
    pub cargo: String,
    pub motivo: String,
    pub fecha: SigningTime,
    pub visto_bueno: bool,
    /// Fraction of page width/height (0 = default position).
    pub stamp_x: f64,
    pub stamp_y: f64,
    /// Fixed V°B° slot (1 = bottom); 0 = stack above the highest V°B°.
    pub vb_orden: u32,
    pub lugar_y_fecha: String,
    pub nombre_doc: String,
    /// Counter stamp: only `nombre_doc` and `lugar_y_fecha`.
    pub membrete_solo: bool,
    /// Stamp look; `visto_bueno = true` also means V°B°.
    pub style: StampStyle,
    /// Pixel size of the logo that will be drawn (sizes `solo_logo` and `recibido`).
    pub logo_size: Option<(u32, u32)>,
    /// `firma`: «| Firma Digital» after the logo (see `label`).
    pub logo_label: bool,
}

impl StampData {
    /// `strftime('%d.%m.%Y %H:%M:%S %z')`.
    pub fn fecha_texto(&self) -> String {
        let t = self.fecha;
        let (y, mo, d, h, mi, s) = td_pades::der::civil(t.unix + t.utc_offset_minutes as i64 * 60);
        let off = t.utc_offset_minutes.abs();
        let sign = if t.utc_offset_minutes < 0 { '-' } else { '+' };
        format!(
            "{d:02}.{mo:02}.{y:04} {h:02}:{mi:02}:{s:02} {sign}{:02}{:02}",
            off / 60,
            off % 60
        )
    }

    /// Style actually drawn: V°B° when `visto_bueno`, and `solo_logo` without a logo falls back to firma.
    pub fn effective_style(&self) -> StampStyle {
        match self.style {
            _ if self.visto_bueno => StampStyle::VistoBueno,
            StampStyle::SoloLogo if self.logo_size.is_none() => StampStyle::Firma,
            s => s,
        }
    }

    pub fn text_lines(&self) -> Vec<String> {
        let mut raw = vec![format!("Firmado digitalmente por {}", self.nombre_completo)];
        if !self.cargo.is_empty() {
            raw.push(format!("Cargo: {}", self.cargo));
        }
        raw.push(format!("Motivo: {}", self.motivo));
        raw.push(format!("Fecha: {}", self.fecha_texto()));
        raw.into_iter()
            .flat_map(|l| non_empty(wrap(&l, MAX_CHARS), l))
            .collect()
    }

    pub fn text_lines_vb(&self) -> Vec<String> {
        let words: Vec<&str> = self.nombre_completo.split_whitespace().collect();
        let first = words.first().copied().unwrap_or(&self.nombre_completo);
        let rest = if words.len() > 1 {
            words[1..].join(" ")
        } else {
            String::new()
        };
        let first_line = format!("Firmado digitalmente por {first}");
        let wrap_w = first_line.chars().count().max(MAX_CHARS_VB);
        let mut out = vec![first_line];
        if !rest.is_empty() {
            out.extend(non_empty(wrap(&rest, MAX_CHARS_VB), rest.clone()));
        }
        for l in [
            format!("Motivo: {}", self.motivo),
            format!("Fecha: {}", self.fecha_texto()),
        ] {
            out.extend(non_empty(wrap(&l, wrap_w), l));
        }
        out
    }

    /// Reception stamp lines below the `RECIBIDO` title.
    pub fn text_lines_recibido(&self) -> Vec<String> {
        let mut raw = vec![
            format!("Fecha: {}", self.fecha_texto()),
            format!("Por: {}", self.nombre_completo),
        ];
        if !self.cargo.is_empty() {
            raw.push(format!("Cargo: {}", self.cargo));
        }
        raw.into_iter()
            .flat_map(|l| non_empty(wrap(&l, MAX_CHARS_RECIBIDO), l))
            .collect()
    }

    pub fn text_lines_membrete(&self) -> Vec<String> {
        let out: Vec<String> = [&self.nombre_doc, &self.lugar_y_fecha]
            .into_iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect();
        if out.is_empty() {
            vec!["-".into()]
        } else {
            out
        }
    }
}

/// `textwrap.wrap(line) or [line]`.
fn non_empty(lines: Vec<String>, original: String) -> Vec<String> {
    if lines.is_empty() {
        vec![original]
    } else {
        lines
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample(style: StampStyle) -> StampData {
        StampData {
            nombre_completo: "PEREZ GOMEZ JUAN CARLOS FIR 12345678 hard".into(),
            cargo: String::new(),
            motivo: "Firma Digital".into(),
            fecha: SigningTime {
                unix: 1_778_100_837,
                utc_offset_minutes: -300,
            },
            visto_bueno: false,
            stamp_x: 0.0,
            stamp_y: 0.0,
            vb_orden: 0,
            lugar_y_fecha: String::new(),
            nombre_doc: String::new(),
            membrete_solo: false,
            style,
            logo_size: None,
            logo_label: false,
        }
    }

    #[test]
    fn parses_styles() {
        use StampStyle::*;
        assert_eq!(StampStyle::parse("", false).unwrap(), Firma);
        assert_eq!(StampStyle::parse("", true).unwrap(), VistoBueno);
        assert_eq!(StampStyle::parse("firma", true).unwrap(), Firma);
        assert_eq!(StampStyle::parse("visto_bueno", false).unwrap(), VistoBueno);
        assert_eq!(StampStyle::parse(" Solo_Logo ", false).unwrap(), SoloLogo);
        assert_eq!(StampStyle::parse("recibido", true).unwrap(), Recibido);
        for s in [Firma, VistoBueno, SoloLogo, Recibido] {
            assert_eq!(StampStyle::parse(s.as_str(), false).unwrap(), s);
        }
        let err = StampStyle::parse("sello", false).unwrap_err();
        assert!(matches!(err, DomainError::InvalidParams(_)), "{err}");
        assert!(err.to_string().contains("stamp_style inválido"), "{err}");
    }

    #[test]
    fn effective_style_falls_back() {
        let mut d = sample(StampStyle::SoloLogo);
        assert_eq!(d.effective_style(), StampStyle::Firma);
        d.logo_size = Some((300, 275));
        assert_eq!(d.effective_style(), StampStyle::SoloLogo);
        d.visto_bueno = true;
        assert_eq!(d.effective_style(), StampStyle::VistoBueno);
    }

    #[test]
    fn recibido_lines() {
        let mut d = sample(StampStyle::Recibido);
        assert_eq!(
            d.text_lines_recibido(),
            [
                "Fecha: 06.05.2026 15:53:57 -0500",
                "Por: PEREZ GOMEZ JUAN CARLOS FIR",
                "12345678 hard",
            ]
        );
        d.cargo = "Jefe de la Oficina de Trámite Documentario".into();
        let lines = d.text_lines_recibido();
        assert_eq!(lines[3], "Cargo: Jefe de la Oficina de");
        assert_eq!(lines[4], "Trámite Documentario");
        assert!(
            lines
                .iter()
                .all(|l| l.chars().count() <= MAX_CHARS_RECIBIDO)
        );
    }
}
