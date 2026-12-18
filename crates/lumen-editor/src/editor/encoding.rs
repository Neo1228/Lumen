//! File encodings and line endings: what a file looked like on disk, so a save writes it back
//! the way it was found. The editor's buffer is always UTF-8 with `\n` line breaks.

use std::borrow::Cow;

/// Line ending of a file (the dominant one when a file mixes them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eol {
    #[default]
    Lf,
    Crlf,
    /// Classic Mac: lone `\r`.
    Cr,
}

impl Eol {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
            Self::Cr => "CR",
        }
    }
}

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
    pub const fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }
}

/// A file read into the editor's model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// Text with `\n` line breaks.
    pub text: String,
    pub encoding: Encoding,
    pub eol: Eol,
    /// For a file that mixes line endings: whether each line break was CRLF, in order.
    pub mixed: Option<Vec<bool>>,
}

/// Decode `bytes`. Fails with a reason for binary data and for text that is not valid UTF-8 /
/// UTF-16.
pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let (encoding, body) = match bytes {
        [0xFF, 0xFE, rest @ ..] => (Encoding::Utf16Le, rest),
        [0xFE, 0xFF, rest @ ..] => (Encoding::Utf16Be, rest),
        [0xEF, 0xBB, 0xBF, rest @ ..] => (Encoding::Utf8Bom, rest),
        other => (Encoding::Utf8, other),
    };
    let raw = match encoding {
        Encoding::Utf16Le | Encoding::Utf16Be => {
            if body.len() % 2 != 0 {
                return Err("file is not valid UTF-16".to_owned());
            }
            let units = body.as_chunks::<2>().0.iter().map(|pair| {
                if encoding == Encoding::Utf16Le {
                    u16::from_le_bytes(*pair)
                } else {
                    u16::from_be_bytes(*pair)
                }
            });
            Cow::Owned(
                char::decode_utf16(units)
                    .collect::<Result<String, _>>()
                    .map_err(|_invalid| "file is not valid UTF-16".to_owned())?,
            )
        }
        _ => {
            if body.contains(&0) {
                return Err("file contains NUL bytes".to_owned());
            }
            // Borrowed: `normalize_eols` makes the one owned copy.
            Cow::Borrowed(
                std::str::from_utf8(body)
                    .map_err(|_invalid| "file is not valid UTF-8".to_owned())?,
            )
        }
    };
    if raw.contains('\0') {
        return Err("file contains NUL bytes".to_owned());
    }
    let (text, eol, mixed) = normalize_eols(&raw);
    Ok(Decoded {
        text,
        encoding,
        eol,
        mixed,
    })
}

/// `\r\n` and lone `\r` (only in a file with no `\n`) become `\n`; report the dominant ending and,
/// when both CRLF and LF occur, each break's kind.
fn normalize_eols(raw: &str) -> (String, Eol, Option<Vec<bool>>) {
    if !raw.contains('\r') {
        return (raw.to_owned(), Eol::Lf, None);
    }
    if !raw.contains('\n') {
        return (raw.replace('\r', "\n"), Eol::Cr, None);
    }
    let mut text = String::with_capacity(raw.len());
    let mut kinds = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' if chars.peek() == Some(&'\n') => {
                chars.next();
                kinds.push(true);
                text.push('\n');
            }
            '\n' => {
                kinds.push(false);
                text.push('\n');
            }
            other => text.push(other),
        }
    }
    let crlf = kinds.iter().filter(|crlf| **crlf).count();
    let lf = kinds.len() - crlf;
    let eol = if crlf > lf { Eol::Crlf } else { Eol::Lf };
    let mixed = (crlf > 0 && lf > 0).then_some(kinds);
    (text, eol, mixed)
}

