//! Reading the session store without holding its text next to the sessions parsed from it.
//!
//! `serde_json::from_reader` is the obvious way to bound memory, but its reader parses
//! byte-at-a-time and is about eight times slower than a slice parse (measured on a 24 MiB store,
//! release build: 19 ms with `from_str`, 153 ms streamed; see
//! <https://github.com/serde-rs/json/issues/160>). Instead the file is read in chunks and split
//! by a small JSON-aware scanner ([`split_store`]) into
//!
//! - everything except the sessions (a few KiB: settings, tabs, dock), with the sessions array
//!   emptied, parsed with `from_slice`; and
//! - the elements of the top-level `"sessions"` array, one byte slice each, parsed with
//!   `from_slice` on a few worker threads fed while the scanner is still reading.
//!
//! The scanner knows strings, escapes and nesting only, not the schema: it finds the top-level
//! key `sessions` and cuts its array at depth-1 commas. Peak memory is the parsed sessions plus a
//! read chunk plus the few raw sessions in flight (the biggest session's JSON, at worst), and the
//! parse costs about what a slice parse does (parallel on large stores). The on-disk format is
//! unchanged and the scanner is also used to skip the sessions of a store (headless overlay).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use lumen_core::session::{Msg, Session};

use super::{MAX_STORE_BYTES, Persisted};

/// A session whose JSON is longer than this is not held whole: it is parsed from the file in
/// batches of messages on worker threads ([`parse_held_out`]) instead of from one slice, which
/// would hold its text next to what is parsed from it (and the scanner holds up to this much of an
/// element before it gives up on it, so this is also the transient peak above the parsed size).
/// Measured on one 100 MiB session, release: 81 ms and 147 MiB peak, against 75 ms and 221 MiB for
/// the slice parse and 333 ms and 121 MiB for `from_reader`; at 24 MiB 26 ms against 18 ms (slice)
/// and 77 ms (stream); both paths are as quick below 8 MiB.
const SLICE_PARSE_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Bytes read per call.
const READ_CHUNK_BYTES: usize = 256 * 1024;

/// Smaller stores are parsed on the calling thread: starting threads would cost more.
const PARALLEL_MIN_BYTES: u64 = 192 * 1024;

/// Most threads a store is parsed on.
const MAX_PARSE_THREADS: usize = 8;

/// Why [`parse_persisted`] returned nothing.
#[derive(Debug)]
pub(crate) enum LoadFailure {
    /// The file is missing or could not be read.
    Unreadable,
    /// Past [`MAX_STORE_BYTES`] (by its size, or by what a file that grew while reading held).
    TooLarge(u64),
    /// Read, but not a session store.
    Damaged,
}

/// Why [`split_store`] stopped early.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SplitFailure {
    Io,
    Damaged,
}

/// One element of the sessions array as the scanner found it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Element {
    /// Offset of its first byte in the stream, and its length in bytes.
    start: u64,
    len: u64,
    /// Its bytes, unless it is longer than the scanner's limit: those are not held (the caller
    /// reads them again from `start` if it wants them).
    data: Option<Vec<u8>>,
}

/// Parse the session store at `path` (see the module notes).
pub(crate) fn parse_persisted(path: &Path) -> Result<Persisted, LoadFailure> {
    let file = File::open(path).map_err(|_unreadable| LoadFailure::Unreadable)?;
    let size = file
        .metadata()
        .map_err(|_unreadable| LoadFailure::Unreadable)?
        .len();
    if size > MAX_STORE_BYTES {
        return Err(LoadFailure::TooLarge(size));
    }
    // The cap is also enforced on the bytes actually read: a file that grows after the size check
    // is refused too.
    let mut reader = file.take(MAX_STORE_BYTES + 1);
    let split = parse_sessions(&mut reader, path, size, SLICE_PARSE_MAX_BYTES);
    let (rest, sessions) = match split {
        Ok(parts) => parts,
        Err(_) if reader.limit() == 0 => return Err(LoadFailure::TooLarge(MAX_STORE_BYTES + 1)),
        Err(SplitFailure::Io) => return Err(LoadFailure::Unreadable),
        Err(SplitFailure::Damaged) => return Err(LoadFailure::Damaged),
    };
    if reader.limit() == 0 {
        return Err(LoadFailure::TooLarge(MAX_STORE_BYTES + 1));
    }
    let mut persisted: Persisted =
        serde_json::from_slice(&rest).map_err(|_damaged| LoadFailure::Damaged)?;
    if !sessions.is_empty() {
        persisted.sessions = sessions;
    }
    apply_journal(path, &mut persisted);
    Ok(persisted)
}

