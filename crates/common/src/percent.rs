//! Percent-encoding (RFC 3986 section 2.1).

use std::borrow::Cow;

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

/// Why [`decode_strict`] refused its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// A `%` with fewer than two bytes after it.
    #[error("truncated percent escape")]
    Truncated,
    /// A `%` followed by something other than two hex digits.
    #[error("invalid percent escape")]
    Invalid,
    /// The decoded bytes are not UTF-8.
    #[error("decoded text is not valid UTF-8")]
    Utf8,
}

fn nibble(byte: u8) -> Result<u8, DecodeError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(DecodeError::Invalid),
    }
}

/// The byte named by the two hex digits after the `%` at `percent`.
fn escape(bytes: &[u8], percent: usize) -> Result<u8, DecodeError> {
    match bytes.get(percent + 1..percent + 3) {
        Some(&[high, low]) => Ok(nibble(high)? << 4 | nibble(low)?),
        _ => Err(DecodeError::Truncated),
    }
}

fn decode_bytes(text: &str, plus_as_space: bool, strict: bool) -> Result<Vec<u8>, DecodeError> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let mut width = 1;
        match byte {
            b'%' => match escape(bytes, index) {
                Ok(decoded) => {
                    out.push(decoded);
                    width = 3;
                }
                Err(err) if strict => return Err(err),
                Err(_) => out.push(byte),
            },
            b'+' if plus_as_space => out.push(b' '),
            _ => out.push(byte),
        }
        index += width;
    }
    Ok(out)
}

/// Replace each `%XX` with its byte; a broken escape stays as written and `+` is left alone.
#[must_use]
pub fn decode_lenient(text: &str) -> Vec<u8> {
    // The lenient mode never fails.
    decode_bytes(text, false, false).unwrap_or_default()
}

/// [`decode_lenient`] as text: invalid UTF-8 becomes U+FFFD. `plus_as_space` reads `+` as a
/// space (HTML form encoding).
#[must_use]
pub fn decode_lossy(text: &str, plus_as_space: bool) -> String {
    let bytes = decode_bytes(text, plus_as_space, false).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Decode `%XX` escapes (and `+` as a space when `plus_as_space`), refusing broken input. Text
/// with nothing to decode is returned borrowed, so the common path never allocates.
///
/// # Errors
/// [`DecodeError`] for the first broken escape, or for a result that is not UTF-8.
pub fn decode_strict(text: &str, plus_as_space: bool) -> Result<Cow<'_, str>, DecodeError> {
    if !text
        .bytes()
        .any(|byte| byte == b'%' || (plus_as_space && byte == b'+'))
    {
        return Ok(Cow::Borrowed(text));
    }
    String::from_utf8(decode_bytes(text, plus_as_space, true)?)
        .map(Cow::Owned)
        .map_err(|_not_utf8| DecodeError::Utf8)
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

    /// Model names in a request path: only unreserved characters stay.
    #[test]
    fn encodes_path_segments() {
        assert_eq!(
            encode("models/gemini-2.5_pro~x:é", b""),
            "models%2Fgemini-2.5_pro~x%3A%C3%A9"
        );
    }

    /// Query and form decoding (the orchestration server and the sign-in redirect), plain
    /// lenient decoding (terminal directory reports, terminal and chat links).
    #[test]
    fn lossy_table() {
        for (input, plain, form) in [
            ("/a%20b/c%2Fd", "/a b/c/d", "/a b/c/d"),
            ("/a%20b%C3%A9", "/a bé", "/a bé"),
            ("a+b%2B", "a+b+", "a b+"),
            ("/100%", "/100%", "/100%"),
            ("/%zz", "/%zz", "/%zz"),
            ("%4", "%4", "%4"),
            ("%%41", "%A", "%A"),
            ("%+5", "%+5", "% 5"),
            ("%a\u{e9}", "%a\u{e9}", "%a\u{e9}"),
            ("%ff", "\u{fffd}", "\u{fffd}"),
        ] {
            assert_eq!(decode_lossy(input, false), plain, "{input}");
            assert_eq!(decode_lossy(input, true), form, "{input}");
        }
    }

    /// The launch URL, deep link and web app decoders.
    #[test]
    fn strict_table() {
        use DecodeError::{Invalid, Truncated, Utf8};
        for (input, plus, expected) in [
            ("Test%20Phone", true, Ok("Test Phone")),
            ("a+b", true, Ok("a b")),
            ("a+b", false, Ok("a+b")),
            ("%2e%2E", false, Ok("..")),
            ("%C3%A9", false, Ok("é")),
            ("%", false, Err(Truncated)),
            ("%4", false, Err(Truncated)),
            ("%zz", false, Err(Invalid)),
            ("%+5", false, Err(Invalid)),
            ("%a\u{e9}", false, Err(Invalid)),
            ("%ff", false, Err(Utf8)),
        ] {
            let got = decode_strict(input, plus);
            assert_eq!(got.as_deref().map_err(|err| *err), expected, "{input}");
        }
        assert!(matches!(
            decode_strict("/api/state", true),
            Ok(Cow::Borrowed(_))
        ));
        assert!(matches!(decode_strict("a+b", false), Ok(Cow::Borrowed(_))));
    }
}
