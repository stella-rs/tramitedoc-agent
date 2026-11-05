//! Firma PAdES por actualización incremental.
//!
//! Nunca se reescribe el PDF original: se agrega al final una revisión con
//! los objetos nuevos o modificados y una tabla xref **clásica** con `/Prev`
//! (el agente Python forzaba tabla clásica porque Firma ONPE fallaba con
//! revisiones xref-stream encadenadas).

use std::collections::BTreeMap;
use std::io::Write;

use lopdf::{Dictionary, Object, ObjectId, Stream, StringFormat};
use sha2::{Digest, Sha256};
use td_domain::model::DigestAlgorithm;
use td_domain::ports::{Signer, Timestamper};
use td_domain::{DomainError, Result};

use crate::appearance::{Appearance, Image};
use crate::cms::PreparedCms;
use crate::der::civil;
use crate::document::PdfDocument;
use crate::objects::{self, text_string};

/// Hora de la firma con su desfase (Perú: -300 minutos).
#[derive(Debug, Clone, Copy)]
pub struct SigningTime {
    pub unix: i64,
    pub utc_offset_minutes: i32,
}

impl SigningTime {
    /// `D:YYYYMMDDHHmmss-05'00'`
    pub fn pdf_date(&self) -> String {
        let (y, mo, d, h, mi, s) = civil(self.unix + self.utc_offset_minutes as i64 * 60);
        let off = self.utc_offset_minutes.abs();
        let sign = if self.utc_offset_minutes < 0 {
            '-'
        } else {
            '+'
        };
        format!(
            "D:{y:04}{mo:02}{d:02}{h:02}{mi:02}{s:02}{sign}{:02}'{:02}'",
            off / 60,
            off % 60
        )
    }
}

pub struct SignatureSpec {
    pub field_name: String,
    /// Página (base 0).
    pub page_index: usize,
    /// `[llx, lly, urx, ury]` en espacio de página sin rotar.
    pub rect: [f64; 4],
    pub appearance: Appearance,
    pub reason: String,
    pub location: String,
    pub contact_info: String,
    pub time: SigningTime,
}

const BYTE_RANGE_PLACEHOLDER: &str = "[0 0000000000 0000000000 0000000000]";

/// Bytes reservados para el CMS: cadena + firma + sello de tiempo, con holgura.
fn reserved_bytes(chain_len: usize, with_timestamp: bool) -> usize {
    8192 + chain_len + if with_timestamp { 12_288 } else { 0 }
}

struct Revision {
    objects: BTreeMap<ObjectId, Vec<u8>>,
    next_id: u32,
}

impl Revision {
    fn alloc(&mut self) -> ObjectId {
        let id = (self.next_id, 0);
        self.next_id += 1;
        id
    }
    fn put(&mut self, id: ObjectId, obj: &Object) {
        let mut body = Vec::new();
        objects::write(obj, &mut body);
        self.objects.insert(id, body);
    }
}

fn name(n: &str) -> Object {
    Object::Name(n.as_bytes().to_vec())
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).expect("compresión en memoria");
    e.finish().expect("compresión en memoria")
}

fn image_object(rev: &mut Revision, img: &Image) -> ObjectId {
    let mut dict = Dictionary::new();
    dict.set("Type", name("XObject"));
    dict.set("Subtype", name("Image"));
    dict.set("Width", Object::Integer(img.width as i64));
    dict.set("Height", Object::Integer(img.height as i64));
    dict.set("ColorSpace", name("DeviceRGB"));
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("Filter", name("FlateDecode"));
    if let Some(alpha) = &img.alpha {
        let mut sm = Dictionary::new();
        sm.set("Type", name("XObject"));
        sm.set("Subtype", name("Image"));
        sm.set("Width", Object::Integer(img.width as i64));
        sm.set("Height", Object::Integer(img.height as i64));
        sm.set("ColorSpace", name("DeviceGray"));
        sm.set("BitsPerComponent", Object::Integer(8));
        sm.set("Filter", name("FlateDecode"));
        let smask = rev.alloc();
        rev.put(smask, &Object::Stream(Stream::new(sm, deflate(alpha))));
        dict.set("SMask", Object::Reference(smask));
    }
    let id = rev.alloc();
    rev.put(id, &Object::Stream(Stream::new(dict, deflate(&img.rgb))));
    id
}

