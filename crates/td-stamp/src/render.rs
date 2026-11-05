//! Apariencia de cada sello como Form XObject (`vector_stamp.py`,
//! `membrete_stamp.py`). Texto en Helvetica estándar (WinAnsiEncoding, sin
//! incrustar, como el agente Python) y el logo como imagen.
//!
//! La maquetación imita la de pyHanko (`TextStamp`); la caja (`/Rect`) es
//! la que define la paridad y sale de `bounds.rs`.

use td_domain::{DomainError, Result};
use td_pades::{Appearance, Image, StandardFont};

use crate::bounds::{LOGO_GAP, LOGO_H_PT, LOGO_W_PT, StampBounds};
use crate::data::StampData;

/// Resolución del logo incrustado: 6 px por punto (como `_LOGO_HIRES`).
const LOGO_HIRES: f64 = 6.0;

/// Logo decodificado (RGBA 8 bits).
#[derive(Debug, Clone)]
pub struct Logo {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Logo {
    pub fn from_png(data: &[u8]) -> Result<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|e| DomainError::invalid(format!("logo PNG inválido: {e}")))?;
        let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader
            .next_frame(&mut buf)
            .map_err(|e| DomainError::invalid(format!("logo PNG inválido: {e}")))?;
        let px = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => px.to_vec(),
            png::ColorType::Rgb => px
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => px
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Grayscale => px.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
            png::ColorType::Indexed => {
                return Err(DomainError::invalid("logo PNG indexado sin expandir"));
            }
        };
        Ok(Self {
            width: info.width,
            height: info.height,
            rgba,
        })
    }

    /// Reescala por promedio de área a `w`×`h` (solo reduce).
    fn resized(&self, w: u32, h: u32) -> Self {
        let (w, h) = (w.clamp(1, self.width), h.clamp(1, self.height));
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            let (y0, y1) = (
                y * self.height / h,
                ((y + 1) * self.height / h).max(y * self.height / h + 1),
            );
            for x in 0..w {
                let (x0, x1) = (
                    x * self.width / w,
                    ((x + 1) * self.width / w).max(x * self.width / w + 1),
                );
                let mut acc = [0u32; 4];
                let mut n = 0u32;
                for sy in y0..y1.min(self.height) {
                    for sx in x0..x1.min(self.width) {
                        let i = ((sy * self.width + sx) * 4) as usize;
                        for (a, v) in acc.iter_mut().zip(&self.rgba[i..i + 4]) {
                            *a += *v as u32;
                        }
                        n += 1;
                    }
                }
                let o = ((y * w + x) * 4) as usize;
                for (dst, a) in out[o..o + 4].iter_mut().zip(acc) {
                    *dst = (a / n.max(1)) as u8;
                }
            }
        }
        Self {
            width: w,
            height: h,
            rgba: out,
        }
    }

    /// Imagen para incrustar a `disp_w`×`disp_h` pt.
    fn to_image(&self, disp_w: f64, disp_h: f64) -> Image {
        let img = self.resized((disp_w * LOGO_HIRES) as u32, (disp_h * LOGO_HIRES) as u32);
        let rgb = img
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let alpha: Vec<u8> = img.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let alpha = alpha.iter().any(|a| *a != 255).then_some(alpha);
        Image {
            width: img.width,
            height: img.height,
            rgb,
            alpha,
        }
    }
}

