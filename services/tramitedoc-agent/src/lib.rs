//! Desktop agent composition; `main.rs` only starts the runtime, the wiring lives here so `tests/` can exercise it.

pub mod config;
pub mod env;
pub mod logging;
pub mod policy;
pub mod runtime;
pub mod scheduler;
pub mod token;
pub mod update;

pub use runtime::{AgentDeps, UseCases, build_use_cases};
