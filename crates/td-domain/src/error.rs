use thiserror::Error;

pub type Result<T, E = DomainError> = std::result::Result<T, E>;

/// Errores de dominio. Cada adaptador de entrada los traduce a su protocolo
/// (código WebSocket, `tonic::Status`, código HTTP).
#[derive(Debug, Error)]
pub enum DomainError {
    #[error("parámetros inválidos: {0}")]
    InvalidParams(String),
    #[error("no encontrado: {0}")]
    NotFound(String),
    /// La tarjeta DNIe v3 necesita el CAN para abrir el canal seguro.
    #[error("CAN_REQUIRED")]
    CanRequired,
    #[error("PIN incorrecto o bloqueado")]
    InvalidPin,
    #[error("documento PDF no soportado: {0}")]
    UnsupportedDocument(String),
    #[error("servicio externo no disponible: {0}")]
    Unavailable(String),
    #[error("error interno: {0}")]
    Internal(String),
}