/// The sibling journal path for a store path (`sessions.json` -> `sessions.log.jsonl`).
fn journal_path(store: &Path) -> std::path::PathBuf {
    store.with_file_name(lumen_core::paths::SESSIONS_LOG_FILE)
}

/// Apply incremental journal deltas to a parsed snapshot. When the journal header names a
/// different snapshot (a crash between snapshot and journal replacement), the journal's own
/// checkpoint recovers the newer state.
fn apply_journal(store: &Path, persisted: &mut Persisted) {
    let journal = journal_path(store);
    let Some(header) = super::journal::read_header(&journal) else {
        return;
    };
    let Some(digest) = super::journal::persisted_digest(persisted) else {
        return;
    };
    if header.base == digest {
        let _ = super::journal::apply_to_snapshot(&journal, digest, persisted);
        return;
    }
    let Ok(file) = File::open(&journal) else {
        return;
    };
    let max_line = usize::try_from(MAX_STORE_BYTES).unwrap_or(usize::MAX);
    let Ok(lines) = super::log::ReverseLines::new(file, max_line) else {
        return;
    };
    let mut recovered = None;
    let _ = super::log::recover_lines(lines, |store| {
        recovered = Some(store);
        true
    });
    if let Some(store) = recovered {
        *persisted = store;
    }
}

/// Split the store read from `reader` and parse its sessions: the document without them, and the
/// sessions in file order. A store of at least [`PARALLEL_MIN_BYTES`] is parsed on worker threads
/// that run while the scanner is still reading (the scanner is about as slow as one parser, so the
/// two overlap); the hand-over queue is bounded, so memory stays at a few raw sessions.
fn parse_sessions(
    reader: impl Read,
    path: &Path,
    size_hint: u64,
    slice_max: usize,
) -> Result<(Vec<u8>, Vec<Session>), SplitFailure> {
    let chunk = READ_CHUNK_BYTES;
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, MAX_PARSE_THREADS);
    if workers < 2 || size_hint < PARALLEL_MIN_BYTES {
        let mut sessions = Vec::new();
        let rest = split_store(reader, chunk, slice_max, |element| {
            parse_element(path, element)
                .map(|session| sessions.push(session))
                .is_some()
        })?;
        return Ok((rest, sessions));
    }
    let (send, receive) = std::sync::mpsc::sync_channel::<(usize, Element)>(workers * 2);
    let receive = std::sync::Mutex::new(receive);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers - 1)
            .map(|_| {
                scope.spawn(|| {
                    let mut done: Vec<(usize, Option<Session>)> = Vec::new();
                    loop {
                        let next = receive
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .recv();
                        let Ok((index, element)) = next else { break };
                        done.push((index, parse_element(path, element)));
                    }
                    done
                })
            })
            .collect();
        let mut count = 0usize;
        let split = split_store(reader, chunk, slice_max, |element| {
            count += 1;
            send.send((count - 1, element)).is_ok()
        });
        drop(send);
        let mut parsed: Vec<(usize, Option<Session>)> = handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .flatten()
            .collect();
        let rest = split?;
        parsed.sort_unstable_by_key(|(index, _)| *index);
        if parsed.len() != count {
            return Err(SplitFailure::Damaged);
        }
        let sessions: Option<Vec<Session>> =
            parsed.into_iter().map(|(_, session)| session).collect();
        sessions
            .map(|sessions| (rest, sessions))
            .ok_or(SplitFailure::Damaged)
    })
}

/// A session from its element: a slice parse, or (for one the scanner did not hold) a chunked
/// parse of that byte range of the file ([`parse_held_out`]), which keeps the memory of a huge
/// session near its parsed size.
fn parse_element(path: &Path, element: Element) -> Option<Session> {
    if let Some(raw) = element.data {
        return serde_json::from_slice(&raw).ok();
    }
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(element.start)).ok()?;
    parse_held_out(file.take(element.len))
}

