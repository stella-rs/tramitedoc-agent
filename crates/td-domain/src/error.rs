use thiserror::Error;

pub type Result<T, E = DomainError> = std::result::Result<T, E>;

/// Errores de dominio.
///
/// El texto de cada variante es el mensaje final que ve el usuario (el
/// adaptador WebSocket lo devuelve tal cual en `message`, como el agente
/// Python). Cada adaptador decide el código: `handler_error`, `tonic::Code`,
/// status HTTP.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    /// Parámetros faltantes o inválidos.
    #[error("{0}")]
    InvalidParams(String),
    /// Archivo, carpeta o certificado inexistente.
    #[error("{0}")]
    NotFound(String),
    /// La tarjeta DNIe v3 necesita el CAN para abrir el canal seguro.
    #[error("CAN_REQUIRED")]
    CanRequired,
    #[error("{0}")]
    InvalidPin(String),
    #[error("{0}")]
    UnsupportedDocument(String),
    /// Red, servicio externo o software local (LibreOffice, Word) no disponible.
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Internal(String),
    /// Credencial ausente, inválida, revocada o vencida (modo servidor).
    #[error("{0}")]
    Unauthenticated(String),
    /// Credencial válida sin permiso para la operación (rol, dominio).
    #[error("{0}")]
    Forbidden(String),
    /// El estado actual impide la operación (key revocada, dominio repetido).
    #[error("{0}")]
    Conflict(String),
}

impl DomainError {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::InvalidParams(msg.into())
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }
    pub fn unavailable(msg: impl Into<String>) -> Self {
        Self::Unavailable(msg.into())
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::Internal(msg.into())
    }
    pub fn unauthenticated(msg: impl Into<String>) -> Self {
        Self::Unauthenticated(msg.into())
    }
    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self::Forbidden(msg.into())
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::Conflict(msg.into())
    }
}

impl From<std::io::Error> for DomainError {
    fn from(e: std::io::Error) -> Self {
        Self::Internal(e.to_string())
    }
}
