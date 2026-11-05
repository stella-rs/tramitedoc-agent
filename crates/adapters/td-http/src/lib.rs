//! API REST del modo servidor, compatible con la de FastAPI de la versión 1.x
//! (`tramitedoc-agent api`). Contrato congelado en `contracts/rest/session.json`
//! (ver `contracts/rest/README.md`).
//!
//! - `/api/health`, `/api/sign`, `/api/sign-membrete`, `/api/signatures`,
//!   `/api/validate`, `/api/certificate-details`: API key (`Bearer tda_…`).
//! - `/api/admin/*`: JWT de Zitadel con rol `admin`.

mod error;
mod extract;
pub mod format;

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use td_application::server::{Document, ServerUseCases};
use td_application::{SignKind, SignOptions};
use td_domain::server::{AllowedDomain, ApiKey, ApiKeyUpdate, AuditEntry};

pub use error::ApiError;
use error::{Mapping, map};
use extract::*;
use format::{content_disposition, iso_lima, iso_micros, parse_iso, quote};

/// Límite del cuerpo JSON (los documentos llegan por URL).
pub const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

struct Api {
    server: ServerUseCases,
    version: String,
}

type St = State<Arc<Api>>;
type ApiResult<T> = Result<T, ApiError>;

pub fn router(server: ServerUseCases, version: impl Into<String>) -> Router {
    let api = Arc::new(Api {
        server,
        version: version.into(),
    });
    Router::new()
        .route("/api/health", get(health))
        .route("/api/sign", post(sign_document))
        .route("/api/sign-membrete", post(sign_membrete))
        .route("/api/signatures", post(list_signatures))
        .route("/api/validate", post(validate_document))
        .route("/api/certificate-details", post(certificate_details))
        .route("/api/admin/keys", post(create_key).get(list_keys))
        .route(
            "/api/admin/keys/{key_id}",
            get(get_key).patch(update_key).delete(revoke_key),
        )
        .route("/api/admin/keys/{key_id}/domains", post(add_domain))
        .route(
            "/api/admin/keys/{key_id}/domains/{domain}",
            delete(remove_domain),
        )
        .route("/api/admin/audit", get(audit))
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "Not Found") })
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(api)
}

async fn health(State(api): St) -> Json<Value> {
    Json(json!({"status": "ok", "version": api.version, "service": "tramitedoc-api"}))
}

// ---------------------------------------------------------------------------
// Firma
// ---------------------------------------------------------------------------

fn default_motivo() -> String {
    "Firma Digital".into()
}

fn default_page_mode() -> String {
    "all".into()
}

/// `SignBody` de `api/routes/sign.py`.
#[derive(Deserialize)]
struct SignBody {
    url: String,
    filename: String,
    #[serde(default)]
    certificate_id: String,
    #[serde(default)]
    pin: String,
    #[serde(default)]
    pfx_url: String,
    #[serde(default)]
    pfx_password: String,
    #[serde(default)]
    cargo: String,
    #[serde(default)]
    ruc: String,
    #[serde(default = "default_motivo")]
    motivo: String,
    #[serde(default)]
    lugar: String,
    #[serde(default)]
    logo_url: String,
    /// Se acepta por compatibilidad, pero el servidor no lee archivos locales.
    #[serde(default)]
    #[allow(dead_code)]
    logo_path: String,
    #[serde(default, deserialize_with = "lax_f64")]
    stamp_x: f64,
    #[serde(default, deserialize_with = "lax_f64")]
    stamp_y: f64,
    #[serde(default, deserialize_with = "lax_bool")]
    visto_bueno: bool,
    #[serde(default, deserialize_with = "lax_i64")]
    vb_orden: i64,
    #[serde(default = "default_page_mode")]
    page_mode: String,
    #[serde(default, deserialize_with = "lax_int_list")]
    pages: Vec<i64>,
    #[serde(default, deserialize_with = "lax_bool")]
    membrete_solo: bool,
    #[serde(default)]
    nombre_doc: String,
    #[serde(default)]
    lugar_y_fecha: String,
}

impl Body for SignBody {
    const REQUIRED: &'static [&'static str] = &["url", "filename"];
}

impl SignBody {
    fn options(self, kind: SignKind) -> SignOptions {
        let document = kind == SignKind::Document;
        SignOptions {
            url: self.url,
            filename: self.filename,
            certificate_id: self.certificate_id,
            pin: self.pin,
            pfx_url: self.pfx_url,
            pfx_password: self.pfx_password,
            cargo: self.cargo,
            ruc: self.ruc,
            motivo: self.motivo,
            lugar: self.lugar,
            logo_url: self.logo_url,
            // `SignMembreteBody` no tiene estos campos.
            stamp_x: if document { self.stamp_x } else { 0.0 },
            stamp_y: if document { self.stamp_y } else { 0.0 },
            visto_bueno: document && self.visto_bueno,
            vb_orden: if document {
                self.vb_orden.max(0) as u32
            } else {
                0
            },
            page_mode: if document {
                self.page_mode
            } else {
                "all".into()
            },
            pages: if document { self.pages } else { vec![] },
            membrete_solo: document && self.membrete_solo,
            nombre_doc: self.nombre_doc,
            lugar_y_fecha: self.lugar_y_fecha,
            ..Default::default()
        }
    }
}

