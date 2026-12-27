//! Append-only recovery log: periodic full checkpoints plus per-save session deltas.
//!
//! A checkpoint line is `{"version","ts","snapshot": <store>}` (the original format, so
//! older builds still read it). A delta line carries only the sessions that changed since
//! the writer's previous line, the new session order, and the settings part of the store:
//! `{"version","ts","delta":{"upsert":[..],"order":[ids],"rest":<store without sessions>}}`.
//! Recovery replays the deltas that follow the newest usable checkpoint.

use std::collections::HashMap;

use lumen_core::session::Session;
use serde::{Deserialize, Serialize};

use super::store::Persisted;

/// A change to one session relative to its previous stored copy: the session metadata and
/// the messages after the unchanged prefix. Applying it truncates the old messages to
/// `prefix` and extends them with `tail`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SessionPatch {
    pub(super) id: String,
    pub(super) prefix: usize,
    pub(super) meta: Session,
    pub(super) tail: Vec<lumen_core::session::Msg>,
}

impl SessionPatch {
    /// Apply to `session`; false when the base does not have enough messages for `prefix`.
    pub(super) fn apply_to(&self, session: &mut Session) -> bool {
        if self.prefix > session.messages.len() {
            return false;
        }
        session.id.clone_from(&self.meta.id);
        session.parent_id.clone_from(&self.meta.parent_id);
        session.title.clone_from(&self.meta.title);
        session.badge.clone_from(&self.meta.badge);
        session.badge_color = self.meta.badge_color;
        session.updated = self.meta.updated;
        session.unread = self.meta.unread;
        session.messages.truncate(self.prefix);
        session.messages.extend(self.tail.iter().cloned());
        true
    }
}

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    snapshot: Option<Persisted>,
    #[serde(default)]
    delta: Option<Delta>,
}

#[derive(Deserialize)]
pub(super) struct Delta {
    #[serde(default)]
    upsert: Vec<Session>,
    #[serde(default)]
    patches: Vec<SessionPatch>,
    #[serde(default)]
    order: Vec<String>,
    rest: Persisted,
}

fn apply(base: Persisted, delta: Delta) -> Persisted {
    let mut by_id: HashMap<String, Session> = base
        .sessions
        .into_iter()
        .map(|session| (session.id.clone(), session))
        .collect();
    for session in delta.upsert {
        by_id.insert(session.id.clone(), session);
    }
    for patch in delta.patches {
        if let Some(session) = by_id.get_mut(&patch.id) {
            let _ = patch.apply_to(session);
        }
    }
    let sessions = delta
        .order
        .iter()
        .filter_map(|id| by_id.remove(id))
        .collect();
    Persisted {
        sessions,
        ..delta.rest
    }
}

