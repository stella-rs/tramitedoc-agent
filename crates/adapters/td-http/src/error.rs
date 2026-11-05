//! Errores con el formato de FastAPI: `{"detail": ...}`.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use td_domain::DomainError;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub detail: Value,
    /// `WWW-Authenticate: Bearer` (credencial ausente, como `HTTPBearer`).
    pub challenge: bool,
}

impl ApiError {
    pub fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: Value::String(detail.into()),
            challenge: false,
        }
    }

    /// Sin `Authorization: Bearer <credencial>`.
    pub fn not_authenticated() -> Self {
        Self {
            challenge: true,
            ..Self::new(StatusCode::UNAUTHORIZED, "Not authenticated")
        }
    }

    /// Errores de validación al estilo pydantic (lista de objetos).
    pub fn validation(errors: Vec<Value>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            detail: Value::Array(errors),
            challenge: false,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut resp = (self.status, Json(json!({ "detail": self.detail }))).into_response();
        if self.challenge {
            resp.headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        resp
    }
}

/// Cómo traduce cada grupo de endpoints los errores de dominio (Python no
/// era uniforme: en firma todo lo que no es autenticación era 500).
#[derive(Debug, Clone, Copy)]
pub enum Mapping {
    /// `/api/sign*`, `/api/signatures`, `/api/validate`: 401, 403 o 500.
    Signing,
    /// `/api/certificate-details`: además, parámetros inválidos → 400.
    Certificate,
    /// `/api/admin/*`: 401, 403, 404, 409, 422 o 500.
    Admin,
}

pub fn map(e: DomainError, mapping: Mapping) -> ApiError {
    let status = match (&e, mapping) {
        (DomainError::Unauthenticated(_), _) => StatusCode::UNAUTHORIZED,
        (DomainError::Forbidden(_), _) => StatusCode::FORBIDDEN,
        (DomainError::InvalidParams(_), Mapping::Certificate) => StatusCode::BAD_REQUEST,
        (DomainError::InvalidParams(_), Mapping::Admin) => StatusCode::UNPROCESSABLE_ENTITY,
        (DomainError::NotFound(_), Mapping::Admin) => StatusCode::NOT_FOUND,
        (DomainError::Conflict(_), Mapping::Admin) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        tracing::warn!("{e}");
    }
    ApiError::new(status, e.to_string())
}