/// A session of which `reader` yields just the JSON (see [`parse_element`]). The same scanner that
/// cuts the store cuts the session at its `"messages"` array, and the messages are parsed in
/// batches of about [`BATCH_BYTES`] on worker threads while the scanner reads on: the fixed
/// fields are a few bytes, the messages are the session, so what is in memory is the parsed
/// messages plus a handful of raw batches, and the parse is as parallel as a store of many
/// sessions. (A stream parse with `from_reader` held memory to the parsed size too, but is
/// several times slower than a slice parse and ran on one thread.)
fn parse_held_out(reader: impl Read) -> Option<Session> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, MAX_PARSE_THREADS);
    let parse_batch = |batch: &[u8]| serde_json::from_slice::<Vec<Msg>>(batch).ok();
    let mut batcher = Batcher::default();
    let mut batches: Vec<(usize, Option<Vec<Msg>>)> = Vec::new();
    let rest = if workers < 2 {
        let rest = split_array(
            reader,
            READ_CHUNK_BYTES,
            usize::MAX,
            b"messages",
            |element| {
                if let Some(batch) = batcher.add(element) {
                    batches.push((batches.len(), parse_batch(&batch)));
                }
                true
            },
        );
        if let Some(batch) = batcher.finish() {
            batches.push((batches.len(), parse_batch(&batch)));
        }
        rest
    } else {
        let (send, receive) = std::sync::mpsc::sync_channel::<(usize, Vec<u8>)>(workers);
        let receive = std::sync::Mutex::new(receive);
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut done = Vec::new();
                        loop {
                            let next = receive
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .recv();
                            let Ok((index, batch)) = next else { break };
                            done.push((index, parse_batch(&batch)));
                        }
                        done
                    })
                })
                .collect();
            let mut sent = 0usize;
            let rest = split_array(
                reader,
                READ_CHUNK_BYTES,
                usize::MAX,
                b"messages",
                |element| match batcher.add(element) {
                    Some(batch) => {
                        sent += 1;
                        send.send((sent - 1, batch)).is_ok()
                    }
                    None => true,
                },
            );
            if let Some(batch) = batcher.finish() {
                sent += 1;
                let _ = send.send((sent - 1, batch));
            }
            drop(send);
            batches = handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .flatten()
                .collect();
            if batches.len() != sent {
                return Err(SplitFailure::Damaged);
            }
            rest
        })
    };
    let rest = rest.ok()?;
    batches.sort_unstable_by_key(|(index, _)| *index);
    let mut session: Session = serde_json::from_slice(&rest).ok()?;
    let mut messages = Vec::new();
    for (_, batch) in batches {
        messages.extend(batch?);
    }
    if !messages.is_empty() {
        session.messages = messages;
    }
    Some(session)
}

/// Raw bytes of one batch of messages handed to a worker.
const BATCH_BYTES: usize = 256 * 1024;

/// Gathers array elements into `[e1,e2,...]` batches of about [`BATCH_BYTES`].
#[derive(Default)]
struct Batcher {
    batch: Vec<u8>,
}

impl Batcher {
    /// Add `element`; the batch when it is full.
    fn add(&mut self, element: Element) -> Option<Vec<u8>> {
        let data = element.data?;
        self.batch
            .push(if self.batch.is_empty() { b'[' } else { b',' });
        self.batch.extend_from_slice(&data);
        (self.batch.len() >= BATCH_BYTES)
            .then(|| self.finish())
            .flatten()
    }

    /// The batch so far, closed.
    fn finish(&mut self) -> Option<Vec<u8>> {
        if self.batch.is_empty() {
            return None;
        }
        self.batch.push(b']');
        Some(std::mem::take(&mut self.batch))
    }
}

/// Read `reader` to the end in `chunk`-byte reads and cut the store document apart (see the
/// module notes). Returns the document with the elements of its top-level `"sessions"` array
/// removed (`"sessions":[]`); the removed elements go to `sink` one by one, in order (those over
/// `limit` bytes without their bytes), and `sink`
/// returns false to stop (reported as `Damaged`). Anything that is not one JSON object followed
/// by whitespace is `Damaged`; the elements' own validity is the sink's business.
pub(super) fn split_store(
    reader: impl Read,
    chunk: usize,
    limit: usize,
    sink: impl FnMut(Element) -> bool,
) -> Result<Vec<u8>, SplitFailure> {
    split_array(reader, chunk, limit, SESSIONS_KEY, sink)
}

/// [`split_store`] for the array under the root key `key` of any JSON object.
fn split_array(
    mut reader: impl Read,
    chunk: usize,
    limit: usize,
    key: &'static [u8],
    mut sink: impl FnMut(Element) -> bool,
) -> Result<Vec<u8>, SplitFailure> {
    let mut buffer = vec![0u8; chunk.max(1)];
    let mut splitter = Splitter {
        limit,
        target: key,
        ..Splitter::default()
    };
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(SplitFailure::Io),
        };
        splitter.feed(&buffer[..read]);
        if splitter.damaged {
            return Err(SplitFailure::Damaged);
        }
        for element in splitter.pending.drain(..) {
            if !sink(element) {
                return Err(SplitFailure::Damaged);
            }
        }
    }
    if !splitter.finished() {
        return Err(SplitFailure::Damaged);
    }
    Ok(splitter.rest)
}

