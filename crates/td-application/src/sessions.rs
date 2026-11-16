//! DNIe sign sessions from tramitedoc-api: only trusted APIs, the session's DNI enforced before signing, the API verifies the result.

use std::sync::Arc;

use td_domain::model::SignApproval;
use td_domain::ports::{SignConfirmer, SignSessionClient};
use td_domain::{DomainError, Result};
use tracing::info;

use crate::{SignKind, SignOptions, SigningUseCases};

/// What the browser asks the agent to sign: a session id and ticket from a trusted API, and the user's certificate.
#[derive(Debug, Clone, Default)]
pub struct SessionRequest {
    pub api_url: String,
    pub session_id: String,
    pub ticket: String,
    pub certificate_id: String,
    pub pin: String,
    /// Page asking (`Origin`); remote ones need the user's approval when a confirmer is set.
    pub origin: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SessionOutcome {
    pub session_id: String,
    pub filename: String,
    /// Status decided by the API (`signed`).
    pub status: String,
    pub pages_stamped: usize,
    /// The PDF handed to the API (for the local log).
    pub signed: Vec<u8>,
}

#[derive(Clone)]
pub struct SessionSigning {
    pub signing: SigningUseCases,
    pub client: Arc<dyn SignSessionClient>,
    /// tramitedoc-api base URLs this agent signs for (`trusted_apis` in config.json).
    pub trusted_apis: Vec<String>,
    /// Native approval naming the document and the user, after fetching the session.
    pub confirmer: Option<Arc<dyn SignConfirmer>>,
}

fn normalized(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

impl SessionSigning {
    fn check_api(&self, api_url: &str) -> Result<()> {
        if self.trusted_apis.is_empty() {
            return Err(DomainError::forbidden(
                "El agente no tiene APIs de firma de confianza (trusted_apis en config.json)",
            ));
        }
        let wanted = normalized(api_url);
        if self.trusted_apis.iter().any(|t| normalized(t) == wanted) {
            Ok(())
        } else {
            Err(DomainError::forbidden(format!(
                "La API {api_url} no está entre las de confianza del agente"
            )))
        }
    }

    pub async fn sign(&self, req: &SessionRequest) -> Result<SessionOutcome> {
        self.check_api(&req.api_url)?;
        if req.ticket.is_empty() || req.certificate_id.is_empty() {
            return Err(DomainError::invalid(
                "ticket y certificate_id son requeridos",
            ));
        }
        let api = req.api_url.trim().trim_end_matches('/');
        let doc = self.client.fetch(api, &req.session_id, &req.ticket).await?;
        if doc.expected_dni.trim().is_empty() {
            return Err(DomainError::forbidden(
                "La sesión no indica el DNI del firmante",
            ));
        }
        info!(
            "Sesión de firma {}: {} para {}",
            req.session_id, doc.filename, doc.signer_name
        );
        if let (Some(confirmer), Some(origin)) = (&self.confirmer, req.origin.as_deref()) {
            let certificate = match self.signing.certificates.details(&req.certificate_id).await {
                Ok(d) => d.subject,
                Err(_) => req.certificate_id.clone(),
            };
            let approval = SignApproval {
                origin: origin.to_string(),
                filename: format!("{} (para {})", doc.filename, doc.signer_name),
                certificate,
            };
            if !confirmer.confirm(&approval).await? {
                return Err(DomainError::forbidden("El usuario no autorizó la firma"));
            }
        }
        let opts = SignOptions {
            filename: doc.filename.clone(),
            content: Some(doc.content),
            certificate_id: req.certificate_id.clone(),
            pin: req.pin.clone(),
            motivo: doc.motivo,
            cargo: doc.cargo,
            lugar: doc.lugar,
            page_mode: doc.page_mode,
            pages: doc.pages,
            stamp_x: doc.stamp_x,
            stamp_y: doc.stamp_y,
            visto_bueno: doc.visto_bueno,
            vb_orden: doc.vb_orden,
            tsa_url: doc.tsa_url,
            logo_url: doc.logo_url,
            logo_content: doc.logo_content,
            stamp_style: doc.stamp_style,
            expected_dni: doc.expected_dni,
            ..Default::default()
        };
        let signed = self.signing.sign(SignKind::Document, &opts).await?;
        let status = self
            .client
            .complete(api, &req.session_id, &req.ticket, &signed.bytes)
            .await?;
        Ok(SessionOutcome {
            session_id: req.session_id.clone(),
            filename: signed.filename,
            status,
            pages_stamped: signed.pages_stamped,
            signed: signed.bytes,
        })
    }
}
