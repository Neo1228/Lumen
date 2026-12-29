//! The one comparison for secrets (tokens, pairing codes, signatures): its time depends on the
//! lengths only, never on where the bytes first differ.

/// Whether `left` and `right` hold the same bytes, in time that depends only on their lengths.
///
/// Every byte pair is folded into one difference mask and the mask goes through
/// [`std::hint::black_box`], so the compiler cannot turn the loop back into an early exit.
#[must_use]
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let diff = left
        .iter()
        .zip(right)
        .fold(0u8, |diff, (a, b)| std::hint::black_box(diff | (a ^ b)));
    std::hint::black_box(diff) == 0
}

#[cfg(test)]
mod tests {
    use super::constant_time_eq;

    #[test]
    fn equal_bytes_match_and_any_difference_does_not() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(constant_time_eq(b"", b""));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"xbc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"", b"a"));
    }
}