/// Where the scanner is relative to the `"sessions"` key of the root object.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Arm {
    #[default]
    No,
    /// A root-level string equal to `sessions` just ended.
    Key,
    /// ... and a colon followed it.
    Colon,
}

/// Byte-level scanner behind [`split_store`]; fed chunks in order.
#[derive(Default)]
struct Splitter {
    /// The document without the elements of the sessions array.
    rest: Vec<u8>,
    /// Elements cut out, not yet handed to the sink.
    pending: Vec<Element>,
    /// The element being gathered (it may span chunks), while it is within `limit`.
    element: Vec<u8>,
    limit: usize,
    /// The root key whose array is cut out.
    target: &'static [u8],
    /// Bytes fed before the current chunk.
    consumed: u64,
    elem_start: u64,
    elem_len: u64,
    oversized: bool,
    /// Open containers of the root value, outside the sessions array.
    depth: usize,
    /// Nesting inside the sessions array (0: between its elements).
    inner: usize,
    in_string: bool,
    escaped: bool,
    /// Inside the extracted sessions array.
    in_sessions: bool,
    extracted: bool,
    saw_comma: bool,
    arm: Arm,
    /// The root-level string being read, while it is short and plain (no escapes).
    key: Vec<u8>,
    key_plain: bool,
    collecting_key: bool,
    started: bool,
    done: bool,
    damaged: bool,
}

const SESSIONS_KEY: &[u8] = b"sessions";

impl Splitter {
    fn finished(&self) -> bool {
        self.done && !self.in_string && !self.damaged
    }

    /// Add bytes to the element being gathered.
    fn grow(&mut self, bytes: &[u8]) {
        self.elem_len += bytes.len() as u64;
        if self.oversized {
            return;
        }
        if self.element.len() + bytes.len() > self.limit {
            self.oversized = true;
            self.element = Vec::new();
        } else {
            self.element.extend_from_slice(bytes);
        }
    }

    fn element_is_blank(&self) -> bool {
        !self.oversized && is_blank(&self.element)
    }

    /// Hand the gathered element over and start the next one at `next_start`.
    fn end_element(&mut self, next_start: u64) {
        let data = (!self.oversized).then(|| std::mem::take(&mut self.element));
        self.pending.push(Element {
            start: self.elem_start,
            len: self.elem_len,
            data,
        });
        self.reset_element(next_start);
    }

    fn reset_element(&mut self, start: u64) {
        self.element.clear();
        self.elem_start = start;
        self.elem_len = 0;
        self.oversized = false;
    }

    /// Advance through the string the scanner is in, from `i`; returns where to go on from.
    fn string_run(&mut self, chunk: &[u8], i: usize) -> usize {
        if self.escaped {
            self.escaped = false;
            return i + 1;
        }
        let stop = i + string_end(&chunk[i..]);
        if self.collecting_key {
            self.key.extend_from_slice(&chunk[i..stop]);
            if self.key.len() > self.target.len() {
                self.key_plain = false;
            }
        }
        if stop == chunk.len() {
            return stop;
        }
        if chunk[stop] == b'\\' {
            self.escaped = true;
            self.key_plain = false;
        } else {
            self.in_string = false;
            if self.collecting_key {
                self.collecting_key = false;
                self.arm = if self.key_plain && self.key == self.target {
                    Arm::Key
                } else {
                    Arm::No
                };
            }
        }
        stop + 1
    }

    /// One byte outside a string inside the sessions array. `seg` is the start of the element
    /// bytes of this chunk not yet gathered; `base + i` is the byte's stream offset.
    fn array_byte(&mut self, chunk: &[u8], base: u64, seg: &mut usize, i: usize) {
        match chunk[i] {
            b'"' => self.in_string = true,
            b'{' | b'[' => self.inner += 1,
            b'}' | b']' if self.inner > 0 => self.inner -= 1,
            b',' if self.inner == 0 => {
                self.grow(&chunk[*seg..i]);
                if self.element_is_blank() {
                    self.damaged = true;
                    return;
                }
                self.end_element(base + i as u64 + 1);
                self.saw_comma = true;
                *seg = i + 1;
            }
            b']' => {
                self.grow(&chunk[*seg..i]);
                if self.element_is_blank() {
                    if self.saw_comma {
                        self.damaged = true;
                        return;
                    }
                    self.reset_element(0);
                } else {
                    self.end_element(0);
                }
                self.in_sessions = false;
                // The closing bracket goes to `rest` with what follows.
                *seg = i;
            }
            b'}' => self.damaged = true,
            _ => {}
        }
    }