/// Apply a parsed delta line in place; returns false when the line had no delta.
pub(super) fn apply_delta(base: &mut Persisted, delta: Delta) -> bool {
    let mut by_id: HashMap<String, Session> = base
        .sessions
        .drain(..)
        .map(|session| (session.id.clone(), session))
        .collect();
    for session in delta.upsert {
        by_id.insert(session.id.clone(), session);
    }
    for patch in delta.patches {
        if let Some(session) = by_id.get_mut(&patch.id) {
            let _ = patch.apply_to(session);
        }
    }
    let sessions = delta
        .order
        .iter()
        .filter_map(|id| by_id.remove(id))
        .collect();
    base.sessions = sessions;
    let rest = delta.rest;
    base.version = rest.version;
    base.active = rest.active;
    base.provider = rest.provider;
    base.model = rest.model;
    base.effort = rest.effort;
    base.mode = rest.mode;
    base.total_tokens = rest.total_tokens;
    base.total_cost = rest.total_cost;
    base.cwd = rest.cwd;
    base.counter = rest.counter;
    base.keepawake = rest.keepawake;
    base.notify = rest.notify;
    base.tabs = rest.tabs;
    base.theme_dark = rest.theme_dark;
    base.open_tabs = rest.open_tabs;
    base.sample_data = rest.sample_data;
    base.draft = rest.draft;
    base.cursor = rest.cursor;
    base.sidebar_open = rest.sidebar_open;
    base.sidebar_width = rest.sidebar_width;
    base.inspector_open = rest.inspector_open;
    base.inspector_width = rest.inspector_width;
    base.inspector_wide = rest.inspector_wide;
    base.inspector_tab = rest.inspector_tab;
    base.ui_zoom = rest.ui_zoom;
    base.split_terminal = rest.split_terminal;
    base.split_ratio = rest.split_ratio;
    base.dock = rest.dock;
    base.split_diff = rest.split_diff;
    base.approval = rest.approval;
    base.focus = rest.focus;
    base.viewer_path = rest.viewer_path;
    base.viewer_scroll = rest.viewer_scroll;
    base.open_buffers = rest.open_buffers;
    base.viewer_cursor = rest.viewer_cursor;
    base.recent_files = rest.recent_files;
    base.recent_workspaces = rest.recent_workspaces;
    base.inbox = rest.inbox;
    base.muted_workspaces = rest.muted_workspaces;
    base.workspace_meta = rest.workspace_meta;
    base.workspace_sessions = rest.workspace_sessions;
    base.diag_completed = rest.diag_completed;
    base.vim_mode = rest.vim_mode;
    base.format_on_save = rest.format_on_save;
    base.hide_turn_diffs = rest.hide_turn_diffs;
    base.remote_schemas = rest.remote_schemas;
    base.tool_models = rest.tool_models;
    true
}

/// Offer reconstructed stores from `text`, newest first, until `accept` takes one.
///
/// Unparseable lines (a torn last write) and deltas without a checkpoint are skipped.
#[cfg(test)]
pub(super) fn recover(text: &str, accept: impl FnMut(Persisted) -> bool) -> bool {
    recover_lines(
        text.lines().rev().map(|line| Ok(line.as_bytes().to_vec())),
        accept,
    )
}

/// [`recover`] over lines newest first, as [`ReverseLines`] yields them; an `Err` is a line that
/// could not be read or was too long to be one of ours, and is skipped like a torn one.
pub(super) fn recover_lines(
    lines: impl Iterator<Item = Result<Vec<u8>, ()>>,
    mut accept: impl FnMut(Persisted) -> bool,
) -> bool {
    let mut deltas: Vec<Delta> = Vec::new();
    for line in lines {
        let Ok(line) = line else {
            continue;
        };
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Line>(line) else {
            continue;
        };
        if let Some(snapshot) = record.snapshot {
            // `deltas` holds the lines after this checkpoint, newest first.
            let store = std::mem::take(&mut deltas)
                .into_iter()
                .rev()
                .fold(snapshot, apply);
            if accept(store) {
                return true;
            }
        } else if let Some(delta) = record.delta {
            deltas.push(delta);
        }
    }
    false
}

/// The lines of a file, last first, read backwards in chunks: recovery wants the newest
/// checkpoint and the deltas after it, usually the last few lines of a log that can be tens of
/// MiB, so nothing older than what it takes is read. A line longer than `max_line` is yielded as
/// `Err(())` without being held.
pub(super) struct ReverseLines<R> {
    file: R,
    /// Bytes of the file before `buf` still unread.
    pos: u64,
    /// Unyielded bytes; the first line in it may continue before it.
    buf: Vec<u8>,
    max_line: usize,
    chunk: u64,
    /// Dropping the current (oversized) line until its start.
    skipping: bool,
}

const REVERSE_CHUNK: u64 = 256 * 1024;

impl<R: std::io::Read + std::io::Seek> ReverseLines<R> {
    pub(super) fn new(file: R, max_line: usize) -> std::io::Result<Self> {
        Self::with_chunk(file, max_line, REVERSE_CHUNK)
    }

    fn with_chunk(mut file: R, max_line: usize, chunk: u64) -> std::io::Result<Self> {
        let pos = file.seek(std::io::SeekFrom::End(0))?;
        Ok(Self {
            file,
            pos,
            buf: Vec::new(),
            max_line,
            chunk: chunk.max(1),
            skipping: false,
        })
    }

