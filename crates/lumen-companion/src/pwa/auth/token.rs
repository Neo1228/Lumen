//! Token, pairing-code and identifier generation, plus token hashing and comparison.

use lumen_common::random;
use lumen_common::secrets::constant_time_eq;

use crate::pwa::store::sanitize_name;
use crate::pwa::types::PairedDevice;

/// A six-digit one-time pairing code.
pub(crate) fn pairing_code() -> String {
    let value = u64::from_le_bytes(random::bytes::<8>()) % 1_000_000;
    format!("{value:06}")
}

/// The one-time secret a pairing QR code carries: 128 bits, too long to guess.
pub(crate) fn pairing_secret() -> String {
    random::hex(16)
}

/// Storage form of a device token: lowercase hex SHA-256 (64 chars).
pub(crate) fn hash_token(token: &str) -> String {
    lumen_common::hash::sha256_hex(token.as_bytes())
}

/// The hash of one presented token, computed once per request.
pub(crate) struct TokenHash(String);

impl TokenHash {
    pub(crate) fn of(token: &str) -> Self {
        Self(hash_token(token))
    }

    /// Compare against a stored hash in constant time.
    pub(crate) fn matches(&self, stored: &str) -> bool {
        constant_time_eq(self.0.as_bytes(), stored.as_bytes())
    }
}

/// Whether `stored` has the form [`hash_token`] writes. Anything else can never sign in.
pub(crate) fn is_token_hash(stored: &str) -> bool {
    stored.len() == 64
        && stored
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A fresh device: its secret token (64 hex chars, returned once) and the record to store.
pub(crate) fn issue_device(name: &str) -> (String, PairedDevice) {
    let token = random::hex(32);
    let now = lumen_core::timeutil::now_secs();
    let device = PairedDevice {
        id: random::hex(16),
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
        assert_ne!(random::bytes::<32>(), random::bytes::<32>());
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
    fn only_the_sha256_of_the_token_matches() {
        let hash = TokenHash::of("tok");
        assert!(hash.matches(&hash_token("tok")));
        assert!(!hash.matches(&hash_token("other")));
        assert!(!hash.matches(""));
        // The 64-bit hash of the right token, as is and padded to the length of a SHA-256.
        let weak = format!("{:016x}", lumen_core::textutil::fnv1a64(b"tok"));
        assert!(!hash.matches(&weak));
        assert!(!hash.matches(&format!("{weak}{}", "0".repeat(48))));
    }

    #[test]
    fn a_stored_hash_is_sixty_four_lowercase_hex_digits() {
        assert!(is_token_hash(&hash_token("tok")));
        for other in ["", "cbf29ce484222325", &"g".repeat(64), &"A".repeat(64)] {
            assert!(!is_token_hash(other), "{other}");
        }
    }
}
