//! Modo servidor (`tramitedoc-api`): API keys, dominios permitidos, auditoría
//! y administradores.
//!
//! Las fechas son microsegundos desde la época (UTC), la precisión de
//! `timestamptz` en PostgreSQL. Los ids de las keys son UUID en texto.

use crate::Result;
use crate::ports::BoxFuture;

/// Microsegundos desde la época (UTC).
pub type Micros = i64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKey {
    pub id: String,
    pub name: String,
    pub is_active: bool,
    /// Solo se aceptan PFX de los dominios permitidos de la key.
    pub check_domains: bool,
    pub created_at: Micros,
    pub last_used_at: Option<Micros>,
    /// `None` = sin expiración.
    pub expires_at: Option<Micros>,
}

impl ApiKey {
    /// Activa y sin vencer en `now`.
    pub fn usable(&self, now: Micros) -> bool {
        self.is_active && self.expires_at.is_none_or(|e| e >= now)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewApiKey {
    pub name: String,
    /// SHA-256 en hexadecimal de la key en claro (nunca se guarda en claro).
    pub key_hash: String,
    pub check_domains: bool,
    pub expires_at: Option<Micros>,
}

/// Cambios parciales: `None` = no tocar el campo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeyUpdate {
    pub name: Option<String>,
    pub check_domains: Option<bool>,
    /// `Some(None)` quita la expiración.
    pub expires_at: Option<Option<Micros>>,
}

impl ApiKeyUpdate {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.check_domains.is_none() && self.expires_at.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedDomain {
    pub domain: String,
    pub created_at: Micros,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    SignDocument,
    SignMembreteDocument,
}

impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SignDocument => "sign_document",
            Self::SignMembreteDocument => "sign_membrete_document",
        }
    }
}

/// Registro de una firma (exitosa o no).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAuditEntry {
    pub api_key_id: Option<String>,
    pub action: AuditAction,
    /// Dominio del PFX, no la URL completa.
    pub pfx_domain: Option<String>,
    /// SHA-256 hex del PDF firmado.
    pub pdf_hash: Option<String>,
    pub pages_stamped: i32,
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    pub id: i64,
    pub api_key_id: Option<String>,
    /// Nombre actual de la key (o `None` si se borró).
    pub key_name: Option<String>,
    pub action: String,
    pub pfx_domain: Option<String>,
    pub pdf_hash: Option<String>,
    pub pages_stamped: Option<i32>,
    pub success: bool,
    pub error: Option<String>,
    pub time: Micros,
}

/// API keys y sus dominios permitidos (lo implementa `td-postgres`).
pub trait ApiKeyRepository: Send + Sync {
    fn insert(&self, key: NewApiKey) -> BoxFuture<'_, Result<ApiKey>>;
    fn find_by_hash<'a>(&'a self, key_hash: &'a str) -> BoxFuture<'a, Result<Option<ApiKey>>>;
    /// Marca el último uso (`last_used_at = now()`).
    fn touch<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>>;
    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<ApiKey>>>;
    /// Más recientes primero.
    fn list(&self) -> BoxFuture<'_, Result<Vec<ApiKey>>>;
    fn update<'a>(&'a self, id: &'a str, update: &'a ApiKeyUpdate) -> BoxFuture<'a, Result<()>>;
    /// Desactiva una key activa. Falso si no existe o ya estaba revocada.
    fn revoke<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<bool>>;
    /// Dominios propios de la key, por fecha de alta.
    fn domains<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<AllowedDomain>>>;
    /// Falso si el dominio ya estaba registrado para la key.
    fn add_domain<'a>(&'a self, id: &'a str, domain: &'a str) -> BoxFuture<'a, Result<bool>>;
    fn remove_domain<'a>(&'a self, id: &'a str, domain: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Permitido para la key o globalmente (dominios sin key).
    fn is_domain_allowed<'a>(&'a self, id: &'a str, domain: &'a str)
    -> BoxFuture<'a, Result<bool>>;
}

/// Registro de firmas del servidor.
pub trait AuditLog: Send + Sync {
    fn record(&self, entry: NewAuditEntry) -> BoxFuture<'_, Result<()>>;
    /// Más recientes primero.
    fn list(&self, limit: i64, offset: i64) -> BoxFuture<'_, Result<Vec<AuditEntry>>>;
}

/// Quién administra (sujeto del JWT).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admin {
    pub subject: String,
}

/// Verifica el token de un administrador (JWT de Zitadel en `td-net`).
///
/// Errores: [`DomainError::Unauthenticated`](crate::DomainError) si el token no
/// es válido, [`DomainError::Forbidden`](crate::DomainError) si no tiene el rol
/// y [`DomainError::Internal`](crate::DomainError) si falta configuración.
pub trait AdminAuthenticator: Send + Sync {
    fn authenticate<'a>(&'a self, token: &'a str) -> BoxFuture<'a, Result<Admin>>;
}