async fn sign(api: &Api, token: &str, kind: SignKind, raw: RawJson) -> ApiResult<Response> {
    let key = api
        .server
        .authenticate(token)
        .await
        .map_err(|e| map(e, Mapping::Signing))?;
    let body: SignBody = raw.parse()?;
    let signed = api
        .server
        .sign(&key, kind, &body.options(kind))
        .await
        .map_err(|e| map(e, Mapping::Signing))?;
    let header = |v: String| {
        HeaderValue::from_str(&v).map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("cabecera inválida: {e}"),
            )
        })
    };
    let mut resp = signed.bytes.into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/pdf"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        header(content_disposition(&signed.filename))?,
    );
    h.insert("x-filename", header(quote(&signed.filename))?);
    h.insert("x-pages-stamped", header(signed.pages_stamped.to_string())?);
    Ok(resp)
}

async fn sign_document(State(api): St, Bearer(token): Bearer, raw: RawJson) -> ApiResult<Response> {
    sign(&api, &token, SignKind::Document, raw).await
}

async fn sign_membrete(State(api): St, Bearer(token): Bearer, raw: RawJson) -> ApiResult<Response> {
    sign(&api, &token, SignKind::Membrete, raw).await
}

#[derive(Deserialize)]
struct PdfUrlBody {
    url: String,
}

impl Body for PdfUrlBody {
    const REQUIRED: &'static [&'static str] = &["url"];
}

async fn list_signatures(
    State(api): St,
    Bearer(token): Bearer,
    raw: RawJson,
) -> ApiResult<Json<Value>> {
    let s = &api.server;
    s.authenticate(&token)
        .await
        .map_err(|e| map(e, Mapping::Signing))?;
    let body: PdfUrlBody = raw.parse()?;
    let list = s
        .list_signatures(&Document::Url(body.url))
        .await
        .map_err(|e| map(e, Mapping::Signing))?;
    Ok(Json(Value::Object(td_legacy_json::signatures(&list))))
}

async fn validate_document(
    State(api): St,
    Bearer(token): Bearer,
    raw: RawJson,
) -> ApiResult<Json<Value>> {
    let s = &api.server;
    s.authenticate(&token)
        .await
        .map_err(|e| map(e, Mapping::Signing))?;
    let body: PdfUrlBody = raw.parse()?;
    let results = s
        .validate(&Document::Url(body.url))
        .await
        .map_err(|e| map(e, Mapping::Signing))?;
    Ok(Json(Value::Object(td_legacy_json::validation(&results))))
}

#[derive(Deserialize)]
struct PfxUrlBody {
    pfx_url: String,
    #[serde(default)]
    pfx_password: String,
}

impl Body for PfxUrlBody {
    const REQUIRED: &'static [&'static str] = &["pfx_url"];
}

async fn certificate_details(
    State(api): St,
    Bearer(token): Bearer,
    raw: RawJson,
) -> ApiResult<Json<Value>> {
    let s = &api.server;
    let key = s
        .authenticate(&token)
        .await
        .map_err(|e| map(e, Mapping::Certificate))?;
    let body: PfxUrlBody = raw.parse()?;
    let d = s
        .pfx_details(&key, &body.pfx_url, &body.pfx_password)
        .await
        .map_err(|e| map(e, Mapping::Certificate))?;
    let iso = |t: i64| iso_micros(t * 1_000_000);
    Ok(Json(json!({"details": {
        "subject": d.subject, "issuer": d.issuer, "serial_number": d.serial_number,
        "not_before": iso(d.not_before), "not_after": iso(d.not_after), "is_ca": d.is_ca,
        "is_valid": d.status == td_application::server::CertificateStatus::Valid,
        "status": d.status.as_str(), "checked_at": iso_lima(d.checked_at),
    }})))
}

// ---------------------------------------------------------------------------
// Administración
// ---------------------------------------------------------------------------

async fn admin(api: &Api, token: &str) -> ApiResult<()> {
    api.server
        .admin(token)
        .await
        .map(|_| ())
        .map_err(|e| map(e, Mapping::Admin))
}

fn key_json(k: &ApiKey) -> Value {
    json!({
        "id": k.id, "name": k.name, "is_active": k.is_active, "check_domains": k.check_domains,
        "created_at": iso_micros(k.created_at),
        "last_used_at": k.last_used_at.map(iso_micros),
        "expires_at": k.expires_at.map(iso_micros),
    })
}

fn domain_json(d: &AllowedDomain) -> Value {
    json!({"domain": d.domain, "created_at": iso_micros(d.created_at)})
}

fn audit_json(e: &AuditEntry) -> Value {
    json!({
        "id": e.id.to_string(), "api_key_id": e.api_key_id, "key_name": e.key_name,
        "action": e.action, "pfx_domain": e.pfx_domain, "pdf_hash": e.pdf_hash,
        "pages_stamped": e.pages_stamped, "success": e.success, "error": e.error,
        "ts": iso_micros(e.time),
    })
}

