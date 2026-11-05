//! gRPC del modo servidor (`tramitedoc-api`).
//!
//! - `SigningService` y `DocumentService`: `authorization: Bearer tda_…` (API key).
//! - `AdminService`: `authorization: Bearer <JWT de Zitadel>` con rol `admin`.
//! - `SystemService`: sin credencial (`mode = "api"`), igual que `/api/health`.
//!
//! Los documentos solo pueden llegar como `content` o `url`; los certificados
//! del equipo y las rutas locales existen únicamente en el escritorio.

use prost_types::Timestamp;
use td_application::server::{Document as ServerDocument, ServerUseCases};
use td_domain::server::{
    AllowedDomain, ApiKey as DomainKey, ApiKeyUpdate, AuditEntry as DomainAudit,
};
use td_proto::v1::admin_service_server::{AdminService, AdminServiceServer};
use td_proto::v1::document_service_server::{DocumentService, DocumentServiceServer};
use td_proto::v1::document_source::Source as DocSource;
use td_proto::v1::signing_service_server::{SigningService, SigningServiceServer};
use td_proto::v1::system_service_server::{SystemService, SystemServiceServer};
use td_proto::v1::*;
use tonic::metadata::MetadataMap;
use tonic::service::Routes;
use tonic::{Request, Response, Status};

use crate::MAX_MESSAGE_BYTES;
use crate::error::to_status;
use crate::signing::{listing_response, sign_options, sign_response, validation_response};

fn bearer(meta: &MetadataMap) -> Result<&str, Status> {
    meta.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, cred)| scheme.eq_ignore_ascii_case("bearer") && !cred.is_empty())
        .map(|(_, cred)| cred)
        .ok_or_else(|| Status::unauthenticated("falta authorization: Bearer <credencial>"))
}

fn document(source: Option<DocumentSource>) -> Result<ServerDocument, Status> {
    match source.and_then(|d| d.source) {
        Some(DocSource::Content(b)) => Ok(ServerDocument::Content(b)),
        Some(DocSource::Url(u)) => Ok(ServerDocument::Url(u)),
        Some(DocSource::LocalPath(_) | DocSource::Stored(_)) => Err(Status::invalid_argument(
            "en el servidor el documento llega como content o url",
        )),
        None => Err(Status::invalid_argument("falta el documento")),
    }
}

fn ts(micros: i64) -> Timestamp {
    Timestamp {
        seconds: micros.div_euclid(1_000_000),
        nanos: (micros.rem_euclid(1_000_000) * 1000) as i32,
    }
}

fn micros(t: &Timestamp) -> i64 {
    t.seconds * 1_000_000 + i64::from(t.nanos) / 1000
}

#[derive(Clone)]
pub struct ApiServices {
    server: ServerUseCases,
    version: String,
}

impl ApiServices {
    pub fn new(server: ServerUseCases, version: impl Into<String>) -> Self {
        Self {
            server,
            version: version.into(),
        }
    }

    async fn client(&self, meta: &MetadataMap) -> Result<DomainKey, Status> {
        self.server
            .authenticate(bearer(meta)?)
            .await
            .map_err(to_status)
    }

    async fn admin(&self, meta: &MetadataMap) -> Result<(), Status> {
        self.server
            .admin(bearer(meta)?)
            .await
            .map(|_| ())
            .map_err(to_status)
    }

    async fn api_key(&self, key: DomainKey) -> Result<ApiKey, Status> {
        let domains = self
            .server
            .get_key(&key.id)
            .await
            .map(|(_, d)| d)
            .map_err(to_status)?;
        Ok(to_proto(key, &domains))
    }
}

fn to_proto(k: DomainKey, domains: &[AllowedDomain]) -> ApiKey {
    ApiKey {
        id: k.id,
        name: k.name,
        is_active: k.is_active,
        check_domains: k.check_domains,
        allowed_domains: domains.iter().map(|d| d.domain.clone()).collect(),
        created_at: Some(ts(k.created_at)),
        last_used_at: k.last_used_at.map(ts),
        expires_at: k.expires_at.map(ts),
    }
}

fn audit_proto(e: DomainAudit) -> AuditEntry {
    AuditEntry {
        id: e.id,
        api_key_id: e.api_key_id.unwrap_or_default(),
        api_key_name: e.key_name.unwrap_or_default(),
        action: e.action,
        pfx_domain: e.pfx_domain.unwrap_or_default(),
        pdf_sha256: e.pdf_hash.unwrap_or_default(),
        pages_stamped: e.pages_stamped.unwrap_or(0).max(0) as u32,
        success: e.success,
        error: e.error.unwrap_or_default(),
        time: Some(ts(e.time)),
    }
}

