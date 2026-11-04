//! Puertos: lo que el dominio necesita del mundo exterior.
//!
//! Los adaptadores (`crates/adapters/*`) los implementan. Las operaciones
//! asíncronas devuelven [`BoxFuture`] para que los puertos se puedan usar como
//! `Arc<dyn Puerto>` sin atarse a un runtime concreto.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use crate::Result;
use crate::model::{
    CertificateDer, CertificateId, CleanupReport, DigestAlgorithm, MachineInfo, SignApp,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// ---------------------------------------------------------------------------
// Fase 1: archivos, red y sistema operativo
// ---------------------------------------------------------------------------

/// Descarga recursos http(s).
pub trait Downloader: Send + Sync {
    fn download<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// Sistema de archivos local. Recibe rutas absolutas ya validadas por la
/// capa de aplicación (que garantiza que están dentro de `documents_path`).
pub trait FileStore: Send + Sync {
    fn create_dir_all<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<()>>;
    fn write<'a>(&'a self, path: &'a Path, bytes: &'a [u8]) -> BoxFuture<'a, Result<()>>;
    fn read<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<Vec<u8>>>;
    fn exists<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool>;
    fn is_dir<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool>;
    /// Borra los archivos (no carpetas) de `dir` más antiguos que `max_age`.
    fn delete_older_than<'a>(
        &'a self,
        dir: &'a Path,
        max_age: Duration,
    ) -> BoxFuture<'a, Result<CleanupReport>>;
}

/// Abre archivos y carpetas con la aplicación predeterminada del SO.
pub trait Launcher: Send + Sync {
    fn open_file(&self, path: &Path) -> Result<()>;
    fn open_folder(&self, path: &Path) -> Result<()>;
}

/// Aplicaciones de firma instaladas.
pub trait SignAppDetector: Send + Sync {
    fn sign_apps(&self) -> Vec<SignApp>;
}

/// Datos del equipo.
pub trait MachineInfoProvider: Send + Sync {
    fn machine_info(&self) -> MachineInfo;
}

/// Convierte documentos de ofimática a PDF.
pub trait PdfConverter: Send + Sync {
    /// Convierte `source` y deja el PDF en `output_dir`; devuelve su ruta.
    fn convert<'a>(
        &'a self,
        source: &'a Path,
        output_dir: &'a Path,
    ) -> BoxFuture<'a, Result<PathBuf>>;
}

/// Hora actual inyectable (pruebas deterministas).
pub trait Clock: Send + Sync {
    /// Segundos desde la época Unix (UTC).
    fn now_unix(&self) -> i64;
    /// Año actual en hora local (carpetas por año).
    fn current_year(&self) -> i32;
}

// ---------------------------------------------------------------------------
// Fases 2–3: certificados y firma
// ---------------------------------------------------------------------------

/// Firma un **digest**. La clave privada nunca sale del dispositivo (DNIe,
/// token, almacén del SO): el motor PAdES calcula el hash de los atributos
/// firmados y delega solo la operación de firma.
pub trait Signer: Send + Sync {
    /// Certificado del firmante y, si se conoce, su cadena (sin la raíz).
    fn certificate_chain(&self) -> &[CertificateDer];

    /// Devuelve la firma (PKCS#1 v1.5 o ECDSA según la clave) sobre `digest`.
    fn sign_digest<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        digest: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// Enumera certificados con clave privada utilizable y construye `Signer`s.
pub trait CertificateStore: Send + Sync {
    fn list<'a>(&'a self, can: Option<&'a str>) -> BoxFuture<'a, Result<Vec<CertificateDer>>>;

    fn signer<'a>(
        &'a self,
        id: &'a CertificateId,
        pin: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Box<dyn Signer>>>;
}

/// Obtiene un token de sello de tiempo RFC 3161 para `message_imprint`.
pub trait Timestamper: Send + Sync {
    fn timestamp<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        message_imprint: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}
