//! Standard padded base64 (RFC 4648 section 4), shared so every crate encodes and rejects alike.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` as padded base64.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0u32, |acc, (i, &byte)| {
            acc | u32::from(byte) << (16 - 8 * i)
        });
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(bits >> (18 - 6 * i) & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Why [`decode_checked`] refused its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// The length without whitespace is not a multiple of four.
    #[error("invalid base64 length {0} (must be a multiple of 4)")]
    Length(usize),
    /// `=` somewhere other than the end of the last group, or more than two of them.
    #[error("invalid base64 padding")]
    Padding,
    /// A byte outside the standard alphabet.
    #[error("invalid base64 character {0:?}")]
    Character(char),
}

/// Strict decode: ASCII whitespace is ignored, the length must be a multiple of four and `=` may
/// only close the last group (at most two).
///
/// # Errors
/// [`DecodeError`] names the first rule the input breaks.
pub fn decode_checked(text: &str) -> Result<Vec<u8>, DecodeError> {
    let clean: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err(DecodeError::Length(clean.len()));
    }
    let groups = clean.len() / 4;
    let mut out = Vec::with_capacity(groups * 3);
    for (index, group) in clean.as_chunks::<4>().0.iter().enumerate() {
        let pad = group.iter().rev().take_while(|&&byte| byte == b'=').count();
        if pad > 2 || (pad > 0 && index + 1 != groups) {
            return Err(DecodeError::Padding);
        }
        let mut bits = 0u32;
        for &byte in &group[..4 - pad] {
            let six = value(byte).ok_or(DecodeError::Character(char::from(byte)))?;
            bits = bits << 6 | u32::from(six);
        }
        bits <<= 6 * pad;
        out.extend_from_slice(&bits.to_be_bytes()[1..4 - pad]);
    }
    Ok(out)
}

/// Decode unpadded or loosely padded text, as terminals and release tooling send it: ASCII
/// whitespace is ignored, the length is free (leftover bits are dropped) and nothing but `=` or
/// whitespace may follow the first `=`.
///
/// # Errors
/// [`DecodeError::Character`] for a byte outside the alphabet, [`DecodeError::Padding`] for data
/// after `=`.
pub fn decode_lenient(text: &[u8]) -> Result<Vec<u8>, DecodeError> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut buffer, mut bits, mut padded) = (0u32, 0u8, false);
    for &byte in text {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padded = true;
            continue;
        }
        if padded {
            return Err(DecodeError::Padding);
        }
        let six = value(byte).ok_or(DecodeError::Character(char::from(byte)))?;
        buffer = buffer << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            let [.., low] = (buffer >> bits).to_be_bytes();
            out.push(low);
        }
    }
    Ok(out)
}

/// [`decode_checked`] for callers that only need to know whether the input was valid.
#[must_use]
pub fn decode(text: &str) -> Option<Vec<u8>> {
    decode_checked(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_the_rfc_4648_vectors() {
        for (raw, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(raw.as_bytes()), text);
            assert_eq!(decode(text).as_deref(), Some(raw.as_bytes()));
        }
        assert_eq!(decode("Zm9v\nYmFy\n").as_deref(), Some(&b"foobar"[..]));
    }

    #[test]
    fn errors_name_the_broken_rule() {
        let text = |input| decode_checked(input).map_err(|err| err.to_string());
        assert_eq!(
            text("Zg="),
            Err("invalid base64 length 3 (must be a multiple of 4)".to_owned())
        );
        assert_eq!(text("Z==="), Err("invalid base64 padding".to_owned()));
        assert_eq!(text("Zm9*"), Err("invalid base64 character '*'".to_owned()));
    }

    #[test]
    fn rejects_malformed_input() {
        for text in ["Zg=", "Z===", "====", "Zg==Zg==", "Z=g=", "Zm9*"] {
            assert_eq!(decode(text), None, "{text}");
        }
    }

    /// Message images and notebook pictures use the strict decoder.
    #[test]
    fn strict_table() {
        for (input, expected) in [
            ("aGVsbG8=", Some(&b"hello"[..])),
            ("aGVs\nbG8=\n", Some(b"hello")),
            ("Zg==Zg==", None),
            ("Zg", None),
            ("not base64!", None),
        ] {
            assert_eq!(decode(input).as_deref(), expected, "{input}");
        }
    }

    /// Terminal images and status reports, and update signatures.
    #[test]
    fn lenient_table() {
        for (input, expected) in [
            ("Zm9v", Ok(&b"foo"[..])),
            ("Zg", Ok(b"f")),
            ("Zg=", Ok(b"f")),
            ("Zg=====", Ok(b"f")),
            (" Z g = = \n", Ok(b"f")),
            ("Zm9vZ", Ok(b"foo")),
            ("Zh==", Ok(b"f")),
            ("Zg==Zg", Err(DecodeError::Padding)),
            ("Zm9*", Err(DecodeError::Character('*'))),
        ] {
            let got = decode_lenient(input.as_bytes());
            assert_eq!(got.as_deref().map_err(|err| *err), expected, "{input}");
        }
    }
}
