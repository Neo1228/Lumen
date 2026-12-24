//! Token, pairing-code and identifier generation, plus token hashing and comparison.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Read;

use lumen_core::hash::hex_encode;
use sha2::{Digest, Sha256};

use crate::pwa::store::sanitize_name;
use crate::pwa::types::PairedDevice;

/// `N` random bytes from the OS. Falls back to std's per-process random hasher keys (seeded from
/// the OS on every platform) when `/dev/urandom` is unavailable, e.g. on Windows.
pub(crate) fn random_array<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom")
        && file.read_exact(&mut out).is_ok()
    {
        return out;
    }
    for chunk in out.chunks_mut(8) {
        let word = RandomState::new().build_hasher().finish().to_le_bytes();
        for (slot, byte) in chunk.iter_mut().zip(word) {
            *slot = byte;
        }
    }
    out
}

/// A six-digit one-time pairing code.
pub(crate) fn pairing_code() -> String {
    let value = u64::from_le_bytes(random_array::<8>()) % 1_000_000;
    format!("{value:06}")
}

/// The one-time secret a pairing QR code carries: 128 bits, too long to guess.
pub(crate) fn pairing_secret() -> String {
    hex_encode(&random_array::<16>())
}

/// Storage form of a device token: lowercase hex SHA-256 (64 chars).
pub(crate) fn hash_token(token: &str) -> String {
    hex_encode(&Sha256::digest(token.as_bytes()))
}

/// The pre-SHA-256 storage form (16 hex chars of FNV-1a-64). Only used to recognise devices
/// paired by older builds; see [`TokenHashes::matches`].
fn legacy_hash_token(token: &str) -> String {
    format!("{:016x}", lumen_core::textutil::fnv1a64(token.as_bytes()))
}

/// How a stored hash relates to a presented token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HashMatch {
    No,
    Current,
    /// Matches the legacy FNV form: valid once, then rewritten as SHA-256.
    Legacy,
}

/// Both hash forms of one presented token, computed once per request.
pub(crate) struct TokenHashes {
    current: String,
    legacy: String,
}

impl TokenHashes {
    /// SHA-256 form: what a migrated or newly paired device stores.
    pub(crate) fn current(&self) -> &str {
        &self.current
    }

    pub(crate) fn of(token: &str) -> Self {
        Self {
            current: hash_token(token),
            legacy: legacy_hash_token(token),
        }
    }

    /// Compare against a stored hash in constant time. Forms are told apart by length, and a
    /// 64-char (SHA-256) entry is never compared against the weak legacy form.
    pub(crate) fn matches(&self, stored: &str) -> HashMatch {
        let (expected, hit) = if stored.len() == self.current.len() {
            (&self.current, HashMatch::Current)
        } else {
            (&self.legacy, HashMatch::Legacy)
        };
        if constant_time_eq(expected.as_bytes(), stored.as_bytes()) {
            hit
        } else {
            HashMatch::No
        }
    }
}

/// Comparison whose time depends only on the lengths, not on where the bytes differ.
pub(crate) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

/// A fresh device: its secret token (64 hex chars, returned once) and the record to store.
pub(crate) fn issue_device(name: &str) -> (String, PairedDevice) {
    let token = hex_encode(&random_array::<32>());
    let now = lumen_core::timeutil::now_secs();
    let device = PairedDevice {
        id: hex_encode(&random_array::<16>()),
        name: sanitize_name(name),
        token_hash: hash_token(&token),
        created_unix: now,
        last_seen_unix: now,
    };
    (token, device)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_compares_content_and_length() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn random_arrays_differ_and_pairing_codes_are_six_digits() {
        assert_ne!(random_array::<32>(), random_array::<32>());
        for _ in 0..50 {
            let code = pairing_code();
            assert_eq!(code.len(), 6, "{code}");
            assert!(code.bytes().all(|b| b.is_ascii_digit()), "{code}");
        }
    }

    #[test]
    fn issued_devices_hash_their_token() {
        let (token, device) = issue_device("  Phone\u{7} ");
        assert_eq!(token.len(), 64);
        assert_eq!(device.id.len(), 32);
        assert_eq!(device.name, "Phone");
        assert_eq!(device.token_hash, hash_token(&token));
        assert_eq!(device.token_hash.len(), 64);
        let (other, _) = issue_device("x");
        assert_ne!(token, other);
    }

    #[test]
    fn token_hash_is_sha256_hex() {
        // Persisted device files hold these hashes; changing the function would unpair every phone.
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash_token("").len(), 64);
    }

    #[test]
    fn legacy_hash_keeps_its_old_vectors() {
        assert_eq!(legacy_hash_token(""), "cbf29ce484222325");
        assert_eq!(legacy_hash_token("a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn hashes_match_by_form_and_never_cross_forms() {
        let hashes = TokenHashes::of("tok");
        assert_eq!(hashes.matches(&hash_token("tok")), HashMatch::Current);
        assert_eq!(hashes.matches(&legacy_hash_token("tok")), HashMatch::Legacy);
        assert_eq!(hashes.matches(&hash_token("other")), HashMatch::No);
        assert_eq!(hashes.matches(&legacy_hash_token("other")), HashMatch::No);
        assert_eq!(hashes.matches(""), HashMatch::No);
        assert_eq!(hashes.matches("x"), HashMatch::No);
        // A SHA-256-length entry that is not the SHA-256 never falls back to the legacy compare.
        let padded = format!("{}{}", legacy_hash_token("tok"), "0".repeat(48));
        assert_eq!(hashes.matches(&padded), HashMatch::No);
    }
}
