//! Web pages signing: the user's approval in a native dialog (remote origins only) and the local signature log.

use sha2::{Digest, Sha256};
use td_domain::model::{JournalEntry, SignApproval};
use td_domain::{DomainError, Result};
use tracing::warn;

use super::Dispatcher;
use crate::server::is_local_origin;

/// Remote page asking: needs approval when a confirmer is configured.
fn remote(origin: Option<&str>) -> Option<&str> {
    origin.filter(|o| !is_local_origin(o))
}

impl Dispatcher {
    /// The certificate as the user knows it: its subject, or where the `.pfx` comes from.
    pub(super) async fn certificate_label(&self, certificate_id: &str, pfx_url: &str) -> String {
        if !certificate_id.is_empty() {
            return match self.certs.details(certificate_id).await {
                Ok(d) => d.subject,
                Err(_) => certificate_id.to_string(),
            };
        }
        let host = pfx_url
            .split("://")
            .nth(1)
            .and_then(|r| r.split('/').next());
        format!("archivo .pfx de {}", host.unwrap_or("origen desconocido"))
    }

    /// Asks the user (native dialog) when a remote page signs; a "no" or no answer refuses.
    pub(super) async fn approve(
        &self,
        origin: Option<&str>,
        filename: &str,
        certificate: String,
    ) -> Result<()> {
        let (Some(confirmer), Some(origin)) = (&self.confirmer, remote(origin)) else {
            return Ok(());
        };
        let approval = SignApproval {
            origin: origin.to_string(),
            filename: filename.to_string(),
            certificate,
        };
        if confirmer.confirm(&approval).await? {
            Ok(())
        } else {
            Err(DomainError::forbidden("El usuario no autorizó la firma"))
        }
    }

    /// Records the attempt; a journal failure is only logged.
    pub(super) async fn journal(
        &self,
        origin: Option<&str>,
        action: &str,
        filename: &str,
        outcome: std::result::Result<(&[u8], usize), &DomainError>,
    ) {
        let Some(journal) = &self.journal else { return };
        let mut e = JournalEntry {
            time: jiff::Timestamp::now().as_second(),
            origin: origin.unwrap_or_default().to_string(),
            action: action.to_string(),
            filename: filename.to_string(),
            ..Default::default()
        };
        match outcome {
            Ok((bytes, pages)) => {
                e.success = true;
                e.pages = pages;
                e.sha256 = Sha256::digest(bytes)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                if let Some(s) = td_application::signatures::list(bytes)
                    .ok()
                    .and_then(|l| l.into_iter().last())
                {
                    (e.cert_subject, e.cert_serial, e.dni) = (s.subject, s.serial, s.dni);
                }
            }
            Err(err) => e.error = err.to_string(),
        }
        if let Err(err) = journal.record(e).await {
            warn!("No se pudo escribir el registro de firmas: {err}");
        }
    }
}
