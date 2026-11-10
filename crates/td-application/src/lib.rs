//! tramitedoc use cases: only `td-domain` ports; inbound adapters (WebSocket, gRPC) pass typed data.

pub mod certificates;
pub mod desktop;
pub mod sessions;
pub mod signatures;
pub mod signing;
pub mod validation;

pub use certificates::CertificateUseCases;
pub use desktop::{DesktopDeps, DesktopUseCases, Folder};
pub use sessions::{SessionOutcome, SessionRequest, SessionSigning};
pub use signatures::{DocumentRef, SignatureListing};
pub use signing::{
    SignKind, SignOptions, SignedDocument, SignerSource, SigningConfig, SigningUseCases, Storage,
};
pub use validation::{ValidatedSignature, ValidationUseCases};
