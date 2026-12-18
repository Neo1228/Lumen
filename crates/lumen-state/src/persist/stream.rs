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

use super::store::JsonText;

/// One session's JSON, not necessarily in memory.
#[derive(Clone, Debug)]
pub(crate) enum Blob {
    /// Shared with the cache (a pointer to the boxed JSON: handing a save over copies nothing).
    Resident(Arc<JsonText>),
    /// The JSON is in this file (a cold transcript); `len` is the length it was written with.
    Spilled { path: PathBuf, len: usize },
}

impl Blob {
    /// Bytes of JSON.
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Resident(raw) => raw.byte_len(),
            Self::Spilled { len, .. } => *len,
        }
    }

    fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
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
pub(super) struct Splice {
    head: String,
    tail: String,
}

impl Splice {
    /// Cut the empty array (`[]`) that follows `prefix` out of `text`. `None` when `text` does not
    /// have that shape (the caller then skips the write rather than writing a wrong file).
    pub(super) fn cut(text: &str, prefix: &str) -> Option<Self> {
        let rest = text.strip_prefix(prefix)?.strip_prefix("[]")?;
        Some(Self {
            head: prefix.to_owned(),
            tail: rest.to_owned(),
        })
    }

    /// Stream the document with `blobs` as the array. Returns the bytes written.
    pub(super) fn write_to(&self, out: &mut impl Write, blobs: &[Blob]) -> io::Result<u64> {
        let mut out = Counting {
            inner: out,
            bytes: 0,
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
        Ok(out.bytes)
    }

    /// The document as one string (the headless overlay reads its counter from it; tests).
    pub(super) fn render(&self, blobs: &[Blob]) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.write_to(&mut bytes, blobs)?;
        String::from_utf8(bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }
}

/// A writer that counts what passes through.
struct Counting<'a, W> {
    inner: &'a mut W,
    bytes: u64,
}

impl<W: Write> Write for Counting<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.bytes += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// What the writer thread writes as `sessions.json`.
pub(super) enum MainPayload {
    /// Streamed from the blobs: nothing of the transcripts is copied to hand it over.
    Stream { splice: Splice, blobs: Vec<Blob> },
}

impl MainPayload {
    /// Write it to `target` (temp file, fsync, rename). Returns the bytes written.
    pub(super) fn write_private(&self, target: &std::path::Path) -> io::Result<u64> {
        match self {
            Self::Stream { splice, blobs } => {
                let mut written = 0;
                lumen_core::fsutil::write_private_with(target, |file| {
                    let mut out = io::BufWriter::with_capacity(256 * 1024, file);
                    written = splice.write_to(&mut out, blobs)?;
                    out.flush()
                })?;
                Ok(written)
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
