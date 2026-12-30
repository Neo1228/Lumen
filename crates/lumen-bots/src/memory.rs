//! `MEMORY.md`: one bullet per fact, each with a stable anchor, a line cap, duplicate detection
//! and an append-only history so any change can be undone.

use std::io::Write;
use std::path::Path;

use lumen_common::hash::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::home::{self, HomeError, MEMORY_FILE};

/// Most facts one memory keeps.
pub(crate) const MEMORY_CAP: usize = 200;
/// Longest single fact, in characters.
pub(crate) const FACT_MAX_CHARS: usize = 600;
const HEADER: &str = "# Memory\n\n";
const ANCHOR_OPEN: &str = "<!-- m:";
const ANCHOR_CLOSE: &str = " -->";

/// One remembered fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub anchor: String,
    pub text: String,
}

/// Why a memory change was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryError {
    Empty,
    TooLong,
    Duplicate,
    Full,
    Missing,
}

impl std::fmt::Display for MemoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "nothing to remember",
            Self::TooLong => "that fact is too long",
            Self::Duplicate => "already in memory",
            Self::Full => "memory is full",
            Self::Missing => "no such fact",
        })
    }
}

impl std::error::Error for MemoryError {}

/// The parsed memory file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    facts: Vec<Fact>,
    /// Lines that are not facts (headings, hand-written notes) kept verbatim before the facts.
    preamble: Vec<String>,
}

pub(crate) fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn derive_anchor(text: &str, taken: &[Fact]) -> String {
    let base = sha256_hex(normalize(text).to_lowercase().as_bytes());
    let mut len = 8;
    loop {
        let candidate = &base[..len.min(base.len())];
        if !taken.iter().any(|fact| fact.anchor == candidate) || len >= base.len() {
            return candidate.to_owned();
        }
        len += 2;
    }
}

impl Memory {
    /// Parse `MEMORY.md` text. Bullets become facts; a bullet without an anchor gets one derived
    /// from its text; everything else is kept as preamble.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut memory = Self::default();
        for line in text.lines() {
            let Some(bullet) = line.trim_start().strip_prefix("- ") else {
                if memory.facts.is_empty() {
                    memory.preamble.push(line.to_owned());
                }
                continue;
            };
            let (body, anchor) = match bullet.rfind(ANCHOR_OPEN) {
                Some(at) if bullet.trim_end().ends_with(ANCHOR_CLOSE.trim()) => {
                    let tag = bullet[at + ANCHOR_OPEN.len()..]
                        .trim_end()
                        .trim_end_matches("-->")
                        .trim();
                    (bullet[..at].trim_end(), Some(tag.to_owned()))
                }
                _ => (bullet.trim_end(), None),
            };
            let text = normalize(body);
            if text.is_empty() {
                continue;
            }
            let anchor = match anchor {
                Some(tag) if !tag.is_empty() && !memory.facts.iter().any(|f| f.anchor == tag) => {
                    tag
                }
                _ => derive_anchor(&text, &memory.facts),
            };
            memory.facts.push(Fact { anchor, text });
        }
        while memory
            .preamble
            .last()
            .is_some_and(|line| line.trim().is_empty())
        {
            memory.preamble.pop();
        }
        memory
    }

    /// The facts in file order.
    #[must_use]
    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// Render back to file text.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = if self.preamble.is_empty() {
            HEADER.to_owned()
        } else {
            let mut head = self.preamble.join("\n");
            head.push_str("\n\n");
            head
        };
        for fact in &self.facts {
            out.push_str(&format!(
                "- {} {ANCHOR_OPEN}{}{ANCHOR_CLOSE}\n",
                fact.text, fact.anchor
            ));
        }
        out
    }

    /// Add a fact and return its anchor.
    ///
    /// # Errors
    /// Refuses empty, oversized and duplicate facts and a full memory.
    pub fn add(&mut self, text: &str) -> Result<String, MemoryError> {
        let text = normalize(text);
        if text.is_empty() {
            return Err(MemoryError::Empty);
        }
        if text.chars().count() > FACT_MAX_CHARS {
            return Err(MemoryError::TooLong);
        }
        if self
            .facts
            .iter()
            .any(|f| f.text.eq_ignore_ascii_case(&text))
        {
            return Err(MemoryError::Duplicate);
        }
        if self.facts.len() >= MEMORY_CAP {
            return Err(MemoryError::Full);
        }
        let anchor = derive_anchor(&text, &self.facts);
        self.facts.push(Fact {
            anchor: anchor.clone(),
            text,
        });
        Ok(anchor)
    }

    /// Remove the fact with `anchor` and return it.
    ///
    /// # Errors
    /// [`MemoryError::Missing`] when no fact has that anchor.
    pub fn forget(&mut self, anchor: &str) -> Result<Fact, MemoryError> {
        let at = self
            .facts
            .iter()
            .position(|f| f.anchor == anchor)
            .ok_or(MemoryError::Missing)?;
        Ok(self.facts.remove(at))
    }

    /// Replace the text of the fact with `anchor`; returns the previous text.
    ///
    /// # Errors
    /// Same refusals as [`Memory::add`], and `Missing` for an unknown anchor.
    pub fn edit(&mut self, anchor: &str, text: &str) -> Result<String, MemoryError> {
        let text = normalize(text);
        if text.is_empty() {
            return Err(MemoryError::Empty);
        }
        if text.chars().count() > FACT_MAX_CHARS {
            return Err(MemoryError::TooLong);
        }
        if self
            .facts
            .iter()
            .any(|f| f.anchor != anchor && f.text.eq_ignore_ascii_case(&text))
        {
            return Err(MemoryError::Duplicate);
        }
        let fact = self
            .facts
            .iter_mut()
            .find(|f| f.anchor == anchor)
            .ok_or(MemoryError::Missing)?;
        Ok(std::mem::replace(&mut fact.text, text))
    }

    /// Insert `fact` back at `index` (used by undo of a forget).
    fn restore(&mut self, index: usize, fact: Fact) {
        let at = index.min(self.facts.len());
        self.facts.insert(at, fact);
    }

    /// Drop duplicate facts (case-insensitive), keeping the first of each; returns how many went.
    pub fn tidy(&mut self) -> usize {
        let before = self.facts.len();
        let mut seen: Vec<String> = Vec::new();
        self.facts.retain(|fact| {
            let key = fact.text.to_lowercase();
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        before - self.facts.len()
    }
}

/// One recorded change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub at: u64,
    /// Who changed it: `you`, `bot`, `tidy`, `undo`.
    pub source: String,
    /// `add`, `forget`, `edit` or `tidy`.
    pub op: String,
    pub anchor: String,
    pub before: String,
    pub after: String,
    /// Position the fact had, so undoing a forget puts it back.
    #[serde(default)]
    pub index: usize,
}

