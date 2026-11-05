//! Lectura de lo que el firmador necesita del PDF.

use lopdf::{Dictionary, Document, Object, ObjectId};
use td_domain::{DomainError, Result};

use crate::objects::decode_text;

pub struct PdfDocument {
    pub doc: Document,
    pub bytes: Vec<u8>,
}

/// Campo de firma existente.
#[derive(Debug, Clone, PartialEq)]
pub struct SignatureField {
    pub name: String,
    /// `[llx, lly, urx, ury]` en espacio de página sin rotar.
    pub rect: Option<[f64; 4]>,
    /// Diccionario `/V` (la firma), si el campo está firmado.
    pub value: Option<Dictionary>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageGeometry {
    pub width: f64,
    pub height: f64,
    pub rotate: i32,
}

/// Valor del último `startxref` del archivo.
fn last_startxref(bytes: &[u8]) -> Option<usize> {
    let tail = &bytes[bytes.len().saturating_sub(2048)..];
    let pos = tail.windows(9).rposition(|w| w == b"startxref")?;
    String::from_utf8_lossy(&tail[pos + 9..])
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Verifica que las tablas xref clásicas del archivo apunten a objetos
/// reales. `lopdf` repara en memoria una xref dañada, pero la revisión nueva
/// encadena con `/Prev` a la tabla original: firmar un PDF así produce un
/// archivo que otros lectores no pueden abrir (pyHanko lo rechazaba).
fn check_xref_chain(bytes: &[u8], mut offset: usize) -> Result<()> {
    let broken = |detail: String| {
        DomainError::UnsupportedDocument(format!(
            "No se pudo leer el PDF: tabla xref dañada ({detail})"
        ))
    };
    for _ in 0..64 {
        let Some(section) = bytes.get(offset..) else {
            return Err(broken(format!("startxref {offset} fuera del archivo")));
        };
        if !section.starts_with(b"xref") {
            // xref stream: lo valida lopdf al leerlo.
            return Ok(());
        }
        let text = String::from_utf8_lossy(&section[..section.len().min(1 << 20)]);
        let mut lines = text.lines().skip(1);
        let mut trailer_at = None;
        while let Some(line) = lines.next() {
            let line = line.trim();
            if line.starts_with("trailer") {
                trailer_at = text.find("trailer");
                break;
            }
            let mut parts = line.split_whitespace();
            let (Some(start), Some(count)) = (
                parts.next().and_then(|v| v.parse::<u32>().ok()),
                parts.next().and_then(|v| v.parse::<u32>().ok()),
            ) else {
                return Err(broken(format!("subsección inválida: {line:?}")));
            };
            for id in start..start + count {
                let entry = lines
                    .next()
                    .ok_or_else(|| broken("tabla incompleta".into()))?;
                let fields: Vec<&str> = entry.split_whitespace().collect();
                if fields.len() < 3 || fields[2] != "n" {
                    continue;
                }
                let off: usize = fields[0]
                    .parse()
                    .map_err(|_| broken(format!("offset inválido: {entry:?}")))?;
                let generation: u32 = fields[1].parse().unwrap_or(0);
                let header = format!("{id} {generation} obj");
                let ok = bytes.get(off..).is_some_and(|b| {
                    let b = &b[..b.len().min(header.len() + 4)];
                    String::from_utf8_lossy(b)
                        .split_whitespace()
                        .take(3)
                        .collect::<Vec<_>>()
                        .join(" ")
                        == header
                });
                if !ok {
                    return Err(broken(format!("el objeto {id} no está en el offset {off}")));
                }
            }
        }
        let Some(t) = trailer_at else {
            return Err(broken("sin trailer".into()));
        };
        let trailer = &text[t..];
        match trailer.find("/Prev").and_then(|p| {
            trailer[p + 5..]
                .split_whitespace()
                .next()?
                .trim_end_matches(">>")
                .parse::<usize>()
                .ok()
        }) {
            Some(prev)
                if trailer
                    .find("/Prev")
                    .is_some_and(|p| p < trailer.find("startxref").unwrap_or(usize::MAX)) =>
            {
                offset = prev
            }
            _ => return Ok(()),
        }
    }
    Err(broken("cadena /Prev demasiado larga".into()))
}

pub fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        // `lopdf` guarda los reales como f32: se convierte por su representación
        // decimal más corta (126.3, no 126.30000305) para no arrastrar error.
        Object::Real(r) => r.to_string().parse().ok(),
        _ => None,
    }
}

