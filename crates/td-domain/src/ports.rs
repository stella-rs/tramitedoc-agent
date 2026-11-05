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
    CertificateDer, CertificateInfo, CleanupReport, DigestAlgorithm, MachineInfo, SignApp,
    TrustedIssuers,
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

/// Bytes aleatorios criptográficamente seguros (API keys).
pub trait SecureRandom: Send + Sync {
    fn fill(&self, buf: &mut [u8]) -> Result<()>;
}

// ---------------------------------------------------------------------------
// Fase 2: certificados y firma de digests
// ---------------------------------------------------------------------------

/// Firma un **digest**. La clave privada nunca sale del dispositivo (DNIe,
/// token, almacén del SO): el motor PAdES calcula el hash de los atributos
/// firmados y delega solo la operación de firma.
///
/// Resultado: RSA → firma PKCS#1 v1.5 (con `DigestInfo` para `algorithm`);
/// ECDSA → firma en DER (`SEQUENCE { r, s }`), lista para CMS.
pub trait Signer: Send + Sync {
    /// Certificado del firmante primero y, si se conoce, su cadena (sin la raíz).
    fn certificate_chain(&self) -> &[CertificateDer];

    fn sign_digest<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        digest: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// Un origen de certificados con clave privada: DNIe, almacén de Windows,
/// Keychain de macOS.
pub trait CertificateStore: Send + Sync {
    /// Nombre para los logs.
    fn name(&self) -> &'static str;

    /// Si falla, ¿se sigue con los demás orígenes? (el DNIe es opcional:
    /// "no hay lector" es un caso normal).
    fn best_effort(&self) -> bool {
        false
    }

    /// Certificados de firma, ya filtrados según las reglas de este origen.
    /// `can` filtra por DNI donde la versión 1.x lo hacía.
    fn list<'a>(&'a self, can: &'a str) -> BoxFuture<'a, Result<Vec<CertificateInfo>>>;

    /// Certificado por id. `Ok(None)` = este origen no reconoce el id.
    fn find<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<CertificateDer>>>;

    /// `Signer` para el id. `Ok(None)` = este origen no reconoce el id.
    fn signer<'a>(
        &'a self,
        id: &'a str,
        pin: &'a str,
    ) -> BoxFuture<'a, Result<Option<Box<dyn Signer>>>>;
}

/// Emisores acreditados (TSL de INDECOPI). Nunca falla: si la TSL no está
/// disponible devuelve un conjunto vacío (fail-open).
pub trait TrustList: Send + Sync {
    fn trusted_issuers(&self) -> BoxFuture<'_, std::sync::Arc<TrustedIssuers>>;
}

// ---------------------------------------------------------------------------
// Fase 3: sello de tiempo
// ---------------------------------------------------------------------------

/// Obtiene un token de sello de tiempo RFC 3161 para `message_imprint`.
pub trait Timestamper: Send + Sync {
    fn timestamp<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        message_imprint: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// Abre un PKCS#12 (`.pfx`) como `Signer` (lo implementa `td-pkcs12`).
pub trait Pkcs12Opener: Send + Sync {
    fn open(&self, data: &[u8], password: &str) -> Result<Box<dyn Signer>>;
}

/// Crea un `Timestamper` para la URL de una TSA.
pub trait TimestamperFactory: Send + Sync {
    fn for_url(&self, url: &str) -> Result<Box<dyn Timestamper>>;
}

// ---------------------------------------------------------------------------
// Fase 4: revocación y validación
// ---------------------------------------------------------------------------

/// Acceso de red para cadenas y revocación (AIA, CRL, OCSP).
pub trait RevocationSource: Send + Sync {
    /// GET de un certificado (AIA `caIssuers`) o de una CRL.
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Vec<u8>>>;
    /// POST de una solicitud OCSP (`application/ocsp-request`).
    fn ocsp<'a>(&'a self, url: &'a str, request: &'a [u8]) -> BoxFuture<'a, Result<Vec<u8>>>;
}
