//! Random bytes for tokens, pairing codes and PKCE verifiers: the thread CSPRNG, seeded from
//! the operating system.

use rand::Rng as _;

/// `N` random bytes.
#[must_use]
pub fn bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    rand::rng().fill_bytes(&mut out);
    out
}

/// `count` random bytes as lowercase hex, `2 * count` characters.
#[must_use]
pub fn hex(count: usize) -> String {
    let mut out = vec![0u8; count];
    rand::rng().fill_bytes(&mut out);
    crate::hash::hex_encode(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_requested_length_and_differs_between_calls() {
        assert_eq!(hex(16).len(), 32);
        assert_ne!(bytes::<32>(), bytes::<32>());
    }
}
