//! tramitedoc domain: entities, errors and ports; no tokio/tonic/axum/sqlx/OS APIs, so it's testable in memory.

pub mod error;
pub mod model;
pub mod paths;
pub mod ports;
pub mod server;

pub use error::{DomainError, Result};
