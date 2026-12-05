//! Form XObject for the signature appearance, with its fonts and images.

use lopdf::{Dictionary, Object, ObjectId, Stream, StringFormat};

use crate::appearance::{Appearance, Image};
use crate::document::PdfDocument;
use crate::revision::Revision;

pub(super) fn name(n: &str) -> Object {
    Object::Name(n.as_bytes().to_vec())
}

/// Key in our image dictionaries that identifies the pixels (viewers ignore unknown keys).
const IMAGE_ID_KEY: &str = "TdImageId";

/// An image this tool already embedded in an earlier revision of the document (the logo of an
/// earlier page or signer).
fn existing_image(pdf: &PdfDocument, id: &str) -> Option<ObjectId> {
    pdf.doc.objects.iter().find_map(|(oid, obj)| {
        let v = obj
            .as_stream()
            .ok()?
            .dict
            .get(IMAGE_ID_KEY.as_bytes())
            .ok()?
            .as_str()
            .ok()?;
        (v == id.as_bytes()).then_some(*oid)
    })
}

/// Image XObject, reusing the one an earlier revision of the document already embedded.
fn image_object(rev: &mut Revision, pdf: &PdfDocument, img: &Image) -> ObjectId {
    let key = img.id();
    if let Some(id) = existing_image(pdf, &key) {
        return id;
    }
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
        rev.put(
            smask,
            &Object::Stream(Stream::new(sm, alpha.deflated().to_vec())),
        );
        dict.set("SMask", Object::Reference(smask));
    }
    dict.set(
        IMAGE_ID_KEY,
        Object::String(key.into_bytes(), StringFormat::Literal),
    );
    let id = rev.alloc();
    rev.put(
        id,
        &Object::Stream(Stream::new(dict, img.rgb.deflated().to_vec())),
    );
    id
}

pub(super) fn appearance_object(
    rev: &mut Revision,
    pdf: &PdfDocument,
    ap: &Appearance,
) -> ObjectId {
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
        let id = image_object(rev, pdf, img);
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
