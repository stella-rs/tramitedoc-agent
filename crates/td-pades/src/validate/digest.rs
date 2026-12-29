//! Digest of the signed bytes, sharing the work between the signatures of one document.

use sha2::{Digest, Sha256};
use td_x509::verify::Hash;

/// Each signature covers the file from its start: with several of them (one per page, several
/// signers) the common beginning is hashed once instead of once per signature.
pub(super) struct SignedDigests<'a> {
    bytes: &'a [u8],
    /// SHA-256 state after `bytes[..at]`.
    prefix: Sha256,
    at: usize,
}

impl<'a> SignedDigests<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            prefix: Sha256::new(),
            at: 0,
        }
    }

    /// Digest of `bytes[..gap]` followed by `bytes[from..to]`; `None` if a range is not in the file.
    pub fn digest(&mut self, hash: Hash, gap: usize, from: usize, to: usize) -> Option<Vec<u8>> {
        let (head, tail) = (self.bytes.get(..gap)?, self.bytes.get(from..to)?);
        if hash != Hash::Sha256 {
            return Some(hash.digest_parts(&[head, tail]));
        }
        if gap < self.at {
            (self.prefix, self.at) = (Sha256::new(), 0);
        }
        self.prefix.update(&head[self.at..]);
        self.at = gap;
        Some(self.prefix.clone().chain_update(tail).finalize().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any order of ranges gives the digest of the plain concatenation.
    #[test]
    fn same_as_hashing_each_signature_apart() {
        let file: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let mut digests = SignedDigests::new(&file);
        for (gap, from, to) in [
            (100, 200, 900),
            (1000, 1100, 5000),
            (50, 60, 70),
            (0, 0, 5000),
        ] {
            for hash in [Hash::Sha256, Hash::Sha512] {
                assert_eq!(
                    digests.digest(hash, gap, from, to).unwrap(),
                    hash.digest_parts(&[&file[..gap], &file[from..to]])
                );
            }
        }
    }

    #[test]
    fn ranges_outside_the_file_have_no_digest() {
        let mut digests = SignedDigests::new(b"0123456789");
        assert!(digests.digest(Hash::Sha256, 11, 0, 5).is_none());
        assert!(digests.digest(Hash::Sha256, 5, 8, 11).is_none());
        assert!(digests.digest(Hash::Sha256, 5, 8, 7).is_none());
    }
}