    fn feed(&mut self, chunk: &[u8]) {
        // `seg`: start of the bytes of this chunk not yet copied to `rest` (outside the array)
        // or `element` (inside it).
        let base = self.consumed;
        self.consumed += chunk.len() as u64;
        let mut seg = 0;
        let mut i = 0;
        while i < chunk.len() {
            if self.in_string {
                i = self.string_run(chunk, i);
                continue;
            }
            let byte = chunk[i];
            if self.in_sessions {
                self.array_byte(chunk, base, &mut seg, i);
                if self.damaged {
                    return;
                }
                i += 1;
                continue;
            }
            if self.done {
                if !byte.is_ascii_whitespace() {
                    self.damaged = true;
                    return;
                }
                i += 1;
                continue;
            }
            if !self.started {
                if byte.is_ascii_whitespace() {
                    i += 1;
                    continue;
                }
                if byte != b'{' {
                    self.damaged = true;
                    return;
                }
                self.started = true;
                self.depth = 1;
                i += 1;
                continue;
            }
            let at_root = self.depth == 1;
            match byte {
                b'"' => {
                    self.in_string = true;
                    self.arm = Arm::No;
                    if at_root {
                        self.collecting_key = true;
                        self.key_plain = true;
                        self.key.clear();
                    }
                }
                b':' if at_root && self.arm == Arm::Key => self.arm = Arm::Colon,
                b'[' if at_root && self.arm == Arm::Colon && !self.extracted => {
                    self.rest.extend_from_slice(&chunk[seg..=i]);
                    self.extracted = true;
                    self.in_sessions = true;
                    self.inner = 0;
                    self.saw_comma = false;
                    self.reset_element(base + i as u64 + 1);
                    seg = i + 1;
                    self.arm = Arm::No;
                }
                b'{' | b'[' => {
                    self.depth += 1;
                    self.arm = Arm::No;
                }
                b'}' | b']' => {
                    self.depth = self.depth.saturating_sub(1);
                    self.arm = Arm::No;
                    if self.depth == 0 {
                        self.done = true;
                    }
                }
                other => {
                    if !other.is_ascii_whitespace() {
                        self.arm = Arm::No;
                    }
                }
            }
            i += 1;
        }
        if self.in_sessions {
            self.grow(&chunk[seg..]);
        } else {
            self.rest.extend_from_slice(&chunk[seg..]);
        }
    }
}

/// Offset of the first `"` or `\` in `bytes` (the length when there is none): eight bytes per
/// step, since string contents are nearly all of a transcript.
fn string_end(bytes: &[u8]) -> usize {
    const LOW: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    // Bit 7 of a byte of the result is set where that byte of `word` is zero (exact only for
    // the lowest such byte, which is the one the offset needs).
    let zero_byte = |word: u64| word.wrapping_sub(LOW) & !word & HIGH;
    let mut at = 0;
    let (words, tail) = bytes.as_chunks::<8>();
    for word in words {
        let word = u64::from_le_bytes(*word);
        let hit =
            zero_byte(word ^ (LOW * u64::from(b'"'))) | zero_byte(word ^ (LOW * u64::from(b'\\')));
        if hit != 0 {
            return at + (hit.trailing_zeros() / 8) as usize;
        }
        at += 8;
    }
    tail.iter()
        .position(|&byte| byte == b'"' || byte == b'\\')
        .map_or(bytes.len(), |tail| at + tail)
}

