//! Casos de uso de tramitedoc. Dependen solo de los puertos de `td-domain`.
//!
//! Los adaptadores de entrada (WebSocket, gRPC) validan su propio formato y
//! llaman a estos casos de uso con datos ya tipados.

pub mod desktop;

pub use desktop::{DesktopDeps, DesktopUseCases, Folder};
