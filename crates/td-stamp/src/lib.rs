//! Visible stamps (no I/O): each stamp type's box (like `stamper/injector.py`) and its Form XObject appearance.

pub mod bounds;
pub mod data;
pub mod label;
pub mod metrics;
pub mod render;
pub mod textwrap;

pub use bounds::{StampBounds, calculate, membrete};
pub use data::{StampData, StampStyle};
