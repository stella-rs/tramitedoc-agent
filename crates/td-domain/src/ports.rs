//! Puertos: lo que el dominio necesita del mundo exterior.
//!
//! Los adaptadores (`crates/adapters/*`) los implementan. Son `async` sin atarse
//! a un runtime concreto.

use crate::Result;
use crate::model::{CertificateDer, CertificateId, DigestAlgorithm};

/// Firma un **digest**. La clave privada nunca sale del dispositivo (DNIe,
/// token, almacén del SO): el motor PAdES calcula el hash de los atributos
/// firmados y delega solo la operación de firma.
pub trait Signer: Send + Sync {
    /// Certificado del firmante y, si se conoce, su cadena (sin la raíz).
    fn certificate_chain(&self) -> &[CertificateDer];

    /// Devuelve la firma (PKCS#1 v1.5 o ECDSA según la clave) sobre `digest`.
    fn sign_digest(
        &self,
        algorithm: DigestAlgorithm,
        digest: &[u8],
    ) -> impl std::future::Future<Output = Result<Vec<u8>>> + Send;
}

/// Enumera certificados con clave privada utilizable y construye `Signer`s.
pub trait CertificateStore: Send + Sync {
    type Signer: Signer;

    fn list(
        &self,
        can: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<CertificateDer>>> + Send;

    fn signer(
        &self,
        id: &CertificateId,
        pin: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Self::Signer>> + Send;
}

/// Obtiene un token de sello de tiempo RFC 3161 para `message_imprint`.
pub trait Timestamper: Send + Sync {
    fn timestamp(
        &self,
        algorithm: DigestAlgorithm,
        message_imprint: &[u8],
    ) -> impl std::future::Future<Output = Result<Vec<u8>>> + Send;
}

/// Hora actual inyectable (pruebas deterministas).
pub trait Clock: Send + Sync {
    /// Segundos desde la época Unix (UTC).
    fn now_unix(&self) -> i64;
}