/// What the line breaks of `text` should be on disk. Without a mixed original every break is
/// `eol`. With one, breaks in the unchanged head and tail keep their original kind (matched by
/// line content) and new breaks take the dominant `eol`.
fn break_kinds(text: &str, original: &str, original_kinds: Option<&[bool]>, eol: Eol) -> Vec<bool> {
    let dominant = eol == Eol::Crlf;
    let breaks = text.matches('\n').count();
    let Some(kinds) = original_kinds else {
        return vec![dominant; breaks];
    };
    let new: Vec<&str> = text.split('\n').collect();
    let old: Vec<&str> = original.split('\n').collect();
    let prefix = new.iter().zip(&old).take_while(|(a, b)| a == b).count();
    let room = new.len().min(old.len()).saturating_sub(prefix);
    let suffix = new
        .iter()
        .rev()
        .zip(old.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    (0..breaks)
        .map(|k| {
            if k < prefix {
                kinds.get(k).copied().unwrap_or(dominant)
            } else if k + suffix >= new.len() {
                let at = k + old.len() - new.len();
                kinds.get(at).copied().unwrap_or(dominant)
            } else {
                dominant
            }
        })
        .collect()
}

/// Encode `text` for disk. `original` and `original_kinds` are the text as it was last read or
/// saved (LF-normalised) and its per-break kinds, for files that mix line endings.
pub fn encode(
    text: &str,
    encoding: Encoding,
    eol: Eol,
    original: &str,
    original_kinds: Option<&[bool]>,
) -> Vec<u8> {
    let kinds = break_kinds(text, original, original_kinds, eol);
    let mut out = String::with_capacity(text.len() + kinds.len());
    let mut index = 0;
    for ch in text.chars() {
        if ch == '\n' {
            if eol == Eol::Cr && original_kinds.is_none() {
                out.push('\r');
            } else if kinds.get(index).copied().unwrap_or(false) {
                out.push_str("\r\n");
            } else {
                out.push('\n');
            }
            index += 1;
        } else {
            out.push(ch);
        }
    }
    match encoding {
        Encoding::Utf8 => out.into_bytes(),
        Encoding::Utf8Bom => {
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(out.as_bytes());
            bytes
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let little = encoding == Encoding::Utf16Le;
            let mut bytes = if little {
                vec![0xFF, 0xFE]
            } else {
                vec![0xFE, 0xFF]
            };
            for unit in out.encode_utf16() {
                bytes.extend_from_slice(&if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
            bytes
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
        let decoded = decode(bytes).unwrap_or_else(|e| panic!("{e}"));
        let edited = edit(&decoded.text);
        encode(
            &edited,
            decoded.encoding,
            decoded.eol,
            &decoded.text,
            decoded.mixed.as_deref(),
        )
    }

    #[test]
    fn crlf_files_keep_crlf_and_the_buffer_is_lf() {
        let decoded = decode(b"a\r\nb\r\n").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            (decoded.text.as_str(), decoded.eol, decoded.mixed.is_none()),
            ("a\nb\n", Eol::Crlf, true)
        );
        assert_eq!(
            round(b"a\r\nb\r\n", |t| t.replace("b", "b\nc")),
            b"a\r\nb\r\nc\r\n"
        );
        assert_eq!(
            decode(b"a\rb\r").map(|d| (d.text, d.eol)),
            Ok(("a\nb\n".to_owned(), Eol::Cr))
        );
        assert_eq!(round(b"a\rb\r", |t| t.to_owned()), b"a\rb\r");
    }

    #[test]
    fn mixed_endings_survive_an_edit_in_the_middle() {
        let original = b"one\r\ntwo\nthree\r\nfour\nfive\r\n";
        let decoded = decode(original).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            decoded.mixed.as_deref(),
            Some(&[true, false, true, false, true][..])
        );
        assert_eq!(
            round(original, |t| t.to_owned()),
            original,
            "unchanged text is byte-identical"
        );
        // Edit a middle line: head and tail keep their own endings.
        assert_eq!(
            round(original, |t| t.replace("three", "THREE")),
            b"one\r\ntwo\nTHREE\r\nfour\nfive\r\n"
        );
        // A new line in the middle takes the dominant ending (CRLF here: 3 of 5).
        assert_eq!(
            round(original, |t| t.replace("two\n", "two\nnew\n")),
            b"one\r\ntwo\nnew\r\nthree\r\nfour\nfive\r\n"
        );
        // Deleting the first line keeps the tail's endings.
        assert_eq!(
            round(original, |t| t.replacen("one\n", "", 1)),
            b"two\nthree\r\nfour\nfive\r\n"
        );
    }

    #[test]
    fn boms_and_utf16_round_trip_including_surrogate_pairs() {
        assert_eq!(
            round(b"\xEF\xBB\xBFhi\n", |t| format!("{t}x")),
            b"\xEF\xBB\xBFhi\nx"
        );
        let text = "a😀é\nb";
        let le = encode(text, Encoding::Utf16Le, Eol::Lf, "", None);
        assert_eq!(&le[..2], &[0xFF, 0xFE]);
        assert_eq!(
            decode(&le).map(|d| (d.text, d.encoding)),
            Ok((text.to_owned(), Encoding::Utf16Le))
        );
        let be = encode(text, Encoding::Utf16Be, Eol::Crlf, "", None);
        assert_eq!(
            decode(&be).map(|d| (d.text, d.encoding, d.eol)),
            Ok((text.to_owned(), Encoding::Utf16Be, Eol::Crlf))
        );
        assert_eq!(round(&le, |t| t.to_owned()), le);
    }

    #[test]
    fn binary_and_broken_text_are_refused_with_a_reason() {
        assert_eq!(
            decode(b"ab\0cd").err().as_deref(),
            Some("file contains NUL bytes")
        );
        assert_eq!(
            decode(b"\xFF\xFEa").err().as_deref(),
            Some("file is not valid UTF-16")
        );
        assert_eq!(
            decode(b"\xFF\xFE\x00\xD8\x00\x00").err().as_deref(),
            Some("file is not valid UTF-16"),
            "lone surrogate"
        );
        assert_eq!(
            decode(b"caf\xE9").err().as_deref(),
            Some("file is not valid UTF-8")
        );
        assert_eq!(decode(b"").map(|d| d.text), Ok(String::new()));
    }
}