    /// Prepend the previous chunk to `buf`; false at the start of the file.
    fn fill(&mut self) -> std::io::Result<bool> {
        if self.pos == 0 {
            return Ok(false);
        }
        let take = self.pos.min(self.chunk);
        self.pos -= take;
        self.file.seek(std::io::SeekFrom::Start(self.pos))?;
        let mut chunk = vec![0u8; usize::try_from(take).unwrap_or(0)];
        self.file.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&self.buf);
        self.buf = chunk;
        Ok(true)
    }
}

impl<R: std::io::Read + std::io::Seek> Iterator for ReverseLines<R> {
    type Item = Result<Vec<u8>, ()>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(at) = self.buf.iter().rposition(|&byte| byte == b'\n') {
                let line = self.buf.split_off(at + 1);
                self.buf.pop();
                if std::mem::take(&mut self.skipping) {
                    // The tail of an oversized line: it was reported when it began.
                    continue;
                }
                return Some(if line.len() > self.max_line {
                    Err(())
                } else {
                    Ok(line)
                });
            }
            // No newline in `buf`: it is the head of a line that starts earlier (or the first line).
            if self.buf.len() > self.max_line && !self.skipping {
                self.skipping = true;
                self.buf.clear();
                return Some(Err(()));
            }
            if self.skipping {
                self.buf.clear();
            }
            match self.fill() {
                Ok(true) => {}
                Ok(false) => {
                    let rest = std::mem::take(&mut self.buf);
                    if std::mem::take(&mut self.skipping) || rest.is_empty() {
                        return None;
                    }
                    return Some(Ok(rest));
                }
                Err(_) => {
                    self.pos = 0;
                    self.buf.clear();
                    return Some(Err(()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, text: &str, updated: u64) -> Session {
        Session {
            id: id.into(),
            parent_id: None,
            title: id.into(),
            badge: String::new(),
            badge_color: 0,
            messages: vec![lumen_core::session::Msg::user(text)],
            updated,
            unread: false,
        }
    }

    fn store(sessions: Vec<Session>, counter: u64) -> Persisted {
        let text = format!(r#"{{"version":3,"counter":{counter}}}"#);
        let mut store: Persisted = serde_json::from_str(&text).unwrap_or_else(|_| unreachable!());
        store.sessions = sessions;
        store
    }

    fn line_checkpoint(store: &Persisted) -> String {
        serde_json::json!({"version": 3, "ts": 1, "snapshot": store}).to_string()
    }

    fn line_delta(upsert: &[Session], order: &[&str], counter: u64) -> String {
        let rest = store(vec![], counter);
        serde_json::json!({
            "version": 3, "ts": 2,
            "delta": {"upsert": upsert, "order": order, "rest": rest}
        })
        .to_string()
    }

    #[test]
    fn deltas_replay_over_the_checkpoint_in_order() {
        let base = store(vec![session("a", "one", 1), session("b", "two", 2)], 5);
        let log = [
            line_checkpoint(&base),
            line_delta(&[session("a", "one edited", 3)], &["a", "b"], 6),
            line_delta(&[session("c", "three", 4)], &["c", "a"], 7),
        ]
        .join("\n");
        let mut got = None;
        assert!(recover(&log, |store| {
            got = Some(store);
            true
        }));
        let got = got.unwrap_or_else(|| unreachable!());
        let ids: Vec<&str> = got.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            ["c", "a"],
            "order follows the last delta; b was dropped"
        );
        assert_eq!(got.sessions[1].messages[0].text, "one edited");
        assert_eq!(got.counter, 7, "settings come from the last delta");
    }

    #[test]
    fn torn_last_line_and_orphan_deltas_are_skipped() {
        let base = store(vec![session("a", "one", 1)], 1);
        let log = [
            line_delta(&[session("z", "orphan", 9)], &["z"], 9),
            line_checkpoint(&base),
            line_delta(&[session("a", "newer", 2)], &["a"], 2),
            r#"{"version":3,"ts":3,"delta":{"upsert":[{"id":"#.to_owned(),
        ]
        .join("\n");
        let mut got = None;
        assert!(recover(&log, |store| {
            got = Some(store);
            true
        }));
        let got = got.unwrap_or_else(|| unreachable!());
        assert_eq!(got.sessions.len(), 1);
        assert_eq!(got.sessions[0].messages[0].text, "newer");
    }

    #[test]
    fn rejected_checkpoint_falls_back_to_the_older_one() {
        let empty = store(vec![], 1);
        let full = store(vec![session("a", "kept", 1)], 1);
        let log = [line_checkpoint(&full), line_checkpoint(&empty)].join("\n");
        let mut offers = 0;
        assert!(recover(&log, |store| {
            offers += 1;
            !store.sessions.is_empty()
        }));
        assert_eq!(offers, 2);
    }

    #[test]
    fn old_format_checkpoints_still_load() {
        // A line exactly as the previous build wrote it: no delta key at all.
        let base = store(vec![session("a", "legacy", 1)], 1);
        let legacy = serde_json::json!({"version": 3, "ts": 5, "snapshot": base}).to_string();
        assert!(recover(&legacy, |store| store.sessions.len() == 1));
    }

    fn reverse(text: &[u8], max_line: usize, chunk: u64) -> Vec<Result<String, ()>> {
        ReverseLines::with_chunk(std::io::Cursor::new(text.to_vec()), max_line, chunk)
            .unwrap_or_else(|_| unreachable!())
            .map(|line| line.map(|bytes| String::from_utf8(bytes).unwrap_or_default()))
            .collect()
    }

    #[test]
    fn reverse_lines_match_lines_rev_for_every_chunk_size() {
        for text in [
            "",
            "a",
            "a\n",
            "a\nb",
            "a\nb\n",
            "\n\nab\n\ncde",
            "one\ntwo\nthree\n",
        ] {
            let expected: Vec<_> = text.lines().rev().map(|l| Ok(l.to_owned())).collect();
            for chunk in [1, 2, 3, 5, 64] {
                let got: Vec<_> = reverse(text.as_bytes(), 1 << 20, chunk)
                    .into_iter()
                    .filter(|line| !matches!(line, Ok(l) if l.is_empty()))
                    .collect();
                let want: Vec<_> = expected
                    .iter()
                    .filter(|line| !matches!(line, Ok(l) if l.is_empty()))
                    .cloned()
                    .collect();
                assert_eq!(got, want, "{text:?} chunk {chunk}");
            }
        }
    }

    #[test]
    fn an_oversized_line_is_reported_once_and_not_held() {
        let text = format!("first\n{}\nlast\n", "x".repeat(50));
        for chunk in [1, 4, 7, 1000] {
            let got: Vec<_> = reverse(text.as_bytes(), 10, chunk)
                .into_iter()
                .filter(|line| !matches!(line, Ok(l) if l.is_empty()))
                .collect();
            assert_eq!(
                got,
                vec![Ok("last".to_owned()), Err(()), Ok("first".to_owned())],
                "chunk {chunk}"
            );
        }
    }

    #[test]
    fn recover_lines_reads_only_what_it_needs_from_a_log_file() {
        let base = store(vec![session("a", "one", 1)], 1);
        let mut text = [
            line_checkpoint(&base),
            line_delta(&[session("a", "newer", 2)], &["a"], 2),
        ]
        .join("\n");
        text.push('\n');
        let mut got = None;
        let lines = ReverseLines::with_chunk(std::io::Cursor::new(text.into_bytes()), 1 << 20, 16)
            .unwrap_or_else(|_| unreachable!());
        assert!(recover_lines(lines, |store| {
            got = Some(store);
            true
        }));
        assert_eq!(
            got.map(|s| s.sessions[0].messages[0].text.clone())
                .as_deref(),
            Some("newer")
        );
    }
}
