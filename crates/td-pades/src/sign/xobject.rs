//! Form XObject for the signature appearance, with its fonts and images.

use std::io::Write;

use lopdf::{Dictionary, Object, ObjectId, Stream};

use crate::appearance::{Appearance, Image};
use crate::revision::Revision;

pub(super) fn name(n: &str) -> Object {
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

pub(super) fn appearance_object(rev: &mut Revision, ap: &Appearance) -> ObjectId {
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
