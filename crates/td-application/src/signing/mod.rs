//! Signing (phase 3), as 1.x `pdf_signer.py`: one PAdES revision per page, same box computed on the original.

use std::path::PathBuf;
use std::sync::Arc;

use td_domain::ports::{
    Clock, Downloader, FileStore, MachineInfoProvider, Pkcs12Opener, TimestamperFactory,
};

use crate::CertificateUseCases;

mod pipeline;
mod sources;

/// Peru has no DST: fixed UTC-5 (as in 1.x).
const PERU_OFFSET_MINUTES: i32 = -300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind {
    /// `sign_document`: standard, V°B° or numbering depending on the options.
    Document,
    /// `sign_membrete_document`: letterhead band on page 1.
    Membrete,
}

#[derive(Debug, Clone)]
pub enum SignerSource {
    /// Machine certificate (DNIe, Keychain, MY store).
    Certificate { id: String, pin: String },
    /// Remote `.pfx`.
    Pkcs12Url { url: String, password: String },
}

#[derive(Debug, Clone, Default)]
pub struct SignOptions {
    pub url: String,
    /// Desktop flow: the file is already on disk and the output is written next to it.
    pub local_path: String,
    pub filename: String,
    pub certificate_id: String,
    pub pin: String,
    pub pfx_url: String,
    pub pfx_password: String,
    pub cargo: String,
    pub ruc: String,
    pub motivo: String,
    pub lugar: String,
    pub logo_url: String,
    pub logo_path: String,
    pub stamp_x: f64,
    pub stamp_y: f64,
    pub visto_bueno: bool,
    pub vb_orden: u32,
    /// `""` (legacy, follows `visto_bueno`), `firma`, `visto_bueno`, `solo_logo` or `recibido`; ignored by the membrete and the counter.
    pub stamp_style: String,
    /// `firma` stamp: «| Firma Digital» drawn after the logo.
    pub logo_label: bool,
    pub page_mode: String,
    pub pages: Vec<i64>,
    pub lugar_y_fecha: String,
    pub nombre_doc: String,
    pub membrete_solo: bool,
    pub tsa_url: String,
    pub client_name: String,
    pub client_version: String,
    /// PDF content (gRPC, server): takes precedence over `url` and `local_path`.
    pub content: Option<Vec<u8>>,
    /// `.pfx` content: takes precedence over `pfx_url`.
    pub pfx_content: Option<Vec<u8>>,
    /// Logo PNG: takes precedence over `logo_path` and `logo_url`.
    pub logo_content: Option<Vec<u8>>,
    /// When set, the signer certificate must carry this DNI (checked before signing).
    pub expected_dni: String,
}

/// Where documents live.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Storage {
    /// Desktop agent: input and output in `documents_path` (or next to `local_path`).
    #[default]
    Disk,
    /// Server: everything in memory; local paths (`local_path`, `logo_path`) are rejected.
    Memory,
}

#[derive(Debug, Clone)]
pub struct SignedDocument {
    /// Empty with [`Storage::Memory`].
    pub path: PathBuf,
    pub filename: String,
    pub bytes: Vec<u8>,
    pub pages_stamped: usize,
    /// Signature fields created (one per page).
    pub field_names: Vec<String>,
    /// A timestamp was added (PAdES-B-T).
    pub timestamped: bool,
    /// Complete validation info was embedded (PAdES-B-LT).
    pub ltv: bool,
}

#[derive(Debug, Clone)]
pub struct SigningConfig {
    pub documents_path: PathBuf,
    /// Folder of installed logos (`logo.png`, `logo-vb.png`).
    pub assets_dir: PathBuf,
    pub agent_version: String,
    /// "Windows" | "macOS" | "Linux" (for the audit "Ubicación").
    pub os_name: String,
    pub contact_info: String,
    pub default_logo_url: String,
    pub default_tsa_url: String,
    pub storage: Storage,
}

#[derive(Clone)]
pub struct SigningUseCases {
    pub files: Arc<dyn FileStore>,
    pub downloader: Arc<dyn Downloader>,
    pub certificates: CertificateUseCases,
    pub pkcs12: Arc<dyn Pkcs12Opener>,
    pub timestampers: Arc<dyn TimestamperFactory>,
    pub machine: Arc<dyn MachineInfoProvider>,
    pub clock: Arc<dyn Clock>,
    pub config: SigningConfig,
    /// For PAdES-B-LT: chains and revocation; `None` means no LTV is added.
    pub ltv: Option<crate::ValidationUseCases>,
}

/// `resolve_pages` (`stamper/pages.py`), 1-based pages.
pub fn resolve_pages(mode: &str, pages: &[i64], total: usize) -> Vec<usize> {
    let total_i = total as i64;
    match mode {
        "first" => vec![1],
        "last" => vec![total],
        "odd" => (1..=total).step_by(2).collect(),
        "even" => (2..=total).step_by(2).collect(),
        "list" => pages
            .iter()
            .filter(|p| (1..=total_i).contains(*p))
            .map(|p| *p as usize)
            .collect(),
        _ => (1..=total).collect(),
    }
}

/// `_next_sig_name`: first free `{prefix}N`.
fn next_name(prefix: &str, used: &[String]) -> String {
    (1..)
        .map(|n| format!("{prefix}{n}"))
        .find(|n| !used.contains(n))
        .expect("hay nombres libres")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_by_mode() {
        let pages = |mode: &str, total| resolve_pages(mode, &[], total);
        assert_eq!(pages("all", 3), [1, 2, 3]);
        assert_eq!(pages("first", 3), [1]);
        assert_eq!(pages("last", 3), [3]);
        assert_eq!(pages("odd", 5), [1, 3, 5]);
        assert_eq!(pages("even", 5), [2, 4]);
        assert!(pages("even", 1).is_empty());
        assert_eq!(pages("desconocido", 2), [1, 2]);
    }

    /// The list comes from the web page: numbers outside the document are dropped, never signed.
    #[test]
    fn listed_pages_stay_inside_the_document() {
        let listed = [2, 0, -1, 9, 3, i64::MAX, i64::MIN];
        assert_eq!(resolve_pages("list", &listed, 3), [2, 3]);
        assert!(resolve_pages("list", &[], 3).is_empty());
    }

    #[test]
    fn field_names_never_repeat() {
        let used = ["FirmaDigital1", "FirmaDigital3", "VistoDigital1"].map(String::from);
        assert_eq!(next_name("FirmaDigital", &used), "FirmaDigital2");
        assert_eq!(next_name("NumeracionDigital", &used), "NumeracionDigital1");
    }
}
