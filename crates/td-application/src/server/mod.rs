//! Server mode (phase 5) per 1.x REST API, but new keys honour `check_domains`/`expires_at` and all stays in memory.

use std::sync::Arc;

use td_domain::ports::{Clock, Downloader, Pkcs12Opener, SecureRandom};
use td_domain::server::{AdminAuthenticator, ApiKeyRepository, AuditLog, Micros};

use crate::{SigningUseCases, ValidationUseCases};

mod admin;
mod client;
mod keys;
pub mod memory;

pub use keys::{INVALID_KEY, KEY_PREFIX, check_key_id, generate_key, hash_key, url_host};

/// Source of a document on the server.
#[derive(Debug, Clone)]
pub enum Document {
    Url(String),
    Content(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificateStatus {
    NotYetValid,
    Valid,
    Expired,
}

impl CertificateStatus {
    /// `status` value in the REST API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotYetValid => "no_iniciado",
            Self::Valid => "vigente",
            Self::Expired => "vencido",
        }
    }
}

/// `certificate-details` of a `.pfx`: validity by date only, no chain or revocation.
#[derive(Debug, Clone)]
pub struct PfxDetails {
    pub subject: String,
    pub issuer: String,
    pub serial_number: String,
    pub not_before: i64,
    pub not_after: i64,
    pub is_ca: bool,
    pub status: CertificateStatus,
    /// Seconds since the epoch.
    pub checked_at: i64,
}

#[derive(Clone)]
pub struct ServerUseCases {
    pub keys: Arc<dyn ApiKeyRepository>,
    pub audit: Arc<dyn AuditLog>,
    pub admins: Arc<dyn AdminAuthenticator>,
    /// Configured with [`Storage::Memory`](crate::Storage::Memory).
    pub signing: SigningUseCases,
    pub validation: ValidationUseCases,
    pub downloader: Arc<dyn Downloader>,
    pub pkcs12: Arc<dyn Pkcs12Opener>,
    pub clock: Arc<dyn Clock>,
    /// API key generator.
    pub random: Arc<dyn SecureRandom>,
}

impl ServerUseCases {
    fn now_micros(&self) -> Micros {
        self.clock.now_unix() * 1_000_000
    }
}

#[cfg(test)]
mod tests;
