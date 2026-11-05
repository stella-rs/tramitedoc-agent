//! Dominio de tramitedoc.
//!
//! Este crate define **qué** hace el agente, no **cómo**: entidades, errores y
//! los puertos (traits) que implementan los adaptadores. No depende de `tokio`,
//! `tonic`, `axum`, `sqlx` ni de APIs del sistema operativo, de modo que la firma
//! completa se puede probar con implementaciones en memoria.

pub mod error;
pub mod model;
pub mod paths;
pub mod ports;
pub mod server;

pub use error::{DomainError, Result};
