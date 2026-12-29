//! FNV-1a hashing for cache keys (text content, backdrop geometry).
//!
//! Keys are compared by hash plus length, so a collision would reuse another
//! string's measurement; 64 bits keep that out of reach for UI-sized working sets.

use std::hash::BuildHasherDefault;

/// Hasher state of the text and texture maps, looked up several times per item and frame.
pub(crate) type KeyState = BuildHasherDefault<lumen_input::KeyHasher>;

const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a over `bytes`.
pub(crate) fn fnv_bytes(bytes: &[u8]) -> u64 {
    bytes.iter().fold(OFFSET, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(PRIME)
    })
}

/// Start value for [`fnv_mix`] chains.
pub(crate) const fn fnv_start() -> u64 {
    OFFSET
}

/// Fold the little-endian bytes of `value` into `hash`.
pub(crate) fn fnv_mix(hash: u64, value: u64) -> u64 {
    value.to_le_bytes().iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(PRIME)
    })
}