fn expires(raw: Option<&str>) -> ApiResult<Option<i64>> {
    raw.map(|s| {
        parse_iso(s).ok_or_else(|| {
            ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expires_at debe ser ISO 8601",
            )
        })
    })
    .transpose()
}

#[derive(Deserialize)]
struct CreateKeyBody {
    name: String,
    #[serde(default, deserialize_with = "lax_bool")]
    check_domains: bool,
    #[serde(default)]
    expires_at: Option<String>,
}

impl Body for CreateKeyBody {
    const REQUIRED: &'static [&'static str] = &["name"];
}

async fn create_key(State(api): St, Bearer(token): Bearer, raw: RawJson) -> ApiResult<Response> {
    admin(&api, &token).await?;
    let body: CreateKeyBody = raw.parse()?;
    let expires_at = expires(body.expires_at.as_deref())?;
    let (raw, key) = api
        .server
        .create_key(&body.name, body.check_domains, expires_at)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "API key creada. Guárdala, no se mostrará de nuevo.",
            "key": raw,
            "name": key.name,
        })),
    )
        .into_response())
}

async fn list_keys(State(api): St, Bearer(token): Bearer) -> ApiResult<Json<Value>> {
    admin(&api, &token).await?;
    let keys = api
        .server
        .list_keys()
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok(Json(json!({
        "keys": keys.iter().map(key_json).collect::<Vec<_>>(),
        "total": keys.len(),
    })))
}

async fn get_key(
    State(api): St,
    Path(raw_id): Path<String>,
    Bearer(token): Bearer,
) -> ApiResult<Json<Value>> {
    admin(&api, &token).await?;
    let id = key_id(&raw_id)?;
    let (key, domains) = api
        .server
        .get_key(&id)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    let mut out = key_json(&key);
    out["domains"] = domains.iter().map(domain_json).collect();
    Ok(Json(out))
}

#[derive(Deserialize)]
struct UpdateKeyBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "lax_opt_bool")]
    check_domains: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    expires_at: Option<Option<String>>,
}

impl Body for UpdateKeyBody {
    const REQUIRED: &'static [&'static str] = &[];
}

async fn update_key(
    State(api): St,
    Path(raw_id): Path<String>,
    Bearer(token): Bearer,
    raw: RawJson,
) -> ApiResult<Json<Value>> {
    admin(&api, &token).await?;
    let id = key_id(&raw_id)?;
    let body: UpdateKeyBody = raw.parse()?;
    // La 1.x valida la key (404/409) antes que la fecha: mismo orden.
    let expires_at = match &body.expires_at {
        None => None,
        Some(None) => Some(None),
        Some(Some(s)) => match parse_iso(s) {
            Some(t) => Some(Some(t)),
            None => {
                let (key, _) = api
                    .server
                    .get_key(&id)
                    .await
                    .map_err(|e| map(e, Mapping::Admin))?;
                if !key.is_active {
                    return Err(map(
                        td_domain::DomainError::conflict("No se puede modificar una key revocada"),
                        Mapping::Admin,
                    ));
                }
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "expires_at debe ser ISO 8601",
                ));
            }
        },
    };
    let update = ApiKeyUpdate {
        name: body.name,
        check_domains: body.check_domains,
        expires_at,
    };
    let key = api
        .server
        .update_key(&id, &update)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok(Json(key_json(&key)))
}

async fn revoke_key(
    State(api): St,
    Path(raw_id): Path<String>,
    Bearer(token): Bearer,
) -> ApiResult<StatusCode> {
    admin(&api, &token).await?;
    let id = key_id(&raw_id)?;
    api.server
        .revoke_key(&id)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AddDomainBody {
    domain: String,
}

impl Body for AddDomainBody {
    const REQUIRED: &'static [&'static str] = &["domain"];
}

async fn add_domain(
    State(api): St,
    Path(raw_id): Path<String>,
    Bearer(token): Bearer,
    raw: RawJson,
) -> ApiResult<Response> {
    admin(&api, &token).await?;
    let id = key_id(&raw_id)?;
    let body: AddDomainBody = raw.parse()?;
    let domain = api
        .server
        .add_domain(&id, &body.domain)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"key_id": id, "domain": domain})),
    )
        .into_response())
}

async fn remove_domain(
    State(api): St,
    Path((raw_id, domain)): Path<(String, String)>,
    Bearer(token): Bearer,
) -> ApiResult<StatusCode> {
    admin(&api, &token).await?;
    let id = key_id(&raw_id)?;
    api.server
        .remove_domain(&id, &domain)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn audit(
    State(api): St,
    Query(query): Query<HashMap<String, String>>,
    Bearer(token): Bearer,
) -> ApiResult<Json<Value>> {
    admin(&api, &token).await?;
    let limit = query_int(&query, "limit", 50)?;
    let offset = query_int(&query, "offset", 0)?;
    let entries = api
        .server
        .audit_entries(limit, offset)
        .await
        .map_err(|e| map(e, Mapping::Admin))?;
    Ok(Json(json!({
        "audit": entries.iter().map(audit_json).collect::<Vec<_>>(),
        "limit": limit,
        "offset": offset,
    })))
}
