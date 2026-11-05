//! Composición del agente de escritorio. `main.rs` solo arranca el runtime;
//! aquí vive el cableado, para poder probarlo en `tests/`.

pub mod config;
pub mod logging;
pub mod runtime;
pub mod scheduler;
pub mod token;

pub use runtime::{AgentDeps, UseCases, build_use_cases};