impl PdfDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let doc = Document::load_mem(bytes).map_err(|e| {
            DomainError::UnsupportedDocument(format!("No se pudo leer el PDF: {e}"))
        })?;
        if doc.is_encrypted() {
            return Err(DomainError::UnsupportedDocument(
                "El PDF está cifrado".into(),
            ));
        }
        // `lopdf` informa `xref_start = 0` cuando tuvo que reconstruir la xref.
        let startxref = last_startxref(bytes);
        if startxref != Some(doc.xref_start) {
            return Err(DomainError::UnsupportedDocument(
                "No se pudo leer el PDF: tabla xref dañada (se requeriría reparar el archivo)"
                    .into(),
            ));
        }
        check_xref_chain(bytes, doc.xref_start)?;
        Ok(Self {
            doc,
            bytes: bytes.to_vec(),
        })
    }

    pub fn resolve<'a>(&'a self, o: &'a Object) -> &'a Object {
        self.doc.dereference(o).map(|(_, o)| o).unwrap_or(o)
    }

    pub fn page_ids(&self) -> Vec<ObjectId> {
        self.doc.get_pages().into_values().collect()
    }

    pub fn page_count(&self) -> usize {
        self.doc.get_pages().len()
    }

    /// Atributo heredable de la página (busca en `/Parent`).
    fn inherited(&self, page: ObjectId, key: &[u8]) -> Option<&Object> {
        let mut current = self.doc.get_dictionary(page).ok()?;
        for _ in 0..32 {
            if let Ok(v) = current.get(key) {
                return Some(self.resolve(v));
            }
            let parent = current.get(b"Parent").ok()?.as_reference().ok()?;
            current = self.doc.get_dictionary(parent).ok()?;
        }
        None
    }

    /// Dimensiones y rotación de la página `index` (base 0). A4 si no se puede leer.
    pub fn geometry(&self, index: usize) -> PageGeometry {
        let Some(&page) = self.page_ids().get(index) else {
            return PageGeometry {
                width: 595.0,
                height: 842.0,
                rotate: 0,
            };
        };
        let (width, height) = self
            .inherited(page, b"MediaBox")
            .and_then(|mb| mb.as_array().ok())
            .and_then(|a| {
                let v: Vec<f64> = a.iter().filter_map(|o| num(self.resolve(o))).collect();
                (v.len() == 4).then(|| (v[2] - v[0], v[3] - v[1]))
            })
            .unwrap_or((595.0, 842.0));
        let rotate = self
            .inherited(page, b"Rotate")
            .and_then(num)
            .map(|r| (r as i32).rem_euclid(360))
            .unwrap_or(0);
        let rotate = if [0, 90, 180, 270].contains(&rotate) {
            rotate
        } else {
            0
        };
        PageGeometry {
            width,
            height,
            rotate,
        }
    }

    pub fn catalog(&self) -> Result<(ObjectId, &Dictionary)> {
        let id = self
            .doc
            .trailer
            .get(b"Root")
            .and_then(|r| r.as_reference())
            .map_err(|_| DomainError::UnsupportedDocument("El PDF no tiene catálogo".into()))?;
        Ok((
            id,
            self.doc
                .get_dictionary(id)
                .map_err(|e| DomainError::UnsupportedDocument(e.to_string()))?,
        ))
    }

    /// Campos de firma (`/FT /Sig`) de primer nivel de `/AcroForm /Fields`.
    pub fn signature_fields(&self) -> Vec<SignatureField> {
        let Ok((_, catalog)) = self.catalog() else {
            return Vec::new();
        };
        let Some(acro) = catalog
            .get(b"AcroForm")
            .ok()
            .map(|o| self.resolve(o))
            .and_then(|o| o.as_dict().ok())
        else {
            return Vec::new();
        };
        let Some(fields) = acro
            .get(b"Fields")
            .ok()
            .map(|o| self.resolve(o))
            .and_then(|o| o.as_array().ok())
        else {
            return Vec::new();
        };
        fields
            .iter()
            .filter_map(|f| self.resolve(f).as_dict().ok())
            .filter(|f| f.get(b"FT").ok().and_then(|o| o.as_name().ok()) == Some(b"Sig".as_slice()))
            .map(|f| SignatureField {
                name: f
                    .get(b"T")
                    .ok()
                    .and_then(|o| self.resolve(o).as_str().ok())
                    .map(decode_text)
                    .unwrap_or_default(),
                rect: f
                    .get(b"Rect")
                    .ok()
                    .and_then(|o| self.resolve(o).as_array().ok())
                    .and_then(|a| {
                        let v: Vec<f64> = a.iter().filter_map(|o| num(self.resolve(o))).collect();
                        (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
                    }),
                value: f
                    .get(b"V")
                    .ok()
                    .and_then(|o| self.resolve(o).as_dict().ok())
                    .cloned(),
            })
            .collect()
    }
}
