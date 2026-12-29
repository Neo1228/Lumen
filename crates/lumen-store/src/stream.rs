//! Streaming encode of the session store and the recovery log.
//!
//! The transcripts dominate the store (tens of MiB for a long session). Building the file as one
//! `String` means holding another full copy of them next to the cached per-session blobs, and a
//! second copy for the log checkpoint. Instead the save encodes everything *but* the sessions
//! array into a small [`Splice`] (`head` and `tail`) and streams `head`, the sessions, `tail` into
//! the file: resident blobs are shared pointers ([`Blob::Resident`]), cold transcripts are copied
//! from their spill file ([`Blob::Spilled`]) one at a time. Peak memory of a save is the blobs the
//! cache holds anyway, plus a copy buffer.
//!
//! The bytes are the ones `serde_json` produces for the whole value with the sessions as one
//! pre-encoded raw array (the golden fixture and `splice_matches_the_whole_value_encoding` pin
//! that): `"sessions": [s1,s2,...]` on one line, compact, even in the pretty-printed store.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

/// A session's compact JSON text, already produced (and validated) by `serde_json`. Holding the
/// text directly skips `RawValue::from_string`'s second full JSON scan over a multi-MiB transcript.
#[derive(Debug)]
pub struct JsonText(Box<str>);

impl JsonText {
    pub fn new(text: String) -> Self {
        Self(text.into_boxed_str())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn byte_len(&self) -> usize {
        self.0.len()
    }
}

/// One session's JSON, not necessarily in memory.
#[derive(Clone, Debug)]
pub enum Blob {
    /// Shared with the cache (a pointer to the boxed JSON: handing a save over copies nothing).
    Resident(Arc<JsonText>),
    /// The JSON is in this file (a cold transcript); `len` is the length it was written with.
    Spilled { path: PathBuf, len: usize },
}

impl Blob {
    /// Bytes of JSON.
    pub fn byte_len(&self) -> usize {
        match self {
            Self::Resident(raw) => raw.byte_len(),
            Self::Spilled { len, .. } => *len,
        }
    }

    pub fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Resident(raw) => out.write_all(raw.as_str().as_bytes()),
            Self::Spilled { path, len } => {
                let file = File::open(path)?;
                let want = u64::try_from(*len).unwrap_or(u64::MAX);
                if file.metadata()?.len() != want {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{} changed length", path.display()),
                    ));
                }
                let copied = io::copy(&mut file.take(want), out)?;
                if copied == want {
                    Ok(())
                } else {
                    Err(io::ErrorKind::UnexpectedEof.into())
                }
            }
        }
    }
}

/// A JSON document with one array cut out: stream `head`, the array, `tail`.
#[derive(Clone, Debug)]
pub struct Splice {
    head: String,
    tail: String,
}

impl Splice {
    /// Build a splice from its two parts.
    pub fn from_parts(head: String, tail: String) -> Self {
        Self { head, tail }
    }

    /// Cut the empty array (`[]`) that follows `prefix` out of `text`. `None` when `text` does not
    /// have that shape (the caller then skips the write rather than writing a wrong file).
    pub fn cut(text: &str, prefix: &str) -> Option<Self> {
        let rest = text.strip_prefix(prefix)?.strip_prefix("[]")?;
        Some(Self {
            head: prefix.to_owned(),
            tail: rest.to_owned(),
        })
    }

    /// Stream the document and return `(bytes, fnv1a64 of the bytes)`.
    pub fn write_to_counted(&self, out: &mut impl Write, blobs: &[Blob]) -> io::Result<(u64, u64)> {
        let mut out = Counting {
            inner: out,
            bytes: 0,
            hash: FNV_OFFSET,
        };
        out.write_all(self.head.as_bytes())?;
        out.write_all(b"[")?;
        for (index, blob) in blobs.iter().enumerate() {
            if index > 0 {
                out.write_all(b",")?;
            }
            blob.write_to(&mut out)?;
        }
        out.write_all(b"]")?;
        out.write_all(self.tail.as_bytes())?;
        Ok((out.bytes, out.hash))
    }

