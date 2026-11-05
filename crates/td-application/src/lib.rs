//! Casos de uso de tramitedoc. Dependen solo de los puertos de `td-domain`.
//!
//! Los adaptadores de entrada (WebSocket, gRPC) validan su propio formato y
//! llaman a estos casos de uso con datos ya tipados.

pub mod certificates;
pub mod desktop;
pub mod server;
pub mod signatures;
pub mod signing;
pub mod validation;

pub use certificates::CertificateUseCases;
pub use desktop::{DesktopDeps, DesktopUseCases, Folder};
pub use server::ServerUseCases;
pub use signatures::{DocumentRef, SignatureListing};
pub use signing::{
    SignKind, SignOptions, SignedDocument, SignerSource, SigningConfig, SigningUseCases, Storage,
};
pub use validation::{ValidatedSignature, ValidationUseCases};
