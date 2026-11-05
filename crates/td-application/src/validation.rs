//! Validación de documentos (fase 4).

use std::path::PathBuf;
use std::sync::Arc;

use td_domain::Result;
use td_domain::model::CertificateDer;
use td_domain::ports::{Clock, Downloader, FileStore, RevocationSource, TrustList};
use td_pades::validate::{self, Context, SignatureValidation};
use td_x509::ParsedCert;

use crate::signatures::{self, DocumentRef, SignatureListing};

/// Resultado de una firma: lo que lista `list_document_signatures` más la validación.
#[derive(Debug, Clone)]
pub struct ValidatedSignature {
    pub listing: SignatureListing,
    pub check: SignatureValidation,
}

#[derive(Clone)]
pub struct ValidationUseCases {
    pub files: Arc<dyn FileStore>,
    pub downloader: Arc<dyn Downloader>,
    /// Raíces de la TSL de INDECOPI.
    pub trust: Arc<dyn TrustList>,
    /// Raíces adicionales que configure la entidad.
    pub extra_anchors: Vec<CertificateDer>,
    /// `None` = validar solo con lo que trae el PDF.
    pub network: Option<Arc<dyn RevocationSource>>,
    pub clock: Arc<dyn Clock>,
    pub documents_path: PathBuf,
}

impl ValidationUseCases {
    pub async fn anchors(&self) -> Vec<ParsedCert> {
        let tsl = self.trust.trusted_issuers().await;
        tsl.certificates
            .iter()
            .chain(self.extra_anchors.iter().map(|c| &c.0))
            .filter_map(|der| ParsedCert::from_der(der).ok())
            .collect()
    }

    pub async fn context(&self) -> Context<'_> {
        Context {
            anchors: self.anchors().await,
            network: self.network.as_deref(),
            now: self.clock.now_unix(),
        }
    }

    pub async fn validate_bytes(&self, bytes: &[u8]) -> Result<Vec<ValidatedSignature>> {
        let listing = signatures::list(bytes)?;
        let checks = validate::validate(bytes, &self.context().await).await?;
        Ok(listing
            .into_iter()
            .filter_map(|l| {
                let check = checks
                    .iter()
                    .find(|c| c.field_name == l.field_name)?
                    .clone();
                Some(ValidatedSignature { listing: l, check })
            })
            .collect())
    }

    pub async fn validate(&self, doc: &DocumentRef) -> Result<Vec<ValidatedSignature>> {
        let bytes =
            signatures::load(&self.files, &self.downloader, &self.documents_path, doc).await?;
        self.validate_bytes(&bytes).await
    }
}