#[tonic::async_trait]
impl SystemService for ApiServices {
    async fn get_info(
        &self,
        _: Request<GetInfoRequest>,
    ) -> Result<Response<GetInfoResponse>, Status> {
        Ok(Response::new(GetInfoResponse {
            version: self.version.clone(),
            platform: match std::env::consts::OS {
                "macos" => "darwin".into(),
                os => os.into(),
            },
            documents_path: String::new(),
            mode: "api".into(),
        }))
    }
}

#[tonic::async_trait]
impl SigningService for ApiServices {
    async fn sign_document(
        &self,
        req: Request<SignDocumentRequest>,
    ) -> Result<Response<SignDocumentResponse>, Status> {
        let key = self.client(req.metadata()).await?;
        let (kind, mut opts, doc) = sign_options(req.into_inner())?;
        if !opts.certificate_id.is_empty() {
            return Err(Status::invalid_argument(
                "en el servidor solo se firma con PKCS#12 (pkcs12.url o pkcs12.content)",
            ));
        }
        if !opts.logo_path.is_empty() {
            return Err(Status::invalid_argument(
                "logo.local_path no está disponible en el servidor",
            ));
        }
        match document(Some(doc))? {
            ServerDocument::Content(b) => opts.content = Some(b),
            ServerDocument::Url(u) => opts.url = u,
        }
        let signed = self
            .server
            .sign(&key, kind, &opts)
            .await
            .map_err(to_status)?;
        Ok(Response::new(sign_response(signed)))
    }
}

#[tonic::async_trait]
impl DocumentService for ApiServices {
    async fn list_signatures(
        &self,
        req: Request<ListSignaturesRequest>,
    ) -> Result<Response<ListSignaturesResponse>, Status> {
        self.client(req.metadata()).await?;
        let doc = document(req.into_inner().document)?;
        let list = self.server.list_signatures(&doc).await.map_err(to_status)?;
        Ok(Response::new(listing_response(list)))
    }

    async fn validate_document(
        &self,
        req: Request<ValidateDocumentRequest>,
    ) -> Result<Response<ValidateDocumentResponse>, Status> {
        self.client(req.metadata()).await?;
        let doc = document(req.into_inner().document)?;
        let results = self.server.validate(&doc).await.map_err(to_status)?;
        Ok(Response::new(validation_response(results)))
    }
}

/// Páginas de la auditoría: 50 por defecto, 200 como máximo.
const AUDIT_PAGE: u32 = 50;
const AUDIT_MAX_PAGE: u32 = 200;

#[tonic::async_trait]
impl AdminService for ApiServices {
    async fn create_api_key(
        &self,
        req: Request<CreateApiKeyRequest>,
    ) -> Result<Response<CreateApiKeyResponse>, Status> {
        self.admin(req.metadata()).await?;
        let r = req.into_inner();
        if r.name.trim().is_empty() {
            return Err(Status::invalid_argument("name es requerido"));
        }
        let (secret, key) = self
            .server
            .create_key(&r.name, r.check_domains, r.expires_at.as_ref().map(micros))
            .await
            .map_err(to_status)?;
        Ok(Response::new(CreateApiKeyResponse {
            api_key: Some(to_proto(key, &[])),
            secret,
        }))
    }

    async fn list_api_keys(
        &self,
        req: Request<ListApiKeysRequest>,
    ) -> Result<Response<ListApiKeysResponse>, Status> {
        self.admin(req.metadata()).await?;
        let mut api_keys = Vec::new();
        for k in self.server.list_keys().await.map_err(to_status)? {
            api_keys.push(self.api_key(k).await?);
        }
        Ok(Response::new(ListApiKeysResponse { api_keys }))
    }

    async fn get_api_key(
        &self,
        req: Request<GetApiKeyRequest>,
    ) -> Result<Response<GetApiKeyResponse>, Status> {
        self.admin(req.metadata()).await?;
        let (key, domains) = self
            .server
            .get_key(&req.into_inner().id)
            .await
            .map_err(to_status)?;
        Ok(Response::new(GetApiKeyResponse {
            api_key: Some(to_proto(key, &domains)),
        }))
    }

