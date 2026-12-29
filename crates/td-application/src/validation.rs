//! Document validation (phase 4).

use std::path::PathBuf;
use std::sync::Arc;

use td_domain::Result;
use td_domain::model::CertificateDer;
use td_domain::ports::{Clock, Downloader, FileStore, RevocationSource, TrustList};
use td_pades::PdfDocument;
use td_pades::validate::{self, Context, SignatureValidation};
use td_x509::ParsedCert;

use crate::signatures::{self, DocumentRef, SignatureListing};

/// Per-signature result: the `list_document_signatures` listing plus its validation.
#[derive(Debug, Clone)]
pub struct ValidatedSignature {
    pub listing: SignatureListing,
    pub check: SignatureValidation,
}

#[derive(Clone)]
pub struct ValidationUseCases {
    pub files: Arc<dyn FileStore>,
    pub downloader: Arc<dyn Downloader>,
    /// INDECOPI TSL roots.
    pub trust: Arc<dyn TrustList>,
    /// Extra roots configured by the organization.
    pub extra_anchors: Vec<CertificateDer>,
    /// `None` means validate only with what the PDF carries.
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
        let pdf = PdfDocument::parse(bytes)?;
        let listing = signatures::list_pdf(&pdf);
        let checks = validate::validate_pdf(&pdf, &self.context().await).await?;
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
