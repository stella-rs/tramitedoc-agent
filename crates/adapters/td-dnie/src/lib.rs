//! DNIe peruano por PC/SC (`signature/dnie/*.py`).
//!
//! La lógica APDU trabaja sobre [`CardTransport`], así que se prueba con una
//! tarjeta simulada; [`pcsc_card::PcscCard`] es la implementación real.

pub mod apdu;
pub mod pcsc_card;
#[cfg(feature = "test-util")]
pub mod sim;
pub mod store;

pub use apdu::{CardTransport, DnieVersion};
pub use store::DnieStore;