/// Texto en WinAnsiEncoding (cp1252) como cadena literal PDF.
fn pdf_text(s: &str) -> String {
    let mut out = String::from("(");
    for c in s.chars() {
        let b = cp1252(c).unwrap_or(b'?');
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push(')');
    out
}

fn cp1252(c: char) -> Option<u8> {
    let cp = c as u32;
    if cp < 0x80 || (0xa0..=0xff).contains(&cp) {
        return Some(cp as u8);
    }
    const HIGH: [(char, u8); 27] = [
        ('€', 0x80),
        ('‚', 0x82),
        ('ƒ', 0x83),
        ('„', 0x84),
        ('…', 0x85),
        ('†', 0x86),
        ('‡', 0x87),
        ('ˆ', 0x88),
        ('‰', 0x89),
        ('Š', 0x8a),
        ('‹', 0x8b),
        ('Œ', 0x8c),
        ('Ž', 0x8e),
        ('‘', 0x91),
        ('’', 0x92),
        ('“', 0x93),
        ('”', 0x94),
        ('•', 0x95),
        ('–', 0x96),
        ('—', 0x97),
        ('˜', 0x98),
        ('™', 0x99),
        ('š', 0x9a),
        ('›', 0x9b),
        ('œ', 0x9c),
        ('ž', 0x9e),
        ('Ÿ', 0x9f),
    ];
    HIGH.iter().find(|(h, _)| *h == c).map(|(_, b)| *b)
}

fn n(v: f64) -> String {
    td_pades::objects::real(v)
}

/// `cm` que contrarrota el contenido en páginas con `/Rotate`.
fn rotation_cm(rotate: i32, logical_w: f64, logical_h: f64) -> String {
    match rotate {
        90 => format!("0 1 -1 0 {} 0 cm", n(logical_h)),
        180 => format!("-1 0 0 -1 {} {} cm", n(logical_w), n(logical_h)),
        270 => format!("0 -1 1 0 0 {} cm", n(logical_w)),
        _ => String::new(),
    }
}

struct Builder {
    ops: Vec<String>,
    images: Vec<(String, Image)>,
    fonts: Vec<StandardFont>,
}

impl Builder {
    fn new() -> Self {
        Self {
            ops: vec!["q".into()],
            images: Vec::new(),
            fonts: Vec::new(),
        }
    }

    fn font(&mut self, base: &str) -> String {
        if let Some(f) = self.fonts.iter().find(|f| f.base_font == base) {
            return f.resource.clone();
        }
        let res = format!("F{}", self.fonts.len() + 1);
        self.fonts.push(StandardFont {
            resource: res.clone(),
            base_font: base.into(),
        });
        res
    }

    fn text(&mut self, base: &str, size: f64, x: f64, y: f64, s: &str) {
        let f = self.font(base);
        self.ops.push(format!(
            "BT /{f} {} Tf 0 0 0 rg {} {} Td {} Tj ET",
            n(size),
            n(x),
            n(y),
            pdf_text(s)
        ));
    }

    fn image(&mut self, logo: &Logo, x: f64, y: f64, w: f64, h: f64) {
        let res = format!("Im{}", self.images.len() + 1);
        self.images.push((res.clone(), logo.to_image(w, h)));
        self.ops.push(format!(
            "q {} 0 0 {} {} {} cm /{res} Do Q",
            n(w),
            n(h),
            n(x),
            n(y)
        ));
    }

    fn finish(mut self, bounds: &StampBounds, rotate: Option<(f64, f64)>) -> Appearance {
        self.ops.push("Q".into());
        let mut content = self.ops.join("\n");
        if let Some((lw, lh)) = rotate {
            let cm = rotation_cm(bounds.rotate, lw, lh);
            if !cm.is_empty() {
                content = format!("q {cm}\n{content}\nQ");
            }
        }
        Appearance {
            width: bounds.width(),
            height: bounds.height(),
            content: content.into_bytes(),
            fonts: self.fonts,
            images: self.images,
        }
    }
}

/// Dimensiones "lógicas" (sin rotar) de la caja.
fn logical(bounds: &StampBounds) -> (f64, f64) {
    if bounds.rotate == 90 || bounds.rotate == 270 {
        (bounds.height(), bounds.width())
    } else {
        (bounds.width(), bounds.height())
    }
}

/// Alto de línea como pyHanko: `max(size + 1, round(size * 1.15))`.
fn leading(size: f64) -> f64 {
    (size + 1.0).max((size * 1.15).round())
}

/// Sello estándar (logo a la izquierda, texto a la derecha) o V°B° (logo
/// arriba, texto abajo), o numerador (`membrete_solo`).
pub fn render(data: &StampData, bounds: &StampBounds, logo: Option<&Logo>) -> Appearance {
    let mut b = Builder::new();
    if data.membrete_solo {
        // Igual que en Python, el numerador no se contrarrota.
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

// ---------------------------------------------------------------------------
// Membrete (sign_membrete_document): banda superior con coordenadas fijas
// ---------------------------------------------------------------------------

const SIG_FONT: f64 = 5.0;
const SIG_LEAD: f64 = 6.0;
const FECHA_FONT: f64 = 10.0;
const NOMBRE_FONT: f64 = 12.0;
const SIG_TOP_OFFSET: f64 = 3.0;
const FECHA_Y: f64 = 30.0;
const NOMBRE_Y: f64 = 13.0;
const NOMBRE_LEAD: f64 = 14.0;

/// `_wrap_nombre`: máximo 2 líneas que caben en `box_width`.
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

/// Sello del membrete (`MembreteStamp`): bloque de firma arriba a la derecha
/// y lugar/fecha + nombre del documento a la izquierda.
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
        let logo = Logo::from_png(include_bytes!("../../../configs/assets/logo.png")).unwrap();
        assert_eq!((logo.width, logo.height), (300, 275));
        let img = logo.to_image(25.0, 22.9);
        assert_eq!((img.width, img.height), (150, 137));
        assert!(img.alpha.is_some());
    }
}
