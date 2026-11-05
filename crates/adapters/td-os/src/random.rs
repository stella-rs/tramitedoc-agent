//! Generador aleatorio del sistema operativo.

use td_domain::ports::SecureRandom;
use td_domain::{DomainError, Result};

/// `getrandom`: `BCryptGenRandom`, `getentropy` o `getrandom(2)` según el SO.
pub struct OsRandom;

impl SecureRandom for OsRandom {
    fn fill(&self, buf: &mut [u8]) -> Result<()> {
        getrandom::fill(buf).map_err(|e| DomainError::internal(format!("generador aleatorio: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_distinct_buffers() {
        let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
        OsRandom.fill(&mut a).unwrap();
        OsRandom.fill(&mut b).unwrap();
        assert_ne!(a, b);
    }
}