fn is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(u8::is_ascii_whitespace)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use lumen_core::session::{Msg, Session};

    use super::*;

    fn session(id: &str, messages: usize) -> Session {
        Session {
            id: id.into(),
            parent_id: None,
            title: format!("title of {id}"),
            badge: "B".into(),
            badge_color: 2,
            messages: (0..messages)
                .map(|n| Msg::user(format!("message {n} of {id} \"quoted\"\nsecond line é")))
                .collect(),
            updated: 7,
            unread: false,
        }
    }

    fn store_text(sessions: &[Session]) -> String {
        let mut store: Persisted = serde_json::from_str(r#"{"version":4,"counter":9,"cwd":"/w"}"#)
            .unwrap_or_else(|_| unreachable!());
        store.sessions = sessions.to_vec();
        serde_json::to_string_pretty(&store).unwrap_or_default()
    }

    fn parse(text: &str, tag: &str) -> Result<Persisted, LoadFailure> {
        let dir = std::env::temp_dir().join(format!("lumen-read-{tag}-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("sessions.json");
        let _ = fs::write(&path, text);
        let parsed = parse_persisted(&path);
        let _ = fs::remove_dir_all(&dir);
        parsed
    }

    fn same(a: &Persisted, b: &Persisted) -> bool {
        serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
    }

    #[test]
    fn the_split_parse_reads_the_same_store_as_a_whole_parse() {
        let text = store_text(&[session("a", 3), session("b", 0), session("c", 40)]);
        let whole: Persisted = serde_json::from_str(&text).unwrap_or_else(|_| unreachable!());
        let parsed = parse(&text, "same");
        assert!(
            parsed.as_ref().is_ok_and(|p| same(p, &whole)),
            "{:?}",
            parsed.map(|p| p.sessions.len())
        );
    }

    /// A store big enough to take the threaded parse.
    #[test]
    fn a_large_store_parses_in_order_on_workers() {
        let sessions: Vec<Session> = (0..120).map(|n| session(&format!("s{n}"), 400)).collect();
        let text = store_text(&sessions);
        assert!(text.len() as u64 > PARALLEL_MIN_BYTES * 4, "{}", text.len());
        let whole: Persisted = serde_json::from_str(&text).unwrap_or_else(|_| unreachable!());
        let parsed = parse(&text, "large");
        assert!(parsed.as_ref().is_ok_and(|p| same(p, &whole)));
        let ids: Vec<String> = parsed
            .map(|p| p.sessions.into_iter().map(|s| s.id).collect())
            .unwrap_or_default();
        assert_eq!(ids, (0..120).map(|n| format!("s{n}")).collect::<Vec<_>>());
    }

    #[test]
    fn string_end_finds_the_first_quote_or_backslash() {
        for len in 0..40usize {
            for at in 0..=len {
                for mark in *b"\"\\" {
                    // Filler that borrows bits from the marks (0x23, 0x5d, 0xa2, 0xdc ...).
                    let mut bytes: Vec<u8> = (0..len)
                        .map(|n| [0x23, 0x5d, 0xa2, 0xdc, 0x00, 0x01, 0xff, b'a'][n % 8])
                        .collect();
                    if at < len {
                        bytes[at] = mark;
                    }
                    assert_eq!(string_end(&bytes), at.min(len), "{len} {at}");
                }
            }
        }
    }

    #[test]
    fn the_splitter_is_chunk_size_independent() {
        let text = store_text(&[session("a", 3), session("b\\\"]},[", 2), session("c", 0)]);
        let reference = {
            let mut got = Vec::new();
            let rest = split_store(text.as_bytes(), 1 << 20, usize::MAX, |element| {
                got.push(element);
                true
            });
            (rest, got)
        };
        assert_eq!(reference.1.len(), 3);
        for chunk in [1, 2, 3, 7, 64] {
            let mut got = Vec::new();
            let rest = split_store(text.as_bytes(), chunk, usize::MAX, |element| {
                got.push(element);
                true
            });
            assert_eq!((rest, got), reference, "chunk {chunk}");
        }
        let rest = reference.0.unwrap_or_default();
        let rest = String::from_utf8(rest).unwrap_or_default();
        assert!(rest.contains(r#""sessions": []"#), "{rest}");
    }

    #[test]
    fn only_the_root_sessions_key_is_cut() {
        let doc = r#"{"inbox":[{"sessions":[1,2]}],"model":"sessions","sessions":[ {"id":"x"} , {"id":"y"} ],"counter":3}"#;
        let mut got = Vec::new();
        let rest = split_store(doc.as_bytes(), 5, usize::MAX, |element| {
            got.push(element);
            true
        });
        let rest = String::from_utf8(rest.unwrap_or_default()).unwrap_or_default();
        assert_eq!(
            rest,
            r#"{"inbox":[{"sessions":[1,2]}],"model":"sessions","sessions":[],"counter":3}"#
        );
        let got: Vec<String> = got
            .into_iter()
            .map(|e| String::from_utf8(e.data.unwrap_or_default()).unwrap_or_default())
            .collect();
        assert_eq!(got, [r#" {"id":"x"} "#, r#" {"id":"y"} "#]);
    }

    #[test]
    fn malformed_documents_are_damaged_not_panics() {
        for doc in [
            "",
            "[]",
            "{",
            "{} x",
            r#"{"sessions":[,]}"#,
            r#"{"sessions":[{},]}"#,
            r#"{"sessions":[{}}"#,
            r#"{"a":"unterminated"#,
        ] {
            let result = split_store(doc.as_bytes(), 3, usize::MAX, |_| true);
            assert_eq!(result, Err(SplitFailure::Damaged), "{doc:?}");
        }
        assert!(split_store(r#" {"sessions":[]} "#.as_bytes(), 3, usize::MAX, |_| true).is_ok());
    }

    #[test]
    fn randomized_json_and_bytes_are_damaged_or_valid_slices_never_a_panic() {
        let tokens = [
            "{",
            "}",
            "[",
            "]",
            "\"sessions\"",
            ":",
            ",",
            "1",
            "\"x\"",
            "\"a\\\"b\"",
            " ",
            "\n",
            "null",
            "true",
            "\"sessions\":",
            "[]",
            "\"esc\\\\\"",
        ];
        let mut state = 0xdead_beef_cafe_f00d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        for _ in 0..1_500 {
            let count = (next() % 24) as usize;
            let mut doc = String::new();
            for _ in 0..count {
                doc.push_str(tokens[(next() as usize) % tokens.len()]);
            }
            let chunk = 1 + (next() as usize) % 9;
            let limit = match next() % 3 {
                0 => 0,
                1 => 16,
                _ => usize::MAX,
            };
            if let Ok(rest) = split_store(doc.as_bytes(), chunk, limit, |_| true)
                && doc.contains("\"sessions\"")
            {
                // The scanner cuts structure; full JSON validation is the caller's parse. The
                // rest of a document that named the key must still contain the emptied array.
                assert!(
                    rest.windows(10).any(|window| window == b"\"sessions\""),
                    "sessions key disappeared for {doc:?}: {:?}",
                    String::from_utf8_lossy(&rest)
                );
            }
            // Arbitrary bytes, including invalid UTF-8 and control characters.
            let len = (next() % 96) as usize;
            let raw: Vec<u8> = (0..len).map(|_| (next() & 0xff) as u8).collect();
            let _ = split_store(raw.as_slice(), chunk, limit, |_| true);
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "scanner took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_damaged_or_missing_store_is_told_apart() {
        let text = store_text(&[session("a", 2)]);
        assert!(matches!(
            parse(&text[..text.len() / 2], "half"),
            Err(LoadFailure::Damaged)
        ));
        assert!(matches!(
            parse("not json", "junk"),
            Err(LoadFailure::Damaged)
        ));
        let bad = r#"{"version":4,"sessions":[{"messages":5}]}"#;
        assert!(matches!(
            parse(bad, "badsession"),
            Err(LoadFailure::Damaged)
        ));
        let missing = std::env::temp_dir().join("lumen-read-missing/none.json");
        assert!(matches!(
            parse_persisted(&missing),
            Err(LoadFailure::Unreadable)
        ));
    }

    /// Sessions over the slice limit are parsed from the file as a stream, in order, next to
    /// ones parsed from slices, on the sequential path and on the worker path.
    #[test]
    fn oversized_sessions_are_parsed_from_the_file_in_order() {
        let sessions = [
            session("a", 3),
            session("b", 60),
            session("c", 1),
            session("d", 80),
        ];
        let text = store_text(&sessions);
        let whole: Persisted = serde_json::from_str(&text).unwrap_or_else(|_| unreachable!());
        let dir = std::env::temp_dir().join(format!("lumen-read-big-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("sessions.json");
        let _ = fs::write(&path, &text);
        let size = text.len() as u64;
        for (tag, size_hint) in [("sequential", 0), ("workers", size.max(PARALLEL_MIN_BYTES))] {
            let file = File::open(&path).unwrap_or_else(|_| unreachable!());
            let split = parse_sessions(file, &path, size_hint, 1024);
            let ok = split.as_ref().is_ok_and(|(rest, parsed)| {
                let mut persisted: Persisted =
                    serde_json::from_slice(rest).unwrap_or_else(|_| unreachable!());
                persisted.sessions = parsed.clone();
                same(&persisted, &whole)
            });
            assert!(ok, "{tag}: {:?}", split.map(|(_, parsed)| parsed.len()));
        }
        let held: Vec<bool> = {
            let mut held = Vec::new();
            let _ = split_store(text.as_bytes(), 100, 1024, |element| {
                held.push(element.data.is_some());
                true
            });
            held
        };
        let mut lengths = Vec::new();
        let _ = split_store(text.as_bytes(), 100, usize::MAX, |element| {
            lengths.push(element.len);
            true
        });
        let expected: Vec<bool> = lengths.iter().map(|len| *len <= 1024).collect();
        assert_eq!(held, expected);
        let _ = fs::remove_dir_all(&dir);
    }
    /// One session with enough messages for several batches, a `"messages"` text inside a string
    /// and a nested key of that name: the held-out parse equals the whole parse.
    #[test]
    fn a_held_out_session_is_parsed_in_batches_in_order() {
        let mut big = session("a \"messages\":[", 0);
        big.title = r#"{"messages":[1,2]} "messages": ["#.into();
        big.messages = (0..30_000)
            .map(|n| Msg::user(format!("message {n} {}", "x".repeat(150))))
            .collect();
        let text = serde_json::to_string(&big).unwrap_or_default();
        assert!(text.len() > BATCH_BYTES * 2, "{}", text.len());
        let parsed = parse_held_out(text.as_bytes());
        assert!(parsed.is_some_and(|parsed| {
            serde_json::to_value(&parsed).ok() == serde_json::to_value(&big).ok()
        }));
        let empty = serde_json::to_string(&session("e", 0)).unwrap_or_default();
        assert!(parse_held_out(empty.as_bytes()).is_some_and(|s| s.messages.is_empty()));
        assert!(parse_held_out(&text.as_bytes()[..text.len() / 2]).is_none());
        let wrong = text.replacen("\"role\":\"User\"", "\"role\":\"Nobody\"", 1);
        assert!(parse_held_out(wrong.as_bytes()).is_none());
    }

    /// `cargo test --release -p lumen-state huge_session_bench -- --ignored --nocapture`, with
    /// `BENCH_MODE=slice|stream|batched` (one per process, so the peak memory of `/usr/bin/time -l`
    /// is that mode's) and `BENCH_MIB` (default 100): one session of that size in a store.
    #[test]
    #[ignore = "benchmark: run with --release --ignored --nocapture"]
    fn huge_session_bench() {
        use std::io::Write;
        let mib: usize = std::env::var("BENCH_MIB")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100);
        let dir = std::env::temp_dir().join(format!("lumen-huge-{mib}"));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("sessions.json");
        if fs::metadata(&path).map_or(true, |m| m.len() < (mib as u64) << 20) {
            let mut out =
                std::io::BufWriter::new(File::create(&path).unwrap_or_else(|_| unreachable!()));
            let _ = out.write_all(br#"{"version":4,"counter":9,"cwd":"/w","sessions":[{"id":"big","title":"big","messages":["#);
            let mut written = 0usize;
            let mut n = 0usize;
            while written < mib << 20 {
                let msg = Msg::user(format!(
                    "message {n} {} \"quoted\"\nline é {}",
                    "lorem ipsum dolor sit amet ".repeat(8 + n % 40),
                    "x".repeat(n % 300)
                ));
                let json = serde_json::to_string(&msg).unwrap_or_default();
                if n > 0 {
                    let _ = out.write_all(b",");
                }
                let _ = out.write_all(json.as_bytes());
                written += json.len() + 1;
                n += 1;
            }
            let _ = out.write_all(b"],\"updated\":7}]}");
            let _ = out.flush();
        }
        let size = fs::metadata(&path).map_or(0, |m| m.len());
        let mode = std::env::var("BENCH_MODE").unwrap_or_else(|_| "batched".into());
        let started = std::time::Instant::now();
        let messages = match mode.as_str() {
            "slice" => {
                let text = fs::read(&path).unwrap_or_default();
                let store: Persisted =
                    serde_json::from_slice(&text).unwrap_or_else(|_| unreachable!());
                store.sessions.first().map_or(0, |s| s.messages.len())
            }
            "scan" => {
                let file = File::open(&path).unwrap_or_else(|_| unreachable!());
                let mut count = 0;
                let _ = split_store(file, READ_CHUNK_BYTES, 0, |_| {
                    count += 1;
                    true
                });
                count
            }
            "scan-held" => {
                let file = File::open(&path).unwrap_or_else(|_| unreachable!());
                let mut count = 0;
                let _ = split_array(file, READ_CHUNK_BYTES, usize::MAX, b"sessions", |_| {
                    count += 1;
                    true
                });
                count
            }
            "stream" => {
                let reader = std::io::BufReader::with_capacity(
                    READ_CHUNK_BYTES,
                    File::open(&path).unwrap_or_else(|_| unreachable!()),
                );
                let store: Persisted =
                    serde_json::from_reader(reader).unwrap_or_else(|_| unreachable!());
                store.sessions.first().map_or(0, |s| s.messages.len())
            }
            _ => {
                let store = parse_persisted(&path).unwrap_or_else(|_| unreachable!());
                store.sessions.first().map_or(0, |s| s.messages.len())
            }
        };
        println!(
            "{mode}: {} MiB store, {messages} messages, {:.0} ms",
            size >> 20,
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}