/// Memory of one bot: the file plus its history log.
#[derive(Clone, Debug)]
pub struct MemoryFiles<'a> {
    home: &'a Path,
}

impl<'a> MemoryFiles<'a> {
    /// Memory in the bot home folder `home`.
    #[must_use]
    pub const fn new(home: &'a Path) -> Self {
        Self { home }
    }

    fn history_path(&self) -> std::path::PathBuf {
        self.home.join("memory").join("history.jsonl")
    }

    /// Load the memory (empty when the file is missing).
    ///
    /// # Errors
    /// Fails on I/O errors and files over the size cap.
    pub fn load(&self) -> Result<Memory, HomeError> {
        Ok(Memory::parse(&home::read_text(
            &self.home.join(MEMORY_FILE),
        )?))
    }

    /// Save the memory text.
    ///
    /// # Errors
    /// Fails on I/O errors.
    pub fn save(&self, memory: &Memory) -> Result<(), HomeError> {
        home::write_checked(&self.home.join(MEMORY_FILE), &memory.render(), None).map(|_| ())
    }

    fn record(&self, entry: &HistoryEntry) -> std::io::Result<()> {
        let path = self.history_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
        writeln!(file, "{line}")
    }

    /// The history, oldest first; unreadable lines are skipped.
    #[must_use]
    pub fn history(&self) -> Vec<HistoryEntry> {
        std::fs::read_to_string(self.history_path())
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Add a fact and log it.
    ///
    /// # Errors
    /// [`MemoryError`] text wrapped as `io::Error::other` is never used: refusals come back as `Ok(Err(..))`.
    pub fn add(
        &self,
        text: &str,
        source: &str,
        now: u64,
    ) -> Result<Result<String, MemoryError>, HomeError> {
        let mut memory = self.load()?;
        let anchor = match memory.add(text) {
            Ok(anchor) => anchor,
            Err(refusal) => return Ok(Err(refusal)),
        };
        self.save(&memory)?;
        let after = memory
            .facts()
            .last()
            .map(|f| f.text.clone())
            .unwrap_or_default();
        self.record(&HistoryEntry {
            at: now,
            source: source.to_owned(),
            op: "add".to_owned(),
            anchor: anchor.clone(),
            before: String::new(),
            after,
            index: memory.facts().len().saturating_sub(1),
        })?;
        Ok(Ok(anchor))
    }

    /// Forget a fact and log it.
    ///
    /// # Errors
    /// I/O failures; an unknown anchor comes back as `Ok(Err(Missing))`.
    pub fn forget(
        &self,
        anchor: &str,
        source: &str,
        now: u64,
    ) -> Result<Result<(), MemoryError>, HomeError> {
        let mut memory = self.load()?;
        let index = memory
            .facts()
            .iter()
            .position(|f| f.anchor == anchor)
            .unwrap_or(0);
        let fact = match memory.forget(anchor) {
            Ok(fact) => fact,
            Err(refusal) => return Ok(Err(refusal)),
        };
        self.save(&memory)?;
        self.record(&HistoryEntry {
            at: now,
            source: source.to_owned(),
            op: "forget".to_owned(),
            anchor: fact.anchor,
            before: fact.text,
            after: String::new(),
            index,
        })?;
        Ok(Ok(()))
    }

    /// Edit a fact and log it.
    ///
    /// # Errors
    /// I/O failures; refusals come back as `Ok(Err(..))`.
    pub fn edit(
        &self,
        anchor: &str,
        text: &str,
        source: &str,
        now: u64,
    ) -> Result<Result<(), MemoryError>, HomeError> {
        let mut memory = self.load()?;
        let before = match memory.edit(anchor, text) {
            Ok(before) => before,
            Err(refusal) => return Ok(Err(refusal)),
        };
        self.save(&memory)?;
        let after = memory
            .facts()
            .iter()
            .find(|f| f.anchor == anchor)
            .map(|f| f.text.clone())
            .unwrap_or_default();
        self.record(&HistoryEntry {
            at: now,
            source: source.to_owned(),
            op: "edit".to_owned(),
            anchor: anchor.to_owned(),
            before,
            after,
            index: 0,
        })?;
        Ok(Ok(()))
    }

    /// Remove duplicate facts and log each removal.
    ///
    /// # Errors
    /// I/O failures.
    pub fn tidy(&self, now: u64) -> Result<usize, HomeError> {
        let mut memory = self.load()?;
        let before = memory.facts().to_vec();
        let removed = memory.tidy();
        if removed == 0 {
            return Ok(0);
        }
        self.save(&memory)?;
        for (index, fact) in before.iter().enumerate() {
            if !memory.facts().iter().any(|kept| kept.anchor == fact.anchor) {
                self.record(&HistoryEntry {
                    at: now,
                    source: "tidy".to_owned(),
                    op: "forget".to_owned(),
                    anchor: fact.anchor.clone(),
                    before: fact.text.clone(),
                    after: String::new(),
                    index,
                })?;
            }
        }
        Ok(removed)
    }

    /// Replace the facts with a model's tidied list, keeping the preamble and reusing anchors
    /// of unchanged facts. Logs one snapshot entry (`tidy-model`) that [`MemoryFiles::undo`] can
    /// restore. Returns the number of facts that changed (removed, added or rewritten).
    ///
    /// # Errors
    /// I/O failures.
    pub(crate) fn replace_with_model(
        &self,
        facts: &[String],
        now: u64,
    ) -> Result<usize, HomeError> {
        let old = self.load()?;
        if facts.is_empty()
            || facts.len() == old.facts().len()
                && facts
                    .iter()
                    .zip(old.facts())
                    .all(|(new, old)| new.eq_ignore_ascii_case(&old.text))
        {
            return Ok(0);
        }
        let old_render = old.render();
        let mut next = Memory::parse(&old.preamble.join("\n"));
        let mut changed = old.facts().len().saturating_sub(facts.len());
        let mut used: Vec<String> = Vec::new();
        for (index, text) in facts.iter().enumerate() {
            if let Some(old_fact) = old
                .facts()
                .iter()
                .find(|old| old.text.eq_ignore_ascii_case(text))
                && !used.contains(&old_fact.anchor)
            {
                used.push(old_fact.anchor.clone());
                next.facts.push(Fact {
                    anchor: old_fact.anchor.clone(),
                    text: normalize(text),
                });
                continue;
            }
            let anchor = derive_anchor(text, &next.facts);
            next.facts.push(Fact {
                anchor,
                text: normalize(text),
            });
            if old
                .facts()
                .get(index)
                .is_some_and(|old_fact| !old_fact.text.eq_ignore_ascii_case(text))
            {
                changed += 1;
            }
        }
        let new_render = next.render();
        if new_render == old_render {
            return Ok(0);
        }
        self.save(&next)?;
        self.record(&HistoryEntry {
            at: now,
            source: "model".to_owned(),
            op: "tidy-model".to_owned(),
            anchor: String::new(),
            before: old_render,
            after: new_render,
            index: 0,
        })?;
        Ok(changed.max(1))
    }

    /// Undo the change recorded in `entry` and log the undo. Returns `false` when the memory no
    /// longer matches (the fact was changed again).
    ///
    /// # Errors
    /// I/O failures.
    pub fn undo(&self, entry: &HistoryEntry, now: u64) -> Result<bool, HomeError> {
        let mut memory = self.load()?;
        let done = match entry.op.as_str() {
            "add" => memory.forget(&entry.anchor).is_ok(),
            "forget" => {
                if memory
                    .facts()
                    .iter()
                    .any(|f| f.anchor == entry.anchor || f.text == entry.before)
                {
                    false
                } else {
                    memory.restore(
                        entry.index,
                        Fact {
                            anchor: entry.anchor.clone(),
                            text: entry.before.clone(),
                        },
                    );
                    true
                }
            }
            "edit" => memory.edit(&entry.anchor, &entry.before).is_ok(),
            "tidy-model" => {
                if memory.render() != entry.after {
                    false
                } else {
                    let restored = Memory::parse(&entry.before);
                    self.save(&restored)?;
                    memory = restored;
                    true
                }
            }
            _ => false,
        };
        if !done {
            return Ok(false);
        }
        self.save(&memory)?;
        self.record(&HistoryEntry {
            at: now,
            source: "undo".to_owned(),
            op: format!("undo-{}", entry.op),
            anchor: entry.anchor.clone(),
            before: entry.after.clone(),
            after: entry.before.clone(),
            index: entry.index,
        })?;
        Ok(true)
    }
}

/// The prompt sent to the model to tidy `memory`: deduplicate and merge facts into short
/// bullets, keeping every distinct fact.
#[must_use]
pub(crate) fn tidy_prompt(memory: &Memory) -> String {
    let mut out = String::from(
        "Rewrite this memory list as short, deduplicated facts.\n\
         Rules: merge facts that say the same thing; keep every distinct fact; one fact per line; \
         start every line with \"- \"; no headings, no numbering, no commentary; at most 600 \
         characters per line; never invent a fact that is not in the list.\n\nCurrent memory:\n",
    );
    for fact in memory.facts() {
        out.push_str("- ");
        out.push_str(&fact.text);
        out.push('\n');
    }
    out
}

/// Parse a model's tidy answer into facts: bullet lines only (a leading `-`, `*` or `•`), trimmed,
/// deduplicated case-insensitively and capped.
#[must_use]
pub(crate) fn parse_tidy_reply(reply: &str) -> Vec<String> {
    let mut facts: Vec<String> = Vec::new();
    for line in reply.lines() {
        let line = line.trim();
        let Some(body) = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| line.strip_prefix("• "))
        else {
            continue;
        };
        let text = normalize(body)
            .chars()
            .take(FACT_MAX_CHARS)
            .collect::<String>();
        if text.is_empty() || facts.iter().any(|known| known.eq_ignore_ascii_case(&text)) {
            continue;
        }
        facts.push(text);
        if facts.len() >= MEMORY_CAP {
            break;
        }
    }
    facts
}

