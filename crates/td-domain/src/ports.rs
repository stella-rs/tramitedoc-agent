//! Ports implemented by `crates/adapters/*`; async ops return [`BoxFuture`] so `Arc<dyn Port>` works on any runtime.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use crate::Result;
use crate::model::{
    CertificateDer, CertificateInfo, CleanupReport, DigestAlgorithm, JournalEntry, MachineInfo,
    SessionDocument, SignApp, SignApproval, TrustedIssuers,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// Phase 1: files, network and OS

/// Downloads http(s) resources.
pub trait Downloader: Send + Sync {
    fn download<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// Local file system; takes absolute paths already validated by the application layer (inside `documents_path`).
pub trait FileStore: Send + Sync {
    fn create_dir_all<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<()>>;
    fn write<'a>(&'a self, path: &'a Path, bytes: &'a [u8]) -> BoxFuture<'a, Result<()>>;
    fn read<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<Vec<u8>>>;
    fn exists<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool>;
    fn is_dir<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool>;
    /// Deletes files (not folders) in `dir` older than `max_age`.
    fn delete_older_than<'a>(
        &'a self,
        dir: &'a Path,
        max_age: Duration,
    ) -> BoxFuture<'a, Result<CleanupReport>>;
}

/// Opens files and folders with the OS default application.
pub trait Launcher: Send + Sync {
    fn open_file(&self, path: &Path) -> Result<()>;
    fn open_folder(&self, path: &Path) -> Result<()>;
}

/// Installed signing applications.
pub trait SignAppDetector: Send + Sync {
    fn sign_apps(&self) -> Vec<SignApp>;
}

/// Machine data.
pub trait MachineInfoProvider: Send + Sync {
    fn machine_info(&self) -> MachineInfo;
}

/// Converts office documents to PDF.
pub trait PdfConverter: Send + Sync {
    /// Converts `source` into a PDF in `output_dir` and returns its path.
    fn convert<'a>(
        &'a self,
        source: &'a Path,
        output_dir: &'a Path,
    ) -> BoxFuture<'a, Result<PathBuf>>;
}

/// Injectable current time (deterministic tests).
pub trait Clock: Send + Sync {
    /// Seconds since the Unix epoch (UTC).
    fn now_unix(&self) -> i64;
    /// Current year in local time (per-year folders).
    fn current_year(&self) -> i32;
}

/// Cryptographically secure random bytes (API keys).
pub trait SecureRandom: Send + Sync {
    fn fill(&self, buf: &mut [u8]) -> Result<()>;
}

// Phase 2: certificates and digest signing

/// Signs a digest (key never leaves the device): RSA gives PKCS#1 v1.5 over `DigestInfo`, ECDSA DER `{ r, s }`.
pub trait Signer: Send + Sync {
    /// Signer certificate first, then its chain if known (without the root).
    fn certificate_chain(&self) -> &[CertificateDer];

    fn sign_digest<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        digest: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// A source of certificates with private keys: DNIe, Windows store, macOS Keychain.
pub trait CertificateStore: Send + Sync {
    /// Name for logs.
    fn name(&self) -> &'static str;

    /// Whether to keep going with other sources on failure (DNIe is optional: "no reader" is normal).
    fn best_effort(&self) -> bool {
        false
    }

    /// Signing certificates filtered by this source's rules; `can` filters by DNI where 1.x did.
    fn list<'a>(&'a self, can: &'a str) -> BoxFuture<'a, Result<Vec<CertificateInfo>>>;

    /// Certificate by id; `Ok(None)` means this source doesn't know the id.
    fn find<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<CertificateDer>>>;

    /// `Signer` for the id; `Ok(None)` means this source doesn't know the id.
    fn signer<'a>(
        &'a self,
        id: &'a str,
        pin: &'a str,
    ) -> BoxFuture<'a, Result<Option<Box<dyn Signer>>>>;
}

/// Accredited issuers (INDECOPI TSL); never fails, returns an empty set when the TSL is unavailable (fail-open).
pub trait TrustList: Send + Sync {
    fn trusted_issuers(&self) -> BoxFuture<'_, std::sync::Arc<TrustedIssuers>>;
}

// Phase 3: timestamping

/// Gets an RFC 3161 timestamp token for `message_imprint`.
pub trait Timestamper: Send + Sync {
    fn timestamp<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        message_imprint: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// Opens a PKCS#12 (`.pfx`) as a `Signer` (implemented by `td-pkcs12`).
pub trait Pkcs12Opener: Send + Sync {
    fn open(&self, data: &[u8], password: &str) -> Result<Box<dyn Signer>>;
}

/// Creates a `Timestamper` for a TSA URL.
pub trait TimestamperFactory: Send + Sync {
    fn for_url(&self, url: &str) -> Result<Box<dyn Timestamper>>;
}

// Phase 4: revocation and validation

/// Network access for chains and revocation (AIA, CRL, OCSP).
pub trait RevocationSource: Send + Sync {
    /// GET of a certificate (AIA `caIssuers`) or a CRL.
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Vec<u8>>>;
    /// POST of an OCSP request (`application/ocsp-request`).
    fn ocsp<'a>(&'a self, url: &'a str, request: &'a [u8]) -> BoxFuture<'a, Result<Vec<u8>>>;
}

/// tramitedoc-api sign sessions, authenticated with the session's one-time ticket.
pub trait SignSessionClient: Send + Sync {
    fn fetch<'a>(
        &'a self,
        api_url: &'a str,
        session_id: &'a str,
        ticket: &'a str,
    ) -> BoxFuture<'a, Result<SessionDocument>>;
    /// Hands in the signed PDF; returns the session status the API decided (`signed`).
    fn complete<'a>(
        &'a self,
        api_url: &'a str,
        session_id: &'a str,
        ticket: &'a str,
        signed: &'a [u8],
    ) -> BoxFuture<'a, Result<String>>;
}

/// Asks the user, outside the browser, to approve a web page's signature; false = rejected or no answer.
pub trait SignConfirmer: Send + Sync {
    fn confirm<'a>(&'a self, approval: &'a SignApproval) -> BoxFuture<'a, Result<bool>>;
}

/// Web pages (origins) the user lets use the agent.
pub trait SitePermissions: Send + Sync {
    fn is_allowed<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>>;
    /// Asks the user outside the browser; false = rejected or no answer.
    fn ask<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>>;
    /// Remembers the permission.
    fn allow<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<()>>;
}

/// Append-only local record of every signature attempt.
pub trait SignatureJournal: Send + Sync {
    fn record(&self, entry: JournalEntry) -> BoxFuture<'_, Result<()>>;
}
