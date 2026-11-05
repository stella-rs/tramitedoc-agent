//! Adaptador WebSocket.
//!
//! Responde **exactamente** como el agente Python: el SGD web
//! (`useAgentWebSocket`) depende de ese formato. El contrato está congelado en
//! `contracts/ws/cases/*.json`; ver `contracts/ws/README.md`.

pub mod contract;
pub mod dispatch;
pub mod legacy;
pub mod protocol;
pub mod server;

pub use dispatch::Dispatcher;
pub use server::{ServerConfig, WsServer};