fn appearance_object(rev: &mut Revision, ap: &Appearance) -> ObjectId {
    let mut fonts = Dictionary::new();
    for f in &ap.fonts {
        let mut fd = Dictionary::new();
        fd.set("Type", name("Font"));
        fd.set("Subtype", name("Type1"));
        fd.set("BaseFont", name(&f.base_font));
        fd.set("Encoding", name("WinAnsiEncoding"));
        let id = rev.alloc();
        rev.put(id, &Object::Dictionary(fd));
        fonts.set(f.resource.as_str(), Object::Reference(id));
    }
    let mut xobjects = Dictionary::new();
    for (res, img) in &ap.images {
        let id = image_object(rev, img);
        xobjects.set(res.as_str(), Object::Reference(id));
    }
    let mut resources = Dictionary::new();
    if !ap.fonts.is_empty() {
        resources.set("Font", Object::Dictionary(fonts));
    }
    if !ap.images.is_empty() {
        resources.set("XObject", Object::Dictionary(xobjects));
    }
    let mut dict = Dictionary::new();
    dict.set("Type", name("XObject"));
    dict.set("Subtype", name("Form"));
    dict.set(
        "BBox",
        Object::Array(vec![
            0.into(),
            0.into(),
            Object::Real(ap.width as f32),
            Object::Real(ap.height as f32),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    let id = rev.alloc();
    rev.put(id, &Object::Stream(Stream::new(dict, ap.content.clone())));
    id
}

/// Agrega `field` a un array (inline o indirecto). Devuelve el array nuevo
/// cuando era inline; si era indirecto, lo reescribe en la revisión.
fn append_ref(
    pdf: &PdfDocument,
    rev: &mut Revision,
    value: Option<&Object>,
    field: ObjectId,
) -> Result<Option<Object>> {
    match value {
        None => Ok(Some(Object::Array(vec![Object::Reference(field)]))),
        Some(Object::Reference(id)) => {
            let arr = pdf
                .doc
                .get_object(*id)
                .and_then(|o| o.as_array())
                .map_err(|e| DomainError::UnsupportedDocument(e.to_string()))?;
            let mut arr = arr.clone();
            arr.push(Object::Reference(field));
            rev.put(*id, &Object::Array(arr));
            Ok(None)
        }
        Some(Object::Array(arr)) => {
            let mut arr = arr.clone();
            arr.push(Object::Reference(field));
            Ok(Some(Object::Array(arr)))
        }
        Some(_) => Err(DomainError::UnsupportedDocument(
            "/Annots o /Fields con un tipo inesperado".into(),
        )),
    }
}

/// Firma `pdf` y devuelve el PDF con la nueva revisión.
pub async fn sign_pdf(
    pdf_bytes: &[u8],
    spec: &SignatureSpec,
    signer: &dyn Signer,
    timestamper: Option<&dyn Timestamper>,
) -> Result<Vec<u8>> {
    let pdf = PdfDocument::parse(pdf_bytes)?;
    let page_id = *pdf.page_ids().get(spec.page_index).ok_or_else(|| {
        DomainError::invalid(format!("El PDF no tiene la página {}", spec.page_index + 1))
    })?;
    let chain = signer.certificate_chain().to_vec();
    let chain_len: usize = chain.iter().map(|c| c.0.len()).sum();
    let reserved = reserved_bytes(chain_len, timestamper.is_some());

    let mut rev = Revision {
        objects: BTreeMap::new(),
        next_id: pdf.doc.max_id + 1,
    };

    // Apariencia, firma y campo.
    let ap_id = appearance_object(&mut rev, &spec.appearance);
    let sig_id = rev.alloc();
    let field_id = rev.alloc();

    let mut sig_dict = Dictionary::new();
    sig_dict.set("Type", name("Sig"));
    sig_dict.set("Filter", name("Adobe.PPKLite"));
    sig_dict.set("SubFilter", name("ETSI.CAdES.detached"));
    sig_dict.set(
        "M",
        Object::String(spec.time.pdf_date().into_bytes(), StringFormat::Literal),
    );
    sig_dict.set("Reason", text_string(&spec.reason));
    sig_dict.set("Location", text_string(&spec.location));
    sig_dict.set("ContactInfo", text_string(&spec.contact_info));
    // ByteRange y Contents se escriben a mano para conocer sus offsets.
    let mut sig_body = b"<</ByteRange ".to_vec();
    sig_body.extend_from_slice(BYTE_RANGE_PLACEHOLDER.as_bytes());
    sig_body.extend_from_slice(b"/Contents <");
    let contents_rel = sig_body.len() - 1;
    sig_body.extend(std::iter::repeat_n(b'0', reserved * 2));
    sig_body.push(b'>');
    let mut rest = Vec::new();
    objects::dict(&sig_dict, &mut rest);
    sig_body.extend_from_slice(&rest[2..]); // sin el `<<` inicial
    rev.objects.insert(sig_id, sig_body);

    let [llx, lly, urx, ury] = spec.rect;
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(ap_id));
    let mut field = Dictionary::new();
    field.set("Type", name("Annot"));
    field.set("Subtype", name("Widget"));
    field.set("FT", name("Sig"));
    field.set("T", text_string(&spec.field_name));
    field.set("V", Object::Reference(sig_id));
    field.set(
        "Rect",
        Object::Array(
            [llx, lly, urx, ury]
                .iter()
                .map(|v| Object::Real(*v as f32))
                .collect(),
        ),
    );
    field.set("F", Object::Integer(132)); // imprimir + bloqueado
    field.set("P", Object::Reference(page_id));
    field.set("AP", Object::Dictionary(ap));
    rev.put(field_id, &Object::Dictionary(field));

    // Página: /Annots += campo.
    let mut page = pdf
        .doc
        .get_dictionary(page_id)
        .map_err(|e| DomainError::UnsupportedDocument(e.to_string()))?
        .clone();
    if let Some(inline) = append_ref(&pdf, &mut rev, page.get(b"Annots").ok(), field_id)? {
        page.set("Annots", inline);
    }
    rev.put(page_id, &Object::Dictionary(page));

    // AcroForm: /Fields += campo, /SigFlags 3.
    let (catalog_id, catalog) = pdf.catalog()?;
    let mut catalog = catalog.clone();
    match catalog.get(b"AcroForm").ok().cloned() {
        Some(Object::Reference(acro_id)) => {
            let mut acro = pdf
                .doc
                .get_dictionary(acro_id)
                .map_err(|e| DomainError::UnsupportedDocument(e.to_string()))?
                .clone();
            if let Some(inline) = append_ref(&pdf, &mut rev, acro.get(b"Fields").ok(), field_id)? {
                acro.set("Fields", inline);
            }
            acro.set("SigFlags", Object::Integer(3));
            rev.put(acro_id, &Object::Dictionary(acro));
        }
        Some(Object::Dictionary(mut acro)) => {
            if let Some(inline) = append_ref(&pdf, &mut rev, acro.get(b"Fields").ok(), field_id)? {
                acro.set("Fields", inline);
            }
            acro.set("SigFlags", Object::Integer(3));
            catalog.set("AcroForm", Object::Dictionary(acro));
            rev.put(catalog_id, &Object::Dictionary(catalog));
        }
        _ => {
            let acro_id = rev.alloc();
            let mut acro = Dictionary::new();
            acro.set("Fields", Object::Array(vec![Object::Reference(field_id)]));
            acro.set("SigFlags", Object::Integer(3));
            rev.put(acro_id, &Object::Dictionary(acro));
            catalog.set("AcroForm", Object::Reference(acro_id));
            rev.put(catalog_id, &Object::Dictionary(catalog));
        }
    }

    // --- Escritura de la revisión ---
    let mut out = pdf_bytes.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();
    let mut contents_at = 0usize;
    let mut byte_range_at = 0usize;
    for (&(id, generation), body) in &rev.objects {
        offsets.insert(id, (out.len(), generation));
        let header = format!("{id} {generation} obj\n");
        out.extend_from_slice(header.as_bytes());
        if (id, generation) == sig_id {
            contents_at = out.len() + contents_rel;
            byte_range_at = out.len() + b"<</ByteRange ".len();
        }
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_at = out.len();
    out.extend_from_slice(b"xref\n");
    let ids: Vec<u32> = offsets.keys().copied().collect();
    let mut i = 0;
    while i < ids.len() {
        let start = ids[i];
        let mut j = i;
        while j + 1 < ids.len() && ids[j + 1] == ids[j] + 1 {
            j += 1;
        }
        out.extend_from_slice(format!("{start} {}\n", j - i + 1).as_bytes());
        for id in &ids[i..=j] {
            let (off, generation) = offsets[id];
            out.extend_from_slice(format!("{off:010} {generation:05} n \n").as_bytes());
        }
        i = j + 1;
    }

    let mut trailer = Dictionary::new();
    trailer.set("Size", Object::Integer(rev.next_id as i64));
    trailer.set("Root", Object::Reference(catalog_id));
    if let Ok(info) = pdf.doc.trailer.get(b"Info") {
        trailer.set("Info", info.clone());
    }
    let new_id = Sha256::digest(
        [
            pdf_bytes,
            spec.field_name.as_bytes(),
            &spec.time.unix.to_be_bytes(),
        ]
        .concat(),
    )[..16]
        .to_vec();
    let first_id = pdf
        .doc
        .trailer
        .get(b"ID")
        .ok()
        .and_then(|o| o.as_array().ok())
        .and_then(|a| a.first().cloned())
        .unwrap_or_else(|| Object::String(new_id.clone(), StringFormat::Hexadecimal));
    trailer.set(
        "ID",
        Object::Array(vec![
            first_id,
            Object::String(new_id, StringFormat::Hexadecimal),
        ]),
    );
    trailer.set("Prev", Object::Integer(pdf.doc.xref_start as i64));
    out.extend_from_slice(b"trailer\n");
    objects::dict(&trailer, &mut out);
    out.extend_from_slice(format!("\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());

    // --- ByteRange y digest ---
    let contents_end = contents_at + reserved * 2 + 2; // `<` + hex + `>`
    let byte_range = format!(
        "[0 {contents_at} {contents_end} {}",
        out.len() - contents_end
    );
    if byte_range.len() + 1 > BYTE_RANGE_PLACEHOLDER.len() {
        return Err(DomainError::internal("ByteRange no cabe en el marcador"));
    }
    let padded = format!(
        "{byte_range}{}]",
        " ".repeat(BYTE_RANGE_PLACEHOLDER.len() - byte_range.len() - 1)
    );
    out[byte_range_at..byte_range_at + padded.len()].copy_from_slice(padded.as_bytes());

    let mut hasher = Sha256::new();
    hasher.update(&out[..contents_at]);
    hasher.update(&out[contents_end..]);
    let content_digest = hasher.finalize();

    // --- CMS ---
    let cms = PreparedCms::new(&chain, &content_digest)?;
    let (alg, to_sign) = cms.digest_to_sign();
    let signature = signer.sign_digest(alg, &to_sign).await?;
    let token = match timestamper {
        Some(tsa) => Some(
            tsa.timestamp(DigestAlgorithm::Sha256, &Sha256::digest(&signature))
                .await?,
        ),
        None => None,
    };
    let der = cms.finish(&signature, token.as_deref())?;
    if der.len() > reserved {
        return Err(DomainError::internal(format!(
            "La firma ({} bytes) no cabe en el espacio reservado ({reserved})",
            der.len()
        )));
    }
    let hex: Vec<u8> = der
        .iter()
        .flat_map(|b| format!("{b:02X}").into_bytes())
        .collect();
    out[contents_at + 1..contents_at + 1 + hex.len()].copy_from_slice(&hex);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_date_peru() {
        let t = SigningTime {
            unix: 1_778_100_837,
            utc_offset_minutes: -300,
        };
        assert_eq!(t.pdf_date(), "D:20260506155357-05'00'");
    }
}
