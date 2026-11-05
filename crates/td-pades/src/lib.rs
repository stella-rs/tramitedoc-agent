//! Motor PAdES sin I/O: lee el PDF, agrega una revisión incremental con el
//! campo de firma y su apariencia, y arma el CMS. La firma criptográfica y el
//! sello de tiempo llegan por los puertos `Signer` y `Timestamper`.
//!
//! Referencia de comportamiento: `testdata/golden/` (firmado por pyHanko).

pub mod appearance;
pub mod cms;
pub mod der;
pub mod document;
pub mod objects;
pub mod sign;

pub use appearance::{Appearance, Image, StandardFont};
pub use document::{PageGeometry, PdfDocument, SignatureField};
pub use sign::{SignatureSpec, SigningTime, sign_pdf};
