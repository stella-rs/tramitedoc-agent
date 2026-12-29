//! Decoded PNG logo, downscaled and split into RGB + alpha for embedding.

use std::sync::{Arc, Mutex};

use td_domain::{DomainError, Result};
use td_pades::Image;

/// Embedded logo resolution: 6 px per point (like `_LOGO_HIRES`).
const LOGO_HIRES: f64 = 6.0;

/// Largest logo decoded: a few KB of PNG can declare gigabytes of pixels.
const MAX_LOGO_PIXELS: u64 = 25_000_000;

/// Sizes of one logo kept ready to embed (firma, V°B°, solo_logo and membrete boxes, typically).
const KEPT_SIZES: usize = 8;

/// Images of one logo by pixel size.
type Sizes = Arc<Mutex<Vec<((u32, u32), Image)>>>;

/// Decoded logo (8-bit RGBA).
#[derive(Debug, Clone)]
pub struct Logo {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Images already resampled, by pixel size; shared by clones, so each size is resampled and
    /// compressed once.
    images: Sizes,
}

impl Logo {
    pub fn from_png(data: &[u8]) -> Result<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|e| DomainError::invalid(format!("logo PNG inválido: {e}")))?;
        let (width, height) = reader.info().size();
        if u64::from(width) * u64::from(height) > MAX_LOGO_PIXELS {
            return Err(DomainError::invalid(format!(
                "logo PNG demasiado grande: {width}×{height} píxeles"
            )));
        }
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
            images: Arc::default(),
        })
    }

    /// Area-average resample to `w`×`h` (downscale only).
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
            images: Arc::default(),
        }
    }

    /// Image to embed at `disp_w`×`disp_h` pt.
    pub(super) fn to_image(&self, disp_w: f64, disp_h: f64) -> Image {
        let size = ((disp_w * LOGO_HIRES) as u32, (disp_h * LOGO_HIRES) as u32);
        let mut kept = self.images.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, image)) = kept.iter().find(|(s, _)| *s == size) {
            return image.clone();
        }
        let image = self.render(size);
        if kept.len() == KEPT_SIZES {
            kept.remove(0);
        }
        kept.push((size, image.clone()));
        image
    }

    fn render(&self, (w, h): (u32, u32)) -> Image {
        let img = self.resized(w, h);
        let rgb: Vec<u8> = img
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
            rgb: rgb.into(),
            alpha: alpha.map(Into::into),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        let mut writer = encoder.write_header().unwrap();
        let rows = vec![0u8; width.div_ceil(8) as usize * height as usize];
        writer.write_image_data(&rows).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn a_small_file_with_too_many_pixels_is_rejected() {
        assert_eq!(Logo::from_png(&png(400, 200)).unwrap().width, 400);
        let bomb = png(20_000, 20_000);
        assert!(bomb.len() < 512 * 1024, "cabe en el límite de tamaño");
        let error = Logo::from_png(&bomb).unwrap_err().to_string();
        assert!(error.contains("demasiado grande"), "{error}");
    }
}
