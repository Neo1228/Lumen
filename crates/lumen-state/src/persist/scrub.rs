//! Taking purged chats out of the copies kept beside the store: set-aside damaged stores, the
//! backup of a newer build's store and what a killed save left. Only the purged records are cut
//! from a copy, so it still holds everything else it held, damaged or not.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::Duration;

use lumen_core::fsutil::write_private_with;

/// Without the store lock, a temporary file younger than this may be a write in progress.
const IN_PROGRESS: Duration = Duration::from_secs(60);
/// Longest key or id looked at.
const WORD_BYTES: usize = 256;

/// Remove the records of the sessions `ids` from every copy beside `store` and `log`, and the
/// temporary files of killed saves, which the snapshot just written replaces. `locked` says
/// that no other process is writing the store. False when a copy could not be cleaned.
pub(super) fn copies(store: &Path, log: &Path, ids: &[String], locked: bool) -> bool {
    let (Some(folder), Some(store_name), Some(log_name)) = (
        store.parent(),
        store.file_name().and_then(|name| name.to_str()),
        log.file_name().and_then(|name| name.to_str()),
    ) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    let mut clean = true;
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(rest) = file.to_str() else {
            continue;
        };
        let journal = rest
            .strip_prefix(log_name)
            .is_some_and(|rest| rest.starts_with('.'));
        let snapshot = rest
            .strip_prefix(store_name)
            .is_some_and(|rest| rest.starts_with('.'));
        if !journal && !snapshot {
            continue;
        }
        let path = entry.path();
        let done = if rest.contains(".tmp-") {
            let settled = locked
                || entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|written| written.elapsed().ok())
                    .is_some_and(|age| age >= IN_PROGRESS);
            settled && fs::remove_file(&path).is_ok()
        } else {
            scrub(&path, ids, journal).is_ok()
        };
        clean &= done;
    }
    clean
}

fn scrub(path: &Path, ids: &[String], journal: bool) -> io::Result<()> {
    let mut scan = Scan::new(ids, journal);
    for (at, byte) in (0_u64..).zip(BufReader::new(File::open(path)?).bytes()) {
        scan.feed(at, byte?);
    }
    let cuts = scan.finish();
    if cuts.is_empty() {
        return Ok(());
    }
    let source = File::open(path)?;
    write_private_with(path, |file| {
        let mut out = BufWriter::new(file);
        let mut cuts = cuts.iter().peekable();
        let mut eat_comma = false;
        for (at, byte) in (0_u64..).zip(BufReader::new(source).bytes()) {
            let byte = byte?;
            while cuts.peek().is_some_and(|cut| at >= cut.to) {
                eat_comma = cuts.next().is_some_and(|cut| cut.eat_comma);
            }
            if cuts.peek().is_some_and(|cut| at >= cut.from) {
                continue;
            }
            if eat_comma {
                if byte.is_ascii_whitespace() {
                    continue;
                }
                eat_comma = false;
                if byte == b',' {
                    continue;
                }
            }
            out.write_all(&[byte])?;
        }
        out.flush()
    })
}

/// Bytes `from..to` of a copy that hold a purged record.
#[derive(Debug)]
struct Cut {
    from: u64,
    to: u64,
    /// The record was first in its array: the comma after it goes too.
    eat_comma: bool,
}

/// One open object or array.
#[derive(Debug, Default)]
struct Frame {
    start: u64,
    array: bool,
    /// The next string is a key.
    expect_key: bool,
    /// The last key was `id`.
    id_key: bool,
    /// This object is a purged session's.
    purged: bool,
    /// The last comma between this array's elements, and whether one of them stays.
    comma: Option<u64>,
    kept: bool,
}

/// Finds the purged records in JSON that may be cut short or damaged.
struct Scan<'a> {
    ids: &'a [String],
    /// One record a line: a new line starts afresh.
    journal: bool,
    open: Vec<Frame>,
    in_string: bool,
    escaped: bool,
    word: Vec<u8>,
    record: RecordStart,
    cuts: Vec<Cut>,
    end: u64,
}

impl<'a> Scan<'a> {
    fn new(ids: &'a [String], journal: bool) -> Self {
        Self {
            ids,
            journal,
            open: Vec::new(),
            in_string: false,
            escaped: false,
            word: Vec::new(),
            record: RecordStart::default(),
            cuts: Vec::new(),
            end: 0,
        }
    }

    fn purged(&self, id: &[u8]) -> bool {
        self.ids.iter().any(|purged| purged.as_bytes() == id)
    }