/// The memory facts as a prompt block (empty when there are none).
#[must_use]
pub fn prompt_block(memory: &Memory) -> String {
    if memory.facts().is_empty() {
        return String::new();
    }
    let mut out = String::from("What you remember:\n");
    for fact in memory.facts() {
        out.push_str("- ");
        out.push_str(&fact.text);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn parse_render_round_trip_keeps_anchors() {
        let text = "# Memory\n\nNotes by hand.\n\n- Likes tabs <!-- m:abc12345 -->\n- Deploys on Fridays\n";
        let memory = Memory::parse(text);
        assert_eq!(memory.facts().len(), 2);
        assert_eq!(memory.facts()[0].anchor, "abc12345");
        let again = Memory::parse(&memory.render());
        assert_eq!(again, memory);
        assert!(memory.render().starts_with("# Memory\n\nNotes by hand."));
    }

    #[test]
    fn add_refuses_duplicates_empty_long_and_full() {
        let mut memory = Memory::default();
        assert!(memory.add("Likes tabs").is_ok());
        assert_eq!(memory.add("  likes   TABS "), Err(MemoryError::Duplicate));
        assert_eq!(memory.add("   "), Err(MemoryError::Empty));
        assert_eq!(
            memory.add(&"x".repeat(FACT_MAX_CHARS + 1)),
            Err(MemoryError::TooLong)
        );
        for n in 0..MEMORY_CAP {
            let _ = memory.add(&format!("fact {n}"));
        }
        assert_eq!(memory.add("one more"), Err(MemoryError::Full));
    }

    #[test]
    fn history_supports_undo_of_add_edit_and_forget() {
        let dir = TestDir::new("memory-undo");
        let files = MemoryFiles::new(&dir);
        let a = files.add("Alpha", "you", 1).expect("io").expect("ok");
        let _b = files.add("Beta", "bot", 2).expect("io").expect("ok");
        files
            .edit(&a, "Alpha two", "you", 3)
            .expect("io")
            .expect("ok");
        files.forget(&a, "you", 4).expect("io").expect("ok");
        assert_eq!(files.load().expect("load").facts().len(), 1);
        let history = files.history();
        assert_eq!(history.len(), 4);
        assert!(files.undo(&history[3], 5).expect("undo forget"));
        assert_eq!(files.load().expect("load").facts()[0].text, "Alpha two");
        assert!(files.undo(&history[2], 6).expect("undo edit"));
        assert_eq!(files.load().expect("load").facts()[0].text, "Alpha");
        assert!(files.undo(&history[1], 7).expect("undo add"));
        assert_eq!(files.load().expect("load").facts().len(), 1);
        assert!(!files.undo(&history[1], 8).expect("second undo is a no-op"));
        assert_eq!(
            files.history().last().map(|h| h.source.as_str()),
            Some("undo")
        );
    }

    #[test]
    fn tidy_drops_duplicates_and_logs_them() {
        let dir = TestDir::new("memory-tidy");
        std::fs::write(dir.join(MEMORY_FILE), "# Memory\n\n- a\n- A\n- b\n").expect("seed");
        let files = MemoryFiles::new(&dir);
        assert_eq!(files.tidy(9).expect("tidy"), 1);
        assert_eq!(files.load().expect("load").facts().len(), 2);
        assert_eq!(files.history().len(), 1);
        assert_eq!(files.tidy(10).expect("tidy"), 0);
    }

    #[test]
    fn model_tidy_prompt_and_reply_parse() {
        let memory = Memory::parse("- likes tabs\n- Likes tabs\n- ships on Friday\n");
        let prompt = tidy_prompt(&memory);
        assert!(prompt.contains("- likes tabs") && prompt.contains("ships on Friday"));
        let reply = "Here you go:\n- likes tabs\n- ships on Friday\n* LIKES TABS\n- \n- uses a dark theme\n";
        assert_eq!(
            parse_tidy_reply(reply),
            vec![
                "likes tabs".to_owned(),
                "ships on Friday".to_owned(),
                "uses a dark theme".to_owned()
            ]
        );
    }

    #[test]
    fn model_tidy_replaces_facts_and_undo_restores_the_snapshot() {
        let dir = TestDir::new("memory-model-tidy");
        std::fs::write(
            dir.join(MEMORY_FILE),
            "# Memory\n\nNotes.\n\n- likes tabs\n- prefers tabs\n- ships on Friday\n",
        )
        .expect("seed");
        let files = MemoryFiles::new(&dir);
        let before = files.load().expect("load");
        let facts = vec!["likes tabs".to_owned(), "ships on Friday".to_owned()];
        let changed = files.replace_with_model(&facts, 5).expect("tidy");
        assert!(changed >= 1);
        assert_eq!(files.load().expect("load").facts().len(), 2);
        assert!(files.load().expect("load").render().contains("Notes."));
        // A second identical run changes nothing.
        assert_eq!(files.replace_with_model(&facts, 6).expect("tidy"), 0);
        let history = files.history();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].op, "tidy-model");
        assert!(files.undo(&history[0], 7).expect("undo"));
        assert_eq!(files.load().expect("load"), before);
        let history = files.history();
        // Undoing again fails because the memory no longer matches.
        assert!(!files.undo(&history[0], 8).expect("undo twice"));
    }

    #[test]
    fn prompt_block_lists_facts() {
        let memory = Memory::parse("- one\n- two\n");
        assert_eq!(prompt_block(&memory), "What you remember:\n- one\n- two\n");
        assert_eq!(prompt_block(&Memory::default()), "");
    }
}
