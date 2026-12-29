//! Percent-encoding (RFC 3986 section 2.1).

/// Encode every byte of `text` that is neither unreserved (letters, digits, `-._~`) nor in `keep`.
#[must_use]
pub fn encode(text: &str, keep: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

/// Replace each `%XX` with its byte; a broken escape stays as written and `+` is left alone.
#[must_use]
pub fn decode_lenient(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = char::from(bytes[index + 1]).to_digit(16);
            let low = char::from(bytes[index + 2]).to_digit(16);
            if let (Some(high), Some(low)) = (high, low)
                && let Ok(byte) = u8::try_from(high * 16 + low)
            {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_reserved_bytes_and_honours_keep() {
        assert_eq!(encode("a b/c~é", b""), "a%20b%2Fc~%C3%A9");
        assert_eq!(encode("a b/c:d", b"/:"), "a%20b/c:d");
    }

    #[test]
    fn decodes_escapes_and_keeps_broken_ones() {
        assert_eq!(decode_lenient("a%20b+%2f"), b"a b+/");
        assert_eq!(decode_lenient("100%"), b"100%");
        assert_eq!(decode_lenient("%+f%zz"), b"%+f%zz");
    }
}
