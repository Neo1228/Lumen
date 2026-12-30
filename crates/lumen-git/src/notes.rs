//! A review note on a diff line, and where a repository's saved notes live.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Longest note body kept.
pub const MAX_NOTE_CHARS: usize = 4000;

/// Which side of a diff a note's line number counts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteSide {
    /// The old file: a removed line.
    Old,
    /// The new file: an added or unchanged line.
    New,
}

/// One note on one line of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewNote {
    pub id: u64,
    pub path: String,
    pub line: u32,
    pub side: NoteSide,
    pub body: String,
    pub created: u64,
    /// Already sent to the agent.
    #[serde(default)]
    pub sent: bool,
    /// Last line of a range note (`0` for a note on one line); `line` is the first.
    #[serde(default)]
    pub end: u32,
    /// The code of the range, at most four lines (a final `…` when it was cut).
    #[serde(default)]
    pub quote: String,
    /// Marked resolved by the user.
    #[serde(default)]
    pub resolved: bool,
}

/// Lines of code a range note keeps as its quote.
pub const QUOTE_LINES: usize = 4;

impl ReviewNote {
    /// A quote-safe block an agent reads without guessing.
    pub fn format(&self) -> String {
        let escaped = self
            .body
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\r', "\\r")
            .replace('\n', "\\n");
        let removed = if self.side == NoteSide::Old {
            " (removed)"
        } else {
            ""
        };
        let place = if self.line == 0 {
            "Scope: file".to_owned()
        } else if self.is_range() {
            format!("Lines: {}-{}{removed}", self.line, self.end)
        } else {
            format!("Line: {}{removed}", self.line)
        };
        let quote = if self.quote.is_empty() {
            String::new()
        } else {
            let lines: Vec<String> = self.quote.lines().map(|l| format!("> {l}")).collect();
            format!("\nQuote:\n{}", lines.join("\n"))
        };
        format!(
            "File: {}\n{place}{quote}\nUser comment: \"{escaped}\"",
            self.path
        )
    }

    /// The note covers more than one line.
    pub fn is_range(&self) -> bool {
        self.end > self.line && self.line > 0
    }

    /// Last line the note covers.
    pub fn last_line(&self) -> u32 {
        if self.is_range() { self.end } else { self.line }
    }
}

/// FNV-1a: a stable name for a repository's notes file.
fn root_key(root: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn notes_path(data_dir: &Path, root: &Path) -> PathBuf {
    data_dir
        .join("review-notes")
        .join(format!("{}.json", root_key(root)))
}

/// Read the saved notes of `root`; a missing or unreadable file has none.
pub fn load_notes(data_dir: &Path, root: &Path) -> Vec<ReviewNote> {
    read_capped(&notes_path(data_dir, root), 4 * 1024 * 1024)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The file's text, or `None` when it is missing, unreadable or larger than `cap`.
fn read_capped(path: &Path, cap: u64) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(cap + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= cap).then_some(text)
}
