//! Re-reads inside one tool loop. A `read_file` that returns what an earlier result still shows
//! is answered with a short note, a changed file with its changed regions, and a loop that stops
//! learning anything from what it reads is ended.
//!
//! Everything here is checked against the transcript about to be sent. A new request, a
//! compacted or rewound chat and a subagent all start an empty [`ReadGuard`], so the first read
//! of each returns the whole content.

use super::context::{self, CLEARED, Limits, SMALL_RESULT_CHARS, result_slots};
use crate::config::truncate_chars;
use crate::types::{ChangeKindLine, ProviderError};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Tools whose repeated, identical answer teaches the model nothing.
const READ_ONLY: [&str; 7] = [
    "read_file",
    "list_dir",
    "glob",
    "search_files",
    "symbol_map",
    "file_hash",
    "web_fetch",
];
/// Changed-region answers kept on top of one full read before the file is sent whole again.
const MAX_DIFFS: usize = 4;
/// Repeated reads with nothing new in between before the model is told, and before the turn ends.
const STALL_REMIND: usize = 6;
const STALL_STOP: usize = 12;
/// Times old results may be cleared with nothing new learned before the turn ends.
const CLEAR_STOP: usize = 4;
/// Longest path named in a note.
const PATH_CHARS: usize = 160;

/// A `read_file` result that has not been sent yet.
struct Pending {
    key: String,
    path: String,
    ranged: bool,
    body: String,
}

/// A result of this transcript, by its position among all results, and the text it held.
type Piece = (usize, String);

/// What the model has seen of one file and range: the newest content, and the results that
/// together show it (the full read, then each set of changes).
struct Known {
    body: String,
    pieces: Vec<Piece>,
}

impl Known {
    fn whole(at: usize, body: String) -> Self {
        Self {
            pieces: vec![(at, body.clone())],
            body,
        }
    }
}

/// A result that was shortened because earlier ones show the rest.
struct Short {
    key: String,
    shown: Piece,
    bases: Vec<Piece>,
    body: String,
}

/// The reads of one tool loop.
#[derive(Default)]
pub(crate) struct ReadGuard {
    pending: Vec<Pending>,
    known: HashMap<String, Known>,
    shortened: Vec<Short>,
    /// Results already in the transcript at the last request.
    sent: usize,
    /// Hashes of every call with its answer.
    seen: HashSet<u64>,
    repeated: usize,
    cleared: usize,
}

fn shows(slots: &[&mut Value], (at, text): &Piece) -> bool {
    slots
        .get(*at)
        .and_then(|slot| slot.as_str())
        .is_some_and(|held| held.starts_with(text.as_str()))
}

fn read_key(args: &str) -> Option<(String, String, bool)> {
    let args = super::tool_json::parse_tool_arguments(args).ok()?;
    let path = args["path"].as_str()?;
    let (offset, limit) = (&args["offset"], &args["limit"]);
    Some((
        json!([path, offset, limit]).to_string(),
        truncate_chars(path, PATH_CHARS),
        !offset.is_null() || !limit.is_null(),
    ))
}

/// The changed regions between two answers of the same read, when they can be shown faithfully
/// and are smaller than the new answer.
fn changes(path: &str, ranged: bool, old: &str, new: &str) -> Option<String> {
    // The line diff ignores line endings, so a change of those needs the whole text.
    let endings = |text: &str| (text.matches('\r').count(), text.ends_with('\n'));
    if endings(old) != endings(new) {
        return None;
    }
    let preview = super::patch::text_diff_preview(path, Some(old), Some(new));
    if preview.truncated {
        return None;
    }
    let mut out = format!(
        "[{path} changed since your earlier read_file above. Only the changed regions follow.]\n"
    );
    let mut any = false;
    for hunk in preview.files.iter().flat_map(|file| &file.hunks) {
        any = true;
        // A ranged read numbers its own rows; its hunk positions are not file lines.
        out.push_str(if ranged { "@@" } else { &hunk.header });
        out.push('\n');
        for line in &hunk.lines {
            out.push(match line.kind {
                ChangeKindLine::Added => '+',
                ChangeKindLine::Removed => '-',
                ChangeKindLine::Context => ' ',
            });
            out.push_str(&line.text);
            out.push('\n');
        }
    }
    (any && out.len() < new.len()).then_some(out)
}

