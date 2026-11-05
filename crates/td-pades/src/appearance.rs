//! Apariencia de un campo de firma: un Form XObject con fuentes e imágenes.

/// Imagen RGB(A) para la apariencia (el logo).
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Píxeles RGB, 8 bits, sin comprimir.
    pub rgb: Vec<u8>,
    /// Canal alfa (1 byte por píxel), si lo tiene.
    pub alpha: Option<Vec<u8>>,
}

/// Fuente estándar de PDF (no se incrusta): `Helvetica`, `Helvetica-Bold`.
#[derive(Debug, Clone)]
pub struct StandardFont {
    /// Nombre del recurso en el content stream (`F1`).
    pub resource: String,
    pub base_font: String,
}

#[derive(Debug, Clone)]
pub struct Appearance {
    /// Caja `/BBox [0 0 width height]`, en espacio de página sin rotar.
    pub width: f64,
    pub height: f64,
    pub content: Vec<u8>,
    pub fonts: Vec<StandardFont>,
    /// (nombre del recurso, imagen).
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
