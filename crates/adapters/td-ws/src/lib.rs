//! WebSocket adapter answering exactly like 1.x (web SGD `useAgentWebSocket` relies on it; contract frozen in `contracts/ws`).

pub mod contract;
pub mod dispatch;
pub mod protocol;
pub mod server;

pub use dispatch::Dispatcher;
pub use server::{Origins, ServerConfig, WsServer};
