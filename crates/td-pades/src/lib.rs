//! Motor PAdES (fases 3–4): actualización incremental, campo de firma,
//! `ByteRange`, `SignedData` CMS, sello de tiempo y diccionario DSS.
//!
//! Regla: sin red ni disco. Recibe bytes y puertos (`Signer`, `Timestamper`).
//! Referencia de comportamiento: `testdata/golden/`.
