//! Text encodings told apart by their byte order mark, so a file is written back the way it was
//! found. UTF-16 without a mark is not guessed at.

use std::io::Read;
use std::path::Path;

/// Longest marked file [`file_encoding`] checks whole; a longer one goes by its mark alone.
const CHECKED_BYTES: u64 = 8 * 1024 * 1024;

/// Text encoding of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    /// The byte order mark a file of this encoding starts with.
    #[must_use]
    pub const fn bom(self) -> &'static [u8] {
        match self {
            Self::Utf8 => &[],
            Self::Utf8Bom => &[0xEF, 0xBB, 0xBF],
            Self::Utf16Le => &[0xFF, 0xFE],
            Self::Utf16Be => &[0xFE, 0xFF],
        }
    }
}

/// Why bytes are not text in the encoding their mark names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("file is not valid UTF-8")]
    Utf8,
    #[error("file is not valid UTF-16")]
    Utf16,
}

/// The encoding named by the mark at the start of `bytes`; UTF-8 when there is none.
#[must_use]
pub fn detect(bytes: &[u8]) -> Encoding {
    [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be]
        .into_iter()
        .find(|encoding| bytes.starts_with(encoding.bom()))
        .unwrap_or_default()
}

/// The text of `bytes` without its mark. Strict, so that [`encode`] gives back the same bytes.
/// NUL characters are kept; whether they make a file binary is the caller's decision.
///
/// # Errors
///
/// Invalid UTF-8, or UTF-16 with an odd byte count or an unpaired surrogate.
pub fn decode(bytes: &[u8]) -> Result<(String, Encoding), DecodeError> {
    let encoding = detect(bytes);
    let body = &bytes[encoding.bom().len()..];
    let text = match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => std::str::from_utf8(body)
            .map_err(|_invalid| DecodeError::Utf8)?
            .to_owned(),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let (pairs, rest) = body.as_chunks::<2>();
            if !rest.is_empty() {
                return Err(DecodeError::Utf16);
            }
            let unit = if encoding == Encoding::Utf16Le {
                u16::from_le_bytes
            } else {
                u16::from_be_bytes
            };
            char::decode_utf16(pairs.iter().map(|pair| unit(*pair)))
                .collect::<Result<String, _>>()
                .map_err(|_unpaired| DecodeError::Utf16)?
        }
    };
    Ok((text, encoding))
}

/// `text` as the bytes of a file in `encoding`, mark included.
#[must_use]
pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    let mut bytes = encoding.bom().to_vec();
    match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => bytes.extend_from_slice(text.as_bytes()),
        Encoding::Utf16Le => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
        Encoding::Utf16Be => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
    }
    bytes
}

/// `text` as the bytes that replace a file of `encoding`. A mark the caller typed is not doubled.
#[must_use]
pub fn encode_over(text: &str, encoding: Encoding) -> Vec<u8> {
    let text = match encoding {
        Encoding::Utf8 => text,
        _ => text.strip_prefix('\u{feff}').unwrap_or(text),
    };
    encode(text, encoding)
}

/// The encoding a write over `path` keeps: that of the text there now, UTF-8 for a new,
/// unreadable or binary file.
#[must_use]
pub fn file_encoding(path: &Path) -> Encoding {
    let Ok(file) = std::fs::File::open(path) else {
        return Encoding::Utf8;
    };
    let mut bytes = Vec::new();
    let mut head = file.take(3);
    if head.read_to_end(&mut bytes).is_err() {
        return Encoding::Utf8;
    }
    let marked = detect(&bytes);
    if marked == Encoding::Utf8 {
        return marked;
    }
    let mut file = head.into_inner().take(CHECKED_BYTES);
    if file.read_to_end(&mut bytes).is_err() {
        return Encoding::Utf8;
    }
    if bytes.len() as u64 > CHECKED_BYTES {
        return marked;
    }
    match decode(&bytes) {
        Ok((text, encoding)) if !text.contains('\0') => encoding,
        _ => Encoding::Utf8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_encoding_round_trips_with_its_mark() {
        let text = "a😀é\r\nb\0";
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ] {
            let bytes = encode(text, encoding);
            assert_eq!(detect(&bytes), encoding);
            assert_eq!(decode(&bytes), Ok((text.to_owned(), encoding)));
        }
        assert_eq!(encode("a", Encoding::Utf16Be), [0xFE, 0xFF, 0, b'a']);
    }

    #[test]
    fn broken_input_is_refused_and_unmarked_utf16_is_not_guessed() {
        assert_eq!(decode(&[0xFF, 0xFE, b'a']), Err(DecodeError::Utf16));
        assert_eq!(decode(&[0xFF, 0xFE, 0x00, 0xD8]), Err(DecodeError::Utf16));
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, 0xFF]), Err(DecodeError::Utf8));
        assert_eq!(detect(&[b'a', 0, b'b', 0]), Encoding::Utf8);
    }
}
