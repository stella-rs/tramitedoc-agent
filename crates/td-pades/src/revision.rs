//! Writes an incremental revision: new or modified objects, classic xref table with `/Prev`, and trailer.

use std::collections::BTreeMap;

use lopdf::{Dictionary, Object, ObjectId, StringFormat};
use sha2::{Digest, Sha256};

use crate::document::PdfDocument;
use crate::objects;

/// Object of a revision: as written to the file and as the next revision reads it.
struct Entry {
    body: Vec<u8>,
    object: Object,
}

pub struct Revision {
    objects: BTreeMap<ObjectId, Entry>,
    next_id: u32,
}

impl Revision {
    pub fn new(pdf: &PdfDocument) -> Self {
        Self {
            objects: BTreeMap::new(),
            next_id: pdf.doc.max_id + 1,
        }
    }

    pub fn alloc(&mut self) -> ObjectId {
        let id = (self.next_id, 0);
        self.next_id += 1;
        id
    }

    pub fn put(&mut self, id: ObjectId, object: Object) {
        let mut body = Vec::new();
        objects::write(&object, &mut body);
        self.objects.insert(id, Entry { body, object });
    }

    /// `body` written by hand (known inner offsets); `object` is the same content for later reads.
    pub fn put_raw(&mut self, id: ObjectId, body: Vec<u8>, object: Object) {
        self.objects.insert(id, Entry { body, object });
    }
}

/// Appends `rev` to `pdf`, bytes and parsed objects alike, so the next revision needs no new parse.
/// `file_hash` has already hashed `pdf.bytes`; with `id_seed` it derives the second `/ID`.
/// Returns the body offset of each object (after `N G obj\n`).
pub fn append(
    pdf: &mut PdfDocument,
    rev: Revision,
    file_hash: Sha256,
    id_seed: &[u8],
) -> BTreeMap<ObjectId, usize> {
    let new_id = file_hash.chain_update(id_seed).finalize()[..16].to_vec();
    let out = &mut pdf.bytes;
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();
    let mut body_offsets = BTreeMap::new();
    for (&(id, generation), Entry { body, .. }) in &rev.objects {
        offsets.insert(id, (out.len(), generation));
        out.extend_from_slice(format!("{id} {generation} obj\n").as_bytes());
        body_offsets.insert((id, generation), out.len());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_at = out.len();
    out.extend_from_slice(b"xref\n");
    let ids: Vec<u32> = offsets.keys().copied().collect();
    let mut i = 0;
    while i < ids.len() {
        let mut j = i;
        while j + 1 < ids.len() && ids[j + 1] == ids[j] + 1 {
            j += 1;
        }
        out.extend_from_slice(format!("{} {}\n", ids[i], j - i + 1).as_bytes());
        for id in &ids[i..=j] {
            let (off, generation) = offsets[id];
            out.extend_from_slice(format!("{off:010} {generation:05} n \n").as_bytes());
        }
        i = j + 1;
    }

    let mut trailer = Dictionary::new();
    trailer.set("Size", Object::Integer(rev.next_id as i64));
    if let Ok(root) = pdf.doc.trailer.get(b"Root") {
        trailer.set("Root", root.clone());
    }
    if let Ok(info) = pdf.doc.trailer.get(b"Info") {
        trailer.set("Info", info.clone());
    }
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
    objects::dict(&trailer, out);
    out.extend_from_slice(format!("\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());

    // What parsing the new file would give.
    pdf.doc
        .objects
        .extend(rev.objects.into_iter().map(|(id, e)| (id, e.object)));
    pdf.doc.max_id = rev.next_id - 1;
    pdf.doc.xref_start = xref_at;
    pdf.doc.trailer = trailer;
    body_offsets
}
