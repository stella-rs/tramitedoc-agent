//! Signature field appearance: a Form XObject with fonts and images.

/// RGB(A) image for the appearance (the logo).
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGB pixels, 8 bits, uncompressed.
    pub rgb: Vec<u8>,
    /// Alpha channel (1 byte per pixel), if any.
    pub alpha: Option<Vec<u8>>,
}

/// Standard PDF font (not embedded): `Helvetica`, `Helvetica-Bold`.
#[derive(Debug, Clone)]
pub struct StandardFont {
    /// Resource name in the content stream (`F1`).
    pub resource: String,
    pub base_font: String,
}

#[derive(Debug, Clone)]
pub struct Appearance {
    /// `/BBox [0 0 width height]` box, in unrotated page space.
    pub width: f64,
    pub height: f64,
    pub content: Vec<u8>,
    pub fonts: Vec<StandardFont>,
    /// (resource name, image).
    pub images: Vec<(String, Image)>,
}

impl Appearance {
    pub fn empty(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            content: Vec::new(),
            fonts: Vec::new(),
            images: Vec::new(),
        }
    }
}
