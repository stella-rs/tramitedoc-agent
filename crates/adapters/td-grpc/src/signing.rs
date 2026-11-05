//! Desktop `SigningService` and `DocumentService` implementations.

use td_application::signatures::{self, DocumentRef};
use td_application::{SigningUseCases, ValidationUseCases};
use td_domain::DomainError;
use td_proto::v1::document_service_server::DocumentService;
use td_proto::v1::document_source::Source as DocSource;
use td_proto::v1::signing_service_server::SigningService;
use td_proto::v1::*;
use tonic::{Request, Response, Status};

use crate::convert::{listing_response, sign_options, sign_response, validation_response};
use crate::error::to_status;

pub struct SigningApi {
    signing: SigningUseCases,
}

impl SigningApi {
    pub fn new(signing: SigningUseCases) -> Self {
        Self { signing }
    }

    /// Stages the document on disk and returns `(url, local_path)`.
    async fn stage(&self, doc: &DocumentSource) -> Result<(String, String), Status> {
        let cfg = &self.signing.config;
        match &doc.source {
            Some(DocSource::Url(url)) => Ok((url.clone(), String::new())),
            Some(DocSource::LocalPath(p)) => Ok((String::new(), p.clone())),
            Some(DocSource::Stored(f)) => {
                let base = if f.subfolder.is_empty() {
                    cfg.documents_path.clone()
                } else {
                    td_domain::paths::join_inside(&cfg.documents_path, &f.subfolder)
                        .map_err(to_status)?
                };
                Ok((
                    String::new(),
                    td_domain::paths::join_inside(&base, &f.filename)
                        .map_err(to_status)?
                        .display()
                        .to_string(),
                ))
            }
            Some(DocSource::Content(bytes)) => {
                let temp = cfg.documents_path.join("TEMP");
                self.signing
                    .files
                    .create_dir_all(&temp)
                    .await
                    .map_err(to_status)?;
                let path =
                    td_domain::paths::join_inside(&temp, &doc.filename).map_err(to_status)?;
                self.signing
                    .files
                    .write(&path, bytes)
                    .await
                    .map_err(to_status)?;
                Ok((String::new(), path.display().to_string()))
            }
            None => Err(Status::invalid_argument("falta el documento")),
        }
    }
}

#[tonic::async_trait]
impl SigningService for SigningApi {
    async fn sign_document(
        &self,
        req: Request<SignDocumentRequest>,
    ) -> Result<Response<SignDocumentResponse>, Status> {
        let (kind, mut opts, doc) = sign_options(req.into_inner())?;
        (opts.url, opts.local_path) = self.stage(&doc).await?;
        let signed = self.signing.sign(kind, &opts).await.map_err(to_status)?;
        Ok(Response::new(sign_response(signed)))
    }
}

pub struct DocumentApi {
    signing: SigningUseCases,
    validation: ValidationUseCases,
}

impl DocumentApi {
    pub fn new(signing: SigningUseCases, validation: ValidationUseCases) -> Self {
        Self {
            signing,
            validation,
        }
    }

    async fn bytes(&self, doc: Option<DocumentSource>) -> Result<Vec<u8>, Status> {
        let doc = doc.ok_or_else(|| Status::invalid_argument("falta el documento"))?;
        let r = match doc.source {
            Some(DocSource::Content(b)) => return Ok(b),
            Some(DocSource::Url(url)) => DocumentRef {
                url,
                ..Default::default()
            },
            Some(DocSource::LocalPath(p)) => DocumentRef {
                local_path: p,
                ..Default::default()
            },
            Some(DocSource::Stored(f)) => DocumentRef {
                filename: f.filename,
                subfolder: if f.subfolder.is_empty() {
                    "TEMP".into()
                } else {
                    f.subfolder
                },
                ..Default::default()
            },
            None => return Err(to_status(DomainError::invalid("falta el documento"))),
        };
        signatures::load(
            &self.signing.files,
            &self.signing.downloader,
            &self.signing.config.documents_path,
            &r,
        )
        .await
        .map_err(to_status)
    }
}

#[tonic::async_trait]
impl DocumentService for DocumentApi {
    async fn list_signatures(
        &self,
        req: Request<ListSignaturesRequest>,
    ) -> Result<Response<ListSignaturesResponse>, Status> {
        let bytes = self.bytes(req.into_inner().document).await?;
        Ok(Response::new(listing_response(
            signatures::list(&bytes).map_err(to_status)?,
        )))
    }

    async fn validate_document(
        &self,
        req: Request<ValidateDocumentRequest>,
    ) -> Result<Response<ValidateDocumentResponse>, Status> {
        let bytes = self.bytes(req.into_inner().document).await?;
        let results = self
            .validation
            .validate_bytes(&bytes)
            .await
            .map_err(to_status)?;
        Ok(Response::new(validation_response(results)))
    }
}