    async fn update_api_key(
        &self,
        req: Request<UpdateApiKeyRequest>,
    ) -> Result<Response<UpdateApiKeyResponse>, Status> {
        self.admin(req.metadata()).await?;
        let r = req.into_inner();
        let update = ApiKeyUpdate {
            name: r.name,
            check_domains: r.check_domains,
            expires_at: if r.clear_expires_at {
                Some(None)
            } else {
                r.expires_at.as_ref().map(|t| Some(micros(t)))
            },
        };
        let key = self
            .server
            .update_key(&r.id, &update)
            .await
            .map_err(to_status)?;
        Ok(Response::new(UpdateApiKeyResponse {
            api_key: Some(self.api_key(key).await?),
        }))
    }

    async fn revoke_api_key(
        &self,
        req: Request<RevokeApiKeyRequest>,
    ) -> Result<Response<RevokeApiKeyResponse>, Status> {
        self.admin(req.metadata()).await?;
        self.server
            .revoke_key(&req.into_inner().id)
            .await
            .map_err(to_status)?;
        Ok(Response::new(RevokeApiKeyResponse {}))
    }

    async fn add_allowed_domain(
        &self,
        req: Request<AddAllowedDomainRequest>,
    ) -> Result<Response<AddAllowedDomainResponse>, Status> {
        self.admin(req.metadata()).await?;
        let r = req.into_inner();
        self.server
            .add_domain(&r.api_key_id, &r.domain)
            .await
            .map_err(to_status)?;
        Ok(Response::new(AddAllowedDomainResponse {}))
    }

    async fn remove_allowed_domain(
        &self,
        req: Request<RemoveAllowedDomainRequest>,
    ) -> Result<Response<RemoveAllowedDomainResponse>, Status> {
        self.admin(req.metadata()).await?;
        let r = req.into_inner();
        self.server
            .remove_domain(&r.api_key_id, &r.domain)
            .await
            .map_err(to_status)?;
        Ok(Response::new(RemoveAllowedDomainResponse {}))
    }

    async fn list_audit_entries(
        &self,
        req: Request<ListAuditEntriesRequest>,
    ) -> Result<Response<ListAuditEntriesResponse>, Status> {
        self.admin(req.metadata()).await?;
        let r = req.into_inner();
        let size = match r.page_size {
            0 => AUDIT_PAGE,
            n => n.min(AUDIT_MAX_PAGE),
        };
        // El token es el desplazamiento; opaco para el cliente.
        let offset: i64 = if r.page_token.is_empty() {
            0
        } else {
            r.page_token
                .parse()
                .map_err(|_| Status::invalid_argument("page_token inválido"))?
        };
        let entries = self
            .server
            .audit_entries(i64::from(size), offset)
            .await
            .map_err(to_status)?;
        let next = if entries.len() == size as usize {
            (offset + i64::from(size)).to_string()
        } else {
            String::new()
        };
        Ok(Response::new(ListAuditEntriesResponse {
            entries: entries.into_iter().map(audit_proto).collect(),
            next_page_token: next,
        }))
    }
}

/// Servicios gRPC del servidor, listos para montarse junto a la API REST
/// (`Routes::into_axum_router`). Incluye `grpc.health.v1` y reflection.
pub async fn api_routes(server: ServerUseCases, version: impl Into<String>) -> Routes {
    let api = ApiServices::new(server, version);

    let (health, health_service) = tonic_health::server::health_reporter();
    health
        .set_serving::<SystemServiceServer<ApiServices>>()
        .await;
    health
        .set_serving::<SigningServiceServer<ApiServices>>()
        .await;
    health
        .set_serving::<DocumentServiceServer<ApiServices>>()
        .await;
    health
        .set_serving::<AdminServiceServer<ApiServices>>()
        .await;
    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(td_proto::v1::FILE_DESCRIPTOR_SET)
        .build_v1()
        .expect("descriptor generado en compilación");

    Routes::new(health_service)
        .add_service(reflection)
        .add_service(
            SystemServiceServer::new(api.clone())
                .max_decoding_message_size(MAX_MESSAGE_BYTES)
                .max_encoding_message_size(MAX_MESSAGE_BYTES),
        )
        .add_service(
            SigningServiceServer::new(api.clone())
                .max_decoding_message_size(MAX_MESSAGE_BYTES)
                .max_encoding_message_size(MAX_MESSAGE_BYTES),
        )
        .add_service(
            DocumentServiceServer::new(api.clone())
                .max_decoding_message_size(MAX_MESSAGE_BYTES)
                .max_encoding_message_size(MAX_MESSAGE_BYTES),
        )
        .add_service(
            AdminServiceServer::new(api)
                .max_decoding_message_size(MAX_MESSAGE_BYTES)
                .max_encoding_message_size(MAX_MESSAGE_BYTES),
        )
}
