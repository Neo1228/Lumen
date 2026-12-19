//! Minimal standard base64 decoder for `.tiktoken` vocabulary lines (std only).

/// Decode one standard base64 string (with optional `=` padding).
pub(crate) fn decode(input: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err("base64 length is not a multiple of four");
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let mut index = 0;
    while index < bytes.len() {
        let chunk = bytes
            .get(index..index + 4)
            .ok_or("truncated base64 chunk")?;
        let a = value(chunk[0])?;
        let b = value(chunk[1])?;
        let c = chunk[2];
        let d = chunk[3];
        out.push((a << 2) | (b >> 4));
        if c == b'=' {
            if d != b'=' {
                return Err("invalid base64 padding");
            }
        } else {
            let c = value(c)?;
            out.push((b << 4) | (c >> 2));
            if d == b'=' {
                // Final quantum carries two bytes.
            } else {
                let d = value(d)?;
                out.push((c << 6) | d);
            }
        }
        index += 4;
    }
    Ok(out)
}

fn value(byte: u8) -> Result<u8, &'static str> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("invalid base64 character"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_padded_and_unpadded_quanta() {
        assert_eq!(decode("").unwrap(), b"");
        assert_eq!(decode("Zg==").unwrap(), b"f");
        assert_eq!(decode("Zm8=").unwrap(), b"fo");
        assert_eq!(decode("Zm9v").unwrap(), b"foo");
        assert_eq!(decode("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        // Every byte value round-trips through the alphabet.
        assert_eq!(
            decode("AAECAwQFBgcICQoLDA0ODw==").unwrap(),
            (0u8..16).collect::<Vec<_>>()
        );
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(decode("abc").is_err());
        assert!(decode("****").is_err());
        assert!(decode("Z===").is_err());
        assert!(decode("Zg=A").is_err());
    }
}
