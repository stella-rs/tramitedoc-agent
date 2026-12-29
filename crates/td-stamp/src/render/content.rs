//! Content-stream builder: WinAnsi text, images and page counter-rotation.

use td_pades::{Appearance, Image, StandardFont};

use super::logo::Logo;
use crate::bounds::StampBounds;

/// Text in WinAnsiEncoding (cp1252) as a PDF literal string.
pub(super) fn pdf_text(s: &str) -> String {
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

/// `cm` that counter-rotates the content on pages with `/Rotate`.
fn rotation_cm(rotate: i32, logical_w: f64, logical_h: f64) -> String {
    match rotate {
        90 => format!("0 1 -1 0 {} 0 cm", n(logical_h)),
        180 => format!("-1 0 0 -1 {} {} cm", n(logical_w), n(logical_h)),
        270 => format!("0 -1 1 0 0 {} cm", n(logical_w)),
        _ => String::new(),
    }
}

pub(super) struct Builder {
    ops: Vec<String>,
    images: Vec<(String, Image)>,
    fonts: Vec<StandardFont>,
}

impl Builder {
    pub(super) fn new() -> Self {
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

    pub(super) fn text(&mut self, base: &str, size: f64, x: f64, y: f64, s: &str) {
        let f = self.font(base);
        self.ops.push(format!(
            "BT /{f} {} Tf 0 0 0 rg {} {} Td {} Tj ET",
            n(size),
            n(x),
            n(y),
            pdf_text(s)
        ));
    }

    /// Filled black rectangle.
    pub(super) fn bar(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.ops.push(format!(
            "q 0 0 0 rg {} {} {} {} re f Q",
            n(x),
            n(y),
            n(w),
            n(h)
        ));
    }

    pub(super) fn image(&mut self, logo: &Logo, x: f64, y: f64, w: f64, h: f64) {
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

    pub(super) fn finish(mut self, bounds: &StampBounds, rotate: Option<(f64, f64)>) -> Appearance {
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
