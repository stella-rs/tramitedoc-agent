//! Sellos visibles (sin I/O): la caja de cada tipo de sello (como
//! `stamper/injector.py`) y su apariencia como Form XObject.

pub mod bounds;
pub mod data;
pub mod metrics;
pub mod render;
pub mod textwrap;

pub use bounds::{StampBounds, calculate, membrete};
pub use data::StampData;
