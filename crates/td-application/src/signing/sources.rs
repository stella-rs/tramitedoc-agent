//! Signing inputs: signer selection (PFX or device certificate), logos and the PAdES audit location.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use sha2::{Digest, Sha256};
use td_domain::ports::Signer;
use td_domain::{DomainError, Result};
use td_stamp::render::Logo;
use td_x509::models::KEYCHAIN_PREFIX;
use tracing::info;

use super::{SignOptions, SigningUseCases, Storage};

/// PNGs kept decoded: the installed logos and the custom ones sent again and again.
const KEPT_PNGS: usize = 16;

/// Decodes `png` once per content: the decoded logo also keeps its resampled, compressed sizes,
/// so the same logo is not decoded, resampled and deflated on every document.
pub(super) fn decoded(png: &[u8]) -> Result<Arc<Logo>> {
    type Kept = Mutex<Vec<([u8; 32], Arc<Logo>)>>;
    static DECODED: LazyLock<Kept> = LazyLock::new(Mutex::default);
    let key: [u8; 32] = Sha256::digest(png).into();
    let mut kept = DECODED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, logo)) = kept.iter().find(|(k, _)| *k == key) {
        return Ok(logo.clone());
    }
    let logo = Arc::new(Logo::from_png(png)?);
    if kept.len() == KEPT_PNGS {
        kept.remove(0);
    }
    kept.push((key, logo.clone()));
    Ok(logo)
}

impl SigningUseCases {
    pub(super) async fn signer(
        &self,
        opts: &SignOptions,
    ) -> Result<(Box<dyn Signer>, &'static str)> {
        if let Some(pfx) = &opts.pfx_content {
            return Ok((self.pkcs12.open(pfx, &opts.pfx_password)?, "PKCS12"));
        }
        if !opts.pfx_url.is_empty() {
            let scheme = opts
                .pfx_url
                .split_once(':')
                .map(|(s, _)| s.to_ascii_lowercase())
                .unwrap_or_default();
            if scheme != "http" && scheme != "https" {
                return Err(DomainError::invalid(format!(
                    "Esquema de URL no permitido para PFX: '{scheme}'"
                )));
            }
            info!("Descargando PFX desde: {}", opts.pfx_url);
            let bytes = self.downloader.download(&opts.pfx_url).await?;
            info!("PFX descargado: {} bytes", bytes.len());
            return Ok((self.pkcs12.open(&bytes, &opts.pfx_password)?, "PKCS12"));
        }
        let signer = self
            .certificates
            .signer(&opts.certificate_id, &opts.pin)
            .await?;
        let provider = if self.config.os_name == "Windows" {
            "MSCAPI"
        } else if opts.certificate_id.starts_with(KEYCHAIN_PREFIX) {
            "macOS Keychain"
        } else {
            "PC/SC"
        };
        Ok((signer, provider))
    }

    /// `logo_path` if it exists; otherwise downloads `logo_url` (or the configured default).
    pub(super) async fn logo(&self, opts: &SignOptions) -> Option<Vec<u8>> {
        if let Some(logo) = &opts.logo_content {
            return Some(logo.clone());
        }
        // The server never reads local files on the client's behalf.
        if self.config.storage == Storage::Disk
            && !opts.logo_path.is_empty()
            && self.files.exists(Path::new(&opts.logo_path)).await
        {
            return self.files.read(Path::new(&opts.logo_path)).await.ok();
        }
        let url = if opts.logo_url.is_empty() {
            &self.config.default_logo_url
        } else {
            &opts.logo_url
        };
        if url.is_empty() {
            return None;
        }
        match self.downloader.download(url).await {
            Ok(bytes) => {
                info!("Logo descargado desde URL: {url}");
                Some(bytes)
            }
            Err(e) => {
                tracing::warn!("No se pudo descargar el logo ({e}); se firma sin logo");
                None
            }
        }
    }

    /// Installed logo: `logo-vb.png` for V°B°, `logo.png` otherwise (firma, solo_logo, recibido).
    pub(super) async fn default_logo(&self, visto_bueno: bool) -> Option<Arc<Logo>> {
        let file = if visto_bueno {
            "logo-vb.png"
        } else {
            "logo.png"
        };
        let bytes = self
            .files
            .read(&self.config.assets_dir.join(file))
            .await
            .ok()?;
        decoded(&bytes).ok()
    }

    /// PAdES "Ubicación" (FirmaONPE format): `<product> <version>, <provider>, <OS>, <user>, <ip>, <host> | <client>`.
    pub(super) fn audit_location(&self, opts: &SignOptions, provider: &str) -> String {
        let m = self.machine.machine_info();
        let product = format!("Firma {}", self.config.agent_version);
        let base = [
            product.as_str(),
            provider,
            &self.config.os_name,
            &m.username,
            &m.ip_address,
            &m.hostname,
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        let client_name = if opts.client_name.is_empty() {
            "SGD Web"
        } else {
            &opts.client_name
        };
        let client = if opts.client_version.is_empty() {
            client_name.to_string()
        } else {
            format!("{client_name} {}", opts.client_version)
                .trim()
                .to_string()
        };
        format!("{base} | {client}")
    }
}
