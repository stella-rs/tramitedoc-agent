//! Peruvian DNIe over PC/SC (`signature/dnie/*.py`); APDU logic runs over [`CardTransport`] (simulated in tests, [`pcsc_card::PcscCard`] for real).

pub mod apdu;
pub mod pcsc_card;
#[cfg(feature = "test-util")]
pub mod sim;
pub mod store;

pub use apdu::{CardTransport, DnieVersion};
pub use store::DnieStore;