    fn feed(&mut self, at: u64, byte: u8) {
        self.end = at + 1;
        if self.journal && byte == b'\n' {
            self.close_unfinished(at);
            self.record = RecordStart::default();
            return;
        }
        // A session record that starts while a purged one is still open means the text before
        // it is damaged: the cut ends here, so no other chat goes with the purged one.
        if let Some((start, id)) = self.record.feed(at, byte)
            && !self.purged(&id)
            && let Some(depth) = self
                .open
                .iter()
                .position(|frame| frame.purged && frame.start < start)
        {
            self.cuts.push(Cut {
                from: self.open[depth].start,
                to: start,
                eat_comma: false,
            });
            self.open.truncate(depth);
            self.open.push(Frame {
                start,
                ..Frame::default()
            });
            self.in_string = false;
            self.escaped = false;
            return;
        }
        if self.in_string {
            self.string_byte(byte);
            return;
        }
        match byte {
            b'"' => {
                self.in_string = true;
                self.word.clear();
            }
            b'{' | b'[' => self.open.push(Frame {
                start: at,
                array: byte == b'[',
                expect_key: byte == b'{',
                ..Frame::default()
            }),
            b'}' | b']' => self.close(at),
            b',' => {
                if let Some(frame) = self.open.last_mut() {
                    frame.expect_key = !frame.array;
                    frame.id_key = false;
                    frame.comma = Some(at);
                }
            }
            _ => {}
        }
    }

    fn string_byte(&mut self, byte: u8) {
        if self.escaped {
            self.escaped = false;
        } else if byte == b'\\' {
            self.escaped = true;
        } else if byte == b'"' {
            self.in_string = false;
            let purged = self.purged(&self.word);
            if let Some(frame) = self.open.last_mut().filter(|frame| !frame.array) {
                if frame.expect_key {
                    frame.expect_key = false;
                    frame.id_key = self.word == b"id";
                } else if frame.id_key {
                    frame.purged |= purged;
                }
            }
            return;
        }
        if self.word.len() < WORD_BYTES {
            self.word.push(byte);
        }
    }

    fn close(&mut self, at: u64) {
        let Some(frame) = self.open.pop() else {
            return;
        };
        let Some(parent) = self.open.last_mut().filter(|parent| parent.array) else {
            return;
        };
        if !frame.purged {
            parent.kept = true;
            return;
        }
        let from = parent.comma.filter(|_| parent.kept);
        self.cuts.push(Cut {
            from: from.unwrap_or(frame.start),
            to: at + 1,
            eat_comma: from.is_none(),
        });
    }

    /// Cut a purged record that never closed up to `at`, and forget what is open.
    fn close_unfinished(&mut self, at: u64) {
        if let Some(frame) = self.open.iter().find(|frame| frame.purged) {
            self.cuts.push(Cut {
                from: frame.start,
                to: at,
                eat_comma: false,
            });
        }
        self.open.clear();
        self.in_string = false;
        self.escaped = false;
    }

    fn finish(mut self) -> Vec<Cut> {
        let end = self.end;
        self.close_unfinished(end);
        self.cuts.sort_by_key(|cut| cut.from);
        self.cuts
    }
}

/// Recognises `{"id":"…","title|parent_id|messages"` byte by byte, whatever the parser makes of
/// the text around it: a quote inside a JSON string is escaped, so these bytes are only ever
/// the start of a session record.
#[derive(Debug, Default)]
struct RecordStart {
    brace: u64,
    step: u8,
    id: Vec<u8>,
    key: Vec<u8>,
}

impl RecordStart {
    /// The record's start and id, once `byte` completes it.
    fn feed(&mut self, at: u64, byte: u8) -> Option<(u64, Vec<u8>)> {
        let space = byte.is_ascii_whitespace();
        self.step = match (self.step, byte) {
            (1 | 3 | 4 | 6 | 7, _) if space => self.step,
            (1, b'"') => {
                self.key.clear();
                2
            }
            (2, b'"') if self.key == b"id" => 3,
            (2 | 8, _) if byte != b'"' && self.key.len() < WORD_BYTES => {
                self.key.push(byte);
                self.step
            }
            (3, b':') => 4,
            (4, b'"') => {
                self.id.clear();
                5
            }
            (5, b'"') => 6,
            (5, _) if byte != b'\\' && self.id.len() < WORD_BYTES => {
                self.id.push(byte);
                5
            }
            (6, b',') => 7,
            (7, b'"') => {
                self.key.clear();
                8
            }
            (8, b'"') => {
                self.step = 0;
                return matches!(self.key.as_slice(), b"title" | b"parent_id" | b"messages")
                    .then(|| (self.brace, self.id.clone()));
            }
            _ => 0,
        };
        if self.step == 0 && byte == b'{' {
            self.brace = at;
            self.step = 1;
        }
        None
    }
}
