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

/// Image dictionary as we write it (without `SMask`), so a reused one can be checked key by key.
fn image_dict(width: u32, height: u32, color_space: &str) -> Dictionary {
    let mut dict = Dictionary::new();
    dict.set("Type", name("XObject"));
    dict.set("Subtype", name("Image"));
    dict.set("Width", Object::Integer(width as i64));
    dict.set("Height", Object::Integer(height as i64));
    dict.set("ColorSpace", name(color_space));
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("Filter", name("FlateDecode"));
    dict
}

/// Whether `stream` is exactly the image we would write: same keys (plus `Length` and, for the
/// main image, `SMask`/our id) and the same compressed bytes.
fn same_image(stream: &Stream, expected: &Dictionary, data: &[u8], extra: &[&[u8]]) -> bool {
    let allowed = |k: &[u8]| k == b"Length" || extra.contains(&k);
    stream.content == data
        && stream
            .dict
            .iter()
            .all(|(k, v)| allowed(k) || expected.get(k).is_ok_and(|want| want == v))
        && expected.iter().all(|(k, _)| stream.dict.has(k))
}

/// An image this tool already embedded in an earlier revision of the document (the logo of an
/// earlier page or signer). The id is only a hint: the input PDF is not trusted, so the pixels,
/// the mask and every key must match what we would write, or the image is embedded again.
fn existing_image(pdf: &PdfDocument, img: &Image, id: &str) -> Option<ObjectId> {
    let rgb = img.rgb.deflated();
    pdf.doc.objects.iter().find_map(|(oid, obj)| {
        let stream = obj.as_stream().ok()?;
        let v = stream
            .dict
            .get(IMAGE_ID_KEY.as_bytes())
            .ok()?
            .as_str()
            .ok()?;
        if v != id.as_bytes() {
            return None;
        }
        let expected = image_dict(img.width, img.height, "DeviceRGB");
        let extra: &[&[u8]] = &[IMAGE_ID_KEY.as_bytes(), b"SMask"];
        if !same_image(stream, &expected, rgb, extra) {
            return None;
        }
        let smask = stream.dict.get(b"SMask").ok();
        let mask_ok = match (&img.alpha, smask) {
            (None, None) => true,
            (Some(alpha), Some(Object::Reference(r))) => pdf
                .doc
                .get_object(*r)
                .and_then(Object::as_stream)
                .is_ok_and(|m| {
                    let want = image_dict(img.width, img.height, "DeviceGray");
                    same_image(m, &want, alpha.deflated(), &[])
                }),
            _ => false,
        };
        mask_ok.then_some(*oid)
    })
}

/// Image XObject, reusing the one an earlier revision of the document already embedded.
fn image_object(rev: &mut Revision, pdf: &PdfDocument, img: &Image) -> ObjectId {
    let key = img.id();
    if let Some(id) = existing_image(pdf, img, &key) {
        return id;
    }
    let mut dict = image_dict(img.width, img.height, "DeviceRGB");
    if let Some(alpha) = &img.alpha {
        let sm = image_dict(img.width, img.height, "DeviceGray");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn logo() -> Image {
        Image {
            width: 2,
            height: 1,
            rgb: vec![255, 0, 0, 0, 0, 255].into(),
            alpha: None,
        }
    }

    /// A document holding one image stream with our id, `data` as its pixels.
    fn pdf_with(
        img: &Image,
        data: Vec<u8>,
        extra: Option<(&str, Object)>,
    ) -> (PdfDocument, ObjectId) {
        let mut doc = lopdf::Document::with_version("1.7");
        let mut dict = image_dict(img.width, img.height, "DeviceRGB");
        dict.set(
            IMAGE_ID_KEY,
            Object::String(img.id().into_bytes(), StringFormat::Literal),
        );
        if let Some((k, v)) = extra {
            dict.set(k, v);
        }
        let oid = doc.add_object(Stream::new(dict, data));
        (
            PdfDocument {
                doc,
                bytes: Vec::new(),
            },
            oid,
        )
    }

    #[test]
    fn reuses_our_own_image() {
        let img = logo();
        let (pdf, oid) = pdf_with(&img, img.rgb.deflated().to_vec(), None);
        assert_eq!(existing_image(&pdf, &img, &img.id()), Some(oid));
    }

    /// The input PDF is untrusted: a planted stream with our id but other pixels or keys is not reused.
    #[test]
    fn ignores_a_planted_id() {
        let img = logo();
        let other = Image {
            rgb: vec![0, 255, 0, 0, 255, 0].into(),
            ..logo()
        };
        let (pdf, _) = pdf_with(&img, other.rgb.deflated().to_vec(), None);
        assert_eq!(existing_image(&pdf, &img, &img.id()), None);

        let decode = Object::Array(vec![
            1.into(),
            0.into(),
            1.into(),
            0.into(),
            1.into(),
            0.into(),
        ]);
        let (pdf, _) = pdf_with(&img, img.rgb.deflated().to_vec(), Some(("Decode", decode)));
        assert_eq!(existing_image(&pdf, &img, &img.id()), None);

        let (pdf, _) = pdf_with(
            &img,
            img.rgb.deflated().to_vec(),
            Some(("SMask", Object::Null)),
        );
        assert_eq!(existing_image(&pdf, &img, &img.id()), None);
    }
}
