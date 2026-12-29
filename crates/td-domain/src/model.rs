//! Domain entities.

use std::path::PathBuf;

/// Digest algorithm used when signing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestAlgorithm {
    Sha256,
    Sha384,
    Sha512,
}

impl DigestAlgorithm {
    /// Digest length in bytes.
    pub fn output_len(self) -> usize {
        match self {
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    /// DER `DigestInfo` prefix (PKCS#1 v1.5) for this algorithm.
    pub fn digest_info_prefix(self) -> &'static [u8] {
        match self {
            Self::Sha256 => &[
                0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x01, 0x05, 0x00, 0x04, 0x20,
            ],
            Self::Sha384 => &[
                0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x02, 0x05, 0x00, 0x04, 0x30,
            ],
            Self::Sha512 => &[
                0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x03, 0x05, 0x00, 0x04, 0x40,
            ],
        }
    }

    /// Full `DigestInfo`: prefix + digest.
    pub fn digest_info(self, digest: &[u8]) -> Vec<u8> {
        [self.digest_info_prefix(), digest].concat()
    }
}

/// DER X.509 certificate, as returned by a store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDer(pub Vec<u8>);

/// Agent data for `health_check` / `SystemService.GetInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInfo {
    pub version: String,
    /// "windows" | "darwin" | "linux" (same values as Python `platform.system().lower()`).
    pub platform: String,
    pub documents_path: PathBuf,
}

/// Machine information for `get_machine_info`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MachineInfo {
    pub hostname: String,
    pub username: String,
    pub ip_address: String,
    pub mac_address: String,
    pub platform: String,
    pub platform_release: String,
    pub platform_version: String,
    pub architecture: String,
    pub agent_version: String,
    pub websocket_port: u16,
}

/// Installed signing application (ReFirma, Firma Perú, Firma ONPE).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignApp {
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: String,
    pub is_default: bool,
}

/// File saved under `documents_path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedFile {
    pub path: PathBuf,
    pub filename: String,
}

/// File read, with its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileContent {
    pub filename: String,
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

/// Result of converting to PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedPdf {
    pub file: FileContent,
    /// Conversion failed and an existing PDF with the same name was returned.
    pub used_existing_pdf: bool,
}

/// Result of the TEMP cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CleanupReport {
    pub deleted_files: usize,
    pub deleted_bytes: u64,
}

// Phase 2: certificates

/// Signing certificate available on the machine, as returned by `list_certificates`; dates are Unix seconds (UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateInfo {
    pub id: String,
    /// RFC 4514 in the same format as Python `cryptography` (reversed order).
    pub subject: String,
    pub issuer: String,
    /// Serial number in hex, without leading zeros.
    pub serial_number: String,
    pub not_before: i64,
    pub not_after: i64,
    pub common_name: String,
    pub is_valid: bool,
    /// Origin: `dnie-v2-native`, `macos-keychain`, `windows-capi-my-store`, ...
    pub source: String,
    pub dni: String,
    pub der: CertificateDer,
}

/// Technical details of a certificate (`certificate_details`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDetails {
    pub subject: String,
    pub issuer: String,
    /// Serial number in decimal.
    pub serial_number: String,
    pub not_before: i64,
    pub not_after: i64,
    /// Hash of the certificate signature algorithm ("sha256", ...) or "unknown".
    pub signature_hash: String,
}

/// INDECOPI-accredited issuers (TSL) at the three 1.x matching levels; empty means TSL unavailable (fail-open).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedIssuers {
    /// DER of each CA's subject `Name`.
    pub subject_ders: std::collections::HashSet<Vec<u8>>,
    /// Lowercase RFC 4514.
    pub subject_strings: std::collections::HashSet<String>,
    /// Lowercase `O=` values (older CAs from the same provider).
    pub organizations: std::collections::HashSet<String>,
    /// DER certificates of the TSL CAs: trust roots for validation.
    pub certificates: Vec<Vec<u8>>,
}

impl TrustedIssuers {
    pub fn is_empty(&self) -> bool {
        self.subject_ders.is_empty()
            && self.subject_strings.is_empty()
            && self.organizations.is_empty()
    }
}

/// A DNIe sign session prepared by tramitedoc-api: the document, its options and whose DNI must sign it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionDocument {
    pub session_id: String,
    pub filename: String,
    pub expected_dni: String,
    pub signer_name: String,
    pub content: Vec<u8>,
    pub visto_bueno: bool,
    pub motivo: String,
    pub cargo: String,
    pub lugar: String,
    pub page_mode: String,
    pub pages: Vec<i64>,
    pub stamp_x: f64,
    pub stamp_y: f64,
    pub vb_orden: u32,
    pub tsa_url: String,
    pub logo_url: String,
    /// Stamp look (`SignOptions::stamp_style`).
    pub stamp_style: String,
    /// «| Firma Digital» after the logo of a `firma` stamp.
    pub logo_label: bool,
    /// Logo PNG sent inline by the API (`logo_png_base64`); takes precedence over `logo_url`.
    pub logo_content: Option<Vec<u8>>,
    /// Protocol 2: a letterhead signature (`kind: "membrete"`) instead of a stamp.
    pub membrete: bool,
    pub lugar_y_fecha: String,
    pub nombre_doc: String,
    /// Protocol 2: several stamp positions, signed one after another; empty = the single position above.
    pub placements: Vec<SessionPlacement>,
}

/// One stamp position of a session with several (protocol 2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionPlacement {
    pub page_mode: String,
    pub pages: Vec<i64>,
    pub stamp_x: f64,
    pub stamp_y: f64,
}

/// Sign-session protocol this agent speaks (`X-Tramitedoc-Session-Protocol`): 2 adds the letterhead
/// and several positions; tramitedoc-api refuses those sessions to agents that do not declare it.
pub const SESSION_PROTOCOL: u32 = 2;

/// What the user is asked to approve before a web page signs with their certificate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignApproval {
    /// Web page asking (`Origin`).
    pub origin: String,
    pub filename: String,
    /// Certificate as the user knows it (name or subject).
    pub certificate: String,
}

/// One line of the agent's local signature log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalEntry {
    /// Unix seconds.
    pub time: i64,
    /// `Origin` of the page (empty for local apps without one).
    pub origin: String,
    pub action: String,
    pub filename: String,
    pub success: bool,
    pub error: String,
    pub cert_subject: String,
    pub cert_serial: String,
    pub dni: String,
    pub pages: usize,
    /// Hex SHA-256 of the signed PDF.
    pub sha256: String,
}
