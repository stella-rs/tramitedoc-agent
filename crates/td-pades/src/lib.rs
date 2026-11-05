//! Motor PAdES sin I/O: lee el PDF, agrega una revisión incremental con el
//! campo de firma y su apariencia, y arma el CMS. La firma criptográfica y el
//! sello de tiempo llegan por los puertos `Signer` y `Timestamper`.
//!
//! Referencia de comportamiento: `testdata/golden/` (firmado por pyHanko).

pub mod appearance;
pub mod cms;
/// Codificador/lector DER (vive en `td-x509`).
pub use td_x509::der;
pub mod document;
pub mod ltv;
pub mod objects;
pub mod parse;
pub mod revision;
pub mod sign;
pub mod validate;

pub use appearance::{Appearance, Image, StandardFont};
pub use document::{PageGeometry, PdfDocument, SignatureField};
pub use sign::{SignatureSpec, SigningTime, sign_pdf};
