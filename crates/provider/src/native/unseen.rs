//! The sides of a file change a card cannot draw: binary content, and text too large to diff.
//! What is known of them instead (type, size, SHA-256) goes on the card, and allowing such a
//! change takes a separate acknowledgement that names the file.

use std::io::Read;
use std::path::Path;

use lumen_common::hash::sha256_hex;
use lumen_common::text_encoding::{self, Encoding};

use crate::images::image_media_type;
use crate::types::{UnseenSide, UnseenWhy};

/// Largest side of a file change that is diffed; a larger one cannot be shown.
pub(crate) const PREVIEW_TEXT_LIMIT: u64 = 8 * 1024 * 1024;
/// Largest file read whole to hash it.
const HASH_LIMIT: u64 = 256 * 1024 * 1024;
/// Bytes read to tell what a file is when it is too large to read whole.
const SNIFF_BYTES: u64 = 8 * 1024;

/// One side of a file change.
pub(crate) enum Content {
    /// The file does not exist on this side.
    Absent,
    /// Text a card can page through.
    Text(String),
    /// Text of a file that starts with a byte order mark, without the mark.
    Encoded(String, Encoding),
    /// Content no card can draw.
    Opaque {
        why: UnseenWhy,
        media: &'static str,
        /// `None` when nothing could be read.
        facts: Option<UnseenSide>,
    },
}

impl Content {
    /// The content of `bytes`.
    pub(crate) fn of_bytes(bytes: Vec<u8>) -> Self {
        let why = match text_encoding::decode(&bytes) {
            Ok((text, encoding)) if !text.contains('\0') => {
                if bytes.len() as u64 > PREVIEW_TEXT_LIMIT {
                    UnseenWhy::TooLarge
                } else if encoding == Encoding::Utf8 {
                    return Self::Text(text);
                } else {
                    return Self::Encoded(text, encoding);
                }
            }
            _ => UnseenWhy::Binary,
        };
        Self::opaque(why, &bytes)
    }

    fn opaque(why: UnseenWhy, bytes: &[u8]) -> Self {
        Self::Opaque {
            why,
            media: media_type(bytes, why),
            facts: Some(facts(bytes)),
        }
    }

    /// The content of the file at `path` as it is now.
    pub(crate) fn read(path: &Path) -> Self {
        let unreadable = Self::Opaque {
            why: UnseenWhy::Unreadable,
            media: "",
            facts: None,
        };
        let meta = match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::Absent,
            _ => return unreadable,
        };
        let size = meta.len();
        if size <= PREVIEW_TEXT_LIMIT {
            return std::fs::read(path).map_or(unreadable, Self::of_bytes);
        }
        let Ok(file) = std::fs::File::open(path) else {
            return unreadable;
        };
        let mut head = Vec::new();
        if file.take(SNIFF_BYTES).read_to_end(&mut head).is_err() {
            return unreadable;
        }
        // UTF-16 text has NUL bytes, so its mark has to be looked at first.
        let utf16 = matches!(
            text_encoding::detect(&head),
            Encoding::Utf16Le | Encoding::Utf16Be
        );
        let why = if head.contains(&0) && !utf16 {
            UnseenWhy::Binary
        } else {
            UnseenWhy::TooLarge
        };
        let sha256 = (size <= HASH_LIMIT)
            .then(|| std::fs::read(path).ok())
            .flatten()
            .map(|bytes| sha256_hex(&bytes))
            .unwrap_or_default();
        Self::Opaque {
            why,
            media: media_type(&head, why),
            facts: Some(UnseenSide { size, sha256 }),
        }
    }

    /// The text of a side that is shown; `None` for an absent or undrawable one.
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::Encoded(text, _) => Some(text),
            _ => None,
        }
    }

    /// How the file of this side is encoded; UTF-8 when it has no text.
    pub(crate) fn encoding(&self) -> Encoding {
        match self {
            Self::Encoded(_, encoding) => *encoding,
            _ => Encoding::Utf8,
        }
    }

    /// Size and hash of this side, when it exists and could be read.
    pub(crate) fn facts(&self) -> Option<UnseenSide> {
        match self {
            Self::Absent => None,
            Self::Text(text) => Some(facts(text.as_bytes())),
            Self::Encoded(text, encoding) => Some(facts(&text_encoding::encode(text, *encoding))),
            Self::Opaque { facts, .. } => facts.clone(),
        }
    }
}

fn facts(bytes: &[u8]) -> UnseenSide {
    UnseenSide {
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes),
    }
}

/// The media type the first bytes of a file say it has.
fn media_type(bytes: &[u8], why: UnseenWhy) -> &'static str {
    const MAGIC: [(&[u8], &str); 8] = [
        (b"%PDF-", "application/pdf"),
        (b"PK\x03\x04", "application/zip"),
        (&[0x1f, 0x8b], "application/gzip"),
        (b"\x7fELF", "application/x-elf"),
        (&[0xcf, 0xfa, 0xed, 0xfe], "application/x-mach-binary"),
        (b"MZ", "application/x-msdownload"),
        (b"\0asm", "application/wasm"),
        (b"SQLite format 3\0", "application/vnd.sqlite3"),
    ];
    if let Some(media) = image_media_type(bytes) {
        return media;
    }
    if let Some((_, media)) = MAGIC.iter().find(|(magic, _)| bytes.starts_with(magic)) {
        return media;
    }
    if why == UnseenWhy::TooLarge {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;

    use super::*;

    fn kind(content: &Content) -> Option<(UnseenWhy, &str)> {
        match content {
            Content::Opaque { why, media, .. } => Some((*why, media)),
            _ => None,
        }
    }

    #[test]
    fn binary_large_and_missing_files_are_told_apart() {
        let dir = TestDir::with_prefix("lumen-unseen", "kinds");
        let png = dir.join("a.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\0\0\0").expect("write");
        let large = dir.join("large.txt");
        let bytes = vec![b'x'; PREVIEW_TEXT_LIMIT as usize + 1];
        std::fs::write(&large, &bytes).expect("write");
        let plain = dir.join("a.txt");
        std::fs::write(&plain, "one\n").expect("write");

        let read = Content::read(&png);
        assert_eq!(kind(&read), Some((UnseenWhy::Binary, "image/png")));
        assert_eq!(read.facts().map(|side| side.size), Some(11));
        let read = Content::read(&large);
        assert_eq!(kind(&read), Some((UnseenWhy::TooLarge, "text/plain")));
        assert_eq!(
            read.facts().map(|side| side.sha256),
            Some(sha256_hex(&bytes))
        );
        assert_eq!(Content::read(&plain).text(), Some("one\n"));
        assert!(matches!(Content::read(&dir.join("none")), Content::Absent));
        assert_eq!(
            kind(&Content::of_bytes(vec![0xff, 0xfe, b'a'])),
            Some((UnseenWhy::Binary, "application/octet-stream"))
        );
    }

    #[test]
    fn a_write_over_a_binary_file_does_not_read_as_a_new_file() {
        // Tools resolve against the canonical workspace root (`/tmp` is a link on macOS).
        let dir = TestDir::with_prefix("lumen-unseen", "native").canonical();
        std::fs::write(dir.join("logo.bin"), b"\0\x01\x02").expect("write");
        let args = serde_json::json!({"path": "logo.bin", "content": "text\n"});
        let preview =
            crate::native::fs_tools::preview_write_or_replace(&dir, "write_file", &args, false)
                .expect("preview")
                .expect("a change");
        assert_eq!(preview.files[0].kind, crate::types::ChangeKind::Modified);
        assert!(preview.files[0].unseen.is_some());
    }
}