    /// The document as one string (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn render(&self, blobs: &[Blob]) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.write_to_counted(&mut bytes, blobs)?;
        String::from_utf8(bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// A writer that counts and hashes what passes through.
struct Counting<'a, W> {
    inner: &'a mut W,
    bytes: u64,
    hash: u64,
}

impl<W: Write> Write for Counting<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.bytes += written as u64;
        for &byte in &buf[..written] {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(FNV_PRIME);
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// A JSON document cut around streaming blobs: `head`, the blobs as an array, `tail`.
#[derive(Clone, Debug)]
pub struct RecordPayload {
    pub head: String,
    pub blobs: Vec<Blob>,
    pub tail: String,
}

impl RecordPayload {
    pub fn bytes(&self) -> u64 {
        self.head.len() as u64
            + self.tail.len() as u64
            + self
                .blobs
                .iter()
                .map(|blob| blob.byte_len() as u64)
                .sum::<u64>()
            + 2
            + self.blobs.len().saturating_sub(1) as u64
    }

    pub fn write_to(&self, out: &mut impl Write) -> io::Result<u64> {
        let mut out = Counting {
            inner: out,
            bytes: 0,
            hash: FNV_OFFSET,
        };
        out.write_all(self.head.as_bytes())?;
        out.write_all(b"[")?;
        for (index, blob) in self.blobs.iter().enumerate() {
            if index > 0 {
                out.write_all(b",")?;
            }
            blob.write_to(&mut out)?;
        }
        out.write_all(b"]")?;
        out.write_all(self.tail.as_bytes())?;
        Ok(out.bytes)
    }
}

/// What the writer thread writes as `sessions.json`.
#[derive(Debug)]
pub enum MainPayload {
    /// Streamed from the blobs: nothing of the transcripts is copied to hand it over.
    Stream { splice: Splice, blobs: Vec<Blob> },
}

impl MainPayload {
    /// Write it to `target` (temp file, fsync, rename). Returns `(bytes, digest)`.
    pub fn write_private(&self, target: &std::path::Path) -> io::Result<(u64, u64)> {
        match self {
            Self::Stream { splice, blobs } => {
                let mut result = (0, 0);
                lumen_core::fsutil::write_private_with(target, |file| {
                    let mut out = io::BufWriter::with_capacity(256 * 1024, file);
                    result = splice.write_to_counted(&mut out, blobs)?;
                    out.flush()
                })?;
                Ok(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Serialize;

    use super::*;

    #[derive(Serialize)]
    struct Doc<'a, S> {
        version: u32,
        sessions: S,
        tail: &'a str,
    }

    fn blob(json: &str) -> Blob {
        Blob::Resident(Arc::new(JsonText::new(json.to_owned())))
    }

    fn whole(blobs: &[Blob], pretty: bool) -> String {
        let joined = format!(
            "[{}]",
            blobs
                .iter()
                .map(|b| match b {
                    Blob::Resident(raw) => raw.as_str().to_owned(),
                    Blob::Spilled { .. } => String::new(),
                })
                .collect::<Vec<_>>()
                .join(",")
        );
        let raw =
            serde_json::value::RawValue::from_string(joined).unwrap_or_else(|_| unreachable!());
        let doc = Doc {
            version: 4,
            sessions: &*raw,
            tail: "t",
        };
        if pretty {
            serde_json::to_string_pretty(&doc).unwrap_or_default()
        } else {
            serde_json::to_string(&doc).unwrap_or_default()
        }
    }

    fn spliced(blobs: &[Blob], pretty: bool) -> String {
        let empty: &[u8] = &[];
        let doc = Doc {
            version: 4,
            sessions: empty,
            tail: "t",
        };
        let (text, prefix) = if pretty {
            (
                serde_json::to_string_pretty(&doc).unwrap_or_default(),
                "{\n  \"version\": 4,\n  \"sessions\": ",
            )
        } else {
            (
                serde_json::to_string(&doc).unwrap_or_default(),
                "{\"version\":4,\"sessions\":",
            )
        };
        Splice::cut(&text, prefix)
            .and_then(|splice| splice.render(blobs).ok())
            .unwrap_or_default()
    }

    #[test]
    fn splice_matches_the_whole_value_encoding() {
        let cases: Vec<Vec<Blob>> = vec![
            vec![],
            vec![blob(r#"{"id":"a","messages":[]}"#)],
            vec![
                blob(r#"{"id":"a","messages":[{"text":"x\ny"}]}"#),
                blob(r#"{"id":"b"}"#),
                blob("[]"),
            ],
        ];
        for blobs in &cases {
            for pretty in [true, false] {
                assert_eq!(spliced(blobs, pretty), whole(blobs, pretty), "{pretty}");
            }
        }
    }

    #[test]
    fn a_cut_that_does_not_find_its_array_is_refused() {
        assert!(Splice::cut("{\"a\":1}", "{\"a\":").is_none());
        assert!(Splice::cut("x", "{").is_none());
    }

    #[test]
    fn a_spilled_blob_is_copied_and_a_changed_file_is_an_error() {
        let dir = std::env::temp_dir().join(format!("lumen-stream-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("one.json");
        let json = r#"{"id":"cold"}"#;
        let _ = std::fs::write(&path, json);
        let ok = Blob::Spilled {
            path: path.clone(),
            len: json.len(),
        };
        let mut out = Vec::new();
        assert!(ok.write_to(&mut out).is_ok());
        assert_eq!(out, json.as_bytes());
        let wrong = Blob::Spilled {
            path,
            len: json.len() + 1,
        };
        assert!(wrong.write_to(&mut Vec::new()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