impl ReadGuard {
    /// Record one finished call. `result` is the text its tool message holds.
    pub(crate) fn note(&mut self, name: &str, args: &str, result: &str, failed: bool) {
        if failed {
            return;
        }
        let mut hasher = DefaultHasher::new();
        (name, args, result).hash(&mut hasher);
        if self.seen.insert(hasher.finish()) {
            self.repeated = 0;
            self.cleared = 0;
        } else if READ_ONLY.contains(&name) {
            self.repeated += 1;
        }
        if name == "read_file"
            && result.len() > SMALL_RESULT_CHARS
            && let Some((key, path, ranged)) = read_key(args)
        {
            self.pending.push(Pending {
                key,
                path,
                ranged,
                body: result.to_owned(),
            });
        }
    }

    /// Ready `messages` for the next request: shorten new re-reads, clear old results as
    /// [`context::trim`] does, and drop any note whose earlier content that removed.
    /// Returns how many results were cleared, or why the turn has to stop.
    pub(crate) fn trim(
        &mut self,
        messages: &mut [Value],
        fixed: usize,
        limits: Limits,
    ) -> Result<usize, ProviderError> {
        if self.repeated >= STALL_STOP {
            return Err(ProviderError::Api(format!(
                "the agent read the same content {} times without learning anything new and was \
                 stopped; send \"continue\" and say what it should do with what it has read",
                self.repeated
            )));
        }
        let unsent = self.sent;
        self.shorten(messages);
        let cleared = context::trim(messages, fixed, limits);
        self.restore(messages, unsent);
        if cleared > 0 {
            self.cleared += 1;
            if self.cleared >= CLEAR_STOP {
                return Err(ProviderError::Api(format!(
                    "old tool results were cleared {CLEAR_STOP} times to fit the context window \
                     while the agent only re-read the same content, so it was stopped; ask for a \
                     narrower step or pick a model with a larger window"
                )));
            }
        }
        Ok(cleared)
    }

    fn shorten(&mut self, messages: &mut [Value]) {
        let mut slots = result_slots(messages);
        let unsent = self.sent.min(slots.len());
        self.sent = slots.len();
        // Calls finish in transcript order: match from the newest result backwards.
        let mut end = slots.len();
        let mut found = Vec::new();
        for read in std::mem::take(&mut self.pending).into_iter().rev() {
            let held = |slot: &&mut Value| slot.as_str() == Some(read.body.as_str());
            if let Some(offset) = slots[unsent..end].iter().rposition(held) {
                end = unsent + offset;
                found.push((end, read));
            }
        }
        for (at, read) in found.into_iter().rev() {
            let earlier = self.known.get_mut(&read.key).filter(|known| {
                known
                    .pieces
                    .iter()
                    .all(|piece| piece.0 < at && shows(&slots, piece))
            });
            let Some(known) = earlier else {
                self.known.insert(read.key, Known::whole(at, read.body));
                continue;
            };
            let bases = known.pieces.clone();
            let text = if known.body == read.body {
                format!(
                    "[unchanged: {} still reads exactly as your earlier read_file above shows, \
                     so its {} characters are not repeated]",
                    read.path,
                    read.body.chars().count()
                )
            } else if known.pieces.len() <= MAX_DIFFS
                && let Some(diff) = changes(&read.path, read.ranged, &known.body, &read.body)
            {
                known.pieces.push((at, diff.clone()));
                known.body.clone_from(&read.body);
                diff
            } else {
                *known = Known::whole(at, read.body);
                continue;
            };
            *slots[at] = json!(text);
            self.shortened.push(Short {
                key: read.key,
                shown: (at, text),
                bases,
                body: read.body,
            });
        }
        if self.repeated >= STALL_REMIND
            && let Some(slot) = slots.last_mut()
            && let Some(text) = slot.as_str()
        {
            **slot = json!(format!(
                "{text}\n[the last {} reads returned nothing new; act on what you have read, or \
                 ask the user]",
                self.repeated
            ));
        }
    }

    /// A note must never outlive what it points at. One the model has not seen yet gets its
    /// content back; an older one is cleared like any other old result.
    fn restore(&mut self, messages: &mut [Value], unsent: usize) {
        let mut slots = result_slots(messages);
        let newest = slots.len().saturating_sub(1);
        let known = &mut self.known;
        self.shortened.retain(|short| {
            let at = short.shown.0;
            // Cleared by the trim itself: it no longer claims anything.
            if !shows(&slots, &short.shown) {
                return false;
            }
            if short.bases.iter().all(|base| shows(&slots, base)) {
                return true;
            }
            if at >= unsent || at == newest {
                *slots[at] = json!(short.body);
                known.insert(short.key.clone(), Known::whole(at, short.body.clone()));
            } else {
                *slots[at] = json!(CLEARED);
                known.remove(&short.key);
            }
            false
        });
    }
}

#[cfg(test)]
#[path = "reread_tests.rs"]
mod tests;
