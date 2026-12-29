//! Objects of one signature (field, page, AcroForm), before the revision is written.

use lopdf::{Dictionary, Object, ObjectId, StringFormat};
use td_domain::{DomainError, Result};

use super::SignatureSpec;
use super::xobject::{appearance_object, name};
use crate::document::PdfDocument;
use crate::objects::{self, text_string};
use crate::revision::Revision;

/// Fixed width: the real values are written over it, once the offsets are known.
pub(super) const BYTE_RANGE_PLACEHOLDER: &str = "[0 0000000000 0000000000 0000000000]";

/// Appends `field` to an array: returns it if inline, rewrites it in the revision if indirect.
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
            rev.put(*id, Object::Array(arr));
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

/// Prepared signature: its revision and where `/Contents` goes inside the signature object.
pub(super) struct Prepared {
    pub rev: Revision,
    pub sig_id: ObjectId,
    pub contents_rel: usize,
}

/// Appearance, signature, field, page and AcroForm of a new signature with `reserved` bytes for the CMS.
pub(super) fn prepare(
    pdf: &PdfDocument,
    page_id: ObjectId,
    spec: &SignatureSpec,
    reserved: usize,
) -> Result<Prepared> {
    let mut rev = Revision::new(pdf);

    // Appearance, signature and field.
    let ap_id = appearance_object(&mut rev, pdf, &spec.appearance);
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
    if !spec.contact_info.is_empty() {
        sig_dict.set("ContactInfo", text_string(&spec.contact_info));
    }
    // ByteRange and Contents are written by hand to know their offsets.
    let mut sig_body = b"<</ByteRange ".to_vec();
    sig_body.extend_from_slice(BYTE_RANGE_PLACEHOLDER.as_bytes());
    sig_body.extend_from_slice(b"/Contents <");
    let contents_rel = sig_body.len() - 1;
    sig_body.extend(std::iter::repeat_n(b'0', reserved * 2));
    sig_body.push(b'>');
    let mut rest = Vec::new();
    objects::dict(&sig_dict, &mut rest);
    sig_body.extend_from_slice(&rest[2..]); // without the leading `<<`
    // In memory it goes without `/Contents`: only the fields matter for the next signature.
    rev.put_raw(sig_id, sig_body, Object::Dictionary(sig_dict));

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
    field.set("F", Object::Integer(132)); // print + locked
    field.set("P", Object::Reference(page_id));
    field.set("AP", Object::Dictionary(ap));
    rev.put(field_id, Object::Dictionary(field));

    // Page: /Annots += field.
    let mut page = pdf
        .doc
        .get_dictionary(page_id)
        .map_err(|e| DomainError::UnsupportedDocument(e.to_string()))?
        .clone();
    if let Some(inline) = append_ref(pdf, &mut rev, page.get(b"Annots").ok(), field_id)? {
        page.set("Annots", inline);
    }
    rev.put(page_id, Object::Dictionary(page));

    // AcroForm: /Fields += field, /SigFlags 3.
    let (catalog_id, catalog) = pdf.catalog()?;
    let mut catalog = catalog.clone();
    match catalog.get(b"AcroForm").ok().cloned() {
        Some(Object::Reference(acro_id)) => {
            let mut acro = pdf
                .doc
                .get_dictionary(acro_id)
                .map_err(|e| DomainError::UnsupportedDocument(e.to_string()))?
                .clone();
            if let Some(inline) = append_ref(pdf, &mut rev, acro.get(b"Fields").ok(), field_id)? {
                acro.set("Fields", inline);
            }
            acro.set("SigFlags", Object::Integer(3));
            rev.put(acro_id, Object::Dictionary(acro));
        }
        Some(Object::Dictionary(mut acro)) => {
            if let Some(inline) = append_ref(pdf, &mut rev, acro.get(b"Fields").ok(), field_id)? {
                acro.set("Fields", inline);
            }
            acro.set("SigFlags", Object::Integer(3));
            catalog.set("AcroForm", Object::Dictionary(acro));
            rev.put(catalog_id, Object::Dictionary(catalog));
        }
        _ => {
            let acro_id = rev.alloc();
            let mut acro = Dictionary::new();
            acro.set("Fields", Object::Array(vec![Object::Reference(field_id)]));
            acro.set("SigFlags", Object::Integer(3));
            rev.put(acro_id, Object::Dictionary(acro));
            catalog.set("AcroForm", Object::Reference(acro_id));
            rev.put(catalog_id, Object::Dictionary(catalog));
        }
    }
    Ok(Prepared {
        rev,
        sig_id,
        contents_rel,
    })
}
