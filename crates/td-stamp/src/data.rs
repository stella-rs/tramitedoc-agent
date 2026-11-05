//! Datos del sello y sus líneas de texto (`stamper/models.py`).

use td_pades::SigningTime;

use crate::textwrap::wrap;

const MAX_CHARS: usize = 35;
const MAX_CHARS_VB: usize = 26;

#[derive(Debug, Clone)]
pub struct StampData {
    /// CN completo del firmante (p. ej. "PEREZ JUAN FIR 12345678 hard").
    pub nombre_completo: String,
    pub cargo: String,
    pub motivo: String,
    pub fecha: SigningTime,
    pub visto_bueno: bool,
    /// Fracción del ancho/alto de la página (0 = posición por defecto).
    pub stamp_x: f64,
    pub stamp_y: f64,
    /// Slot fijo del V°B° (1 = abajo); 0 = apilar sobre el V°B° más alto.
    pub vb_orden: u32,
    pub lugar_y_fecha: String,
    pub nombre_doc: String,
    /// Numerador: solo `nombre_doc` y `lugar_y_fecha`.
    pub membrete_solo: bool,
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
