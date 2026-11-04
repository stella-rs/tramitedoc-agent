//! Entidades del dominio. Se completan en las fases 1–4.

/// Algoritmo de digest usado al firmar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestAlgorithm {
    Sha256,
    Sha384,
    Sha512,
}

/// Referencia opaca a un certificado del equipo (almacén del SO, DNIe, PKCS#11).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CertificateId(pub String);

/// Certificado X.509 en DER, tal como lo entrega un almacén.
#[derive(Debug, Clone)]
pub struct CertificateDer(pub Vec<u8>);
