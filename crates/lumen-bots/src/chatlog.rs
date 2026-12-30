//! Per-conversation history kept in the bot's home folder (`chats/<conversation>.jsonl`).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::hub::{EventKind, Hub};
use crate::runner::{HISTORY_TURNS, Turn};

const TURN_MAX_CHARS: usize = 8000;
/// Lines kept in a log file before the oldest are dropped.
const FILE_MAX_LINES: usize = 400;

#[derive(Serialize, Deserialize)]
struct Line {
    role: String,
    text: String,
    at: u64,
}

fn clip(text: &str) -> String {
    lumen_common::text::prefix_chars(text, TURN_MAX_CHARS).to_owned()
}

/// The last [`HISTORY_TURNS`] turns of the log at `path` (empty when it is missing).
#[must_use]
pub(crate) fn load(path: &Path) -> Vec<Turn> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut turns: Vec<Turn> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Line>(line).ok())
        .map(|line| Turn {
            assistant: line.role == "assistant",
            text: line.text,
        })
        .collect();
    let skip = turns.len().saturating_sub(HISTORY_TURNS);
    turns.drain(..skip);
    // A history must start with a user turn.
    while turns.first().is_some_and(|turn| turn.assistant) {
        turns.remove(0);
    }
    turns
}

/// [`append`], saying in the bot's activity log when the history could not be saved.
pub(crate) fn record(hub: &Hub, bot: &str, path: &Path, user: &str, assistant: &str, now: u64) {
    if let Err(err) = append(path, user, assistant, now) {
        let path = path.display();
        hub.note(
            bot,
            EventKind::Error,
            format!("chat history not saved, {path} is left as it is: {err}"),
        );
    }
}

/// [`record`] an answer given now.
pub(crate) fn record_reply(hub: &Hub, bot: &str, path: &Path, user: &str, assistant: &str) {
    let now = lumen_core::timeutil::now_secs();
    record(hub, bot, path, user, assistant, now);
}

/// The log as it is now; only a missing one is empty. A log that cannot be read whole is an
/// error, so that nothing is written over it.
fn existing(path: &Path) -> std::io::Result<String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        serde_json::from_str::<Line>(line)?;
    }
    Ok(text)
}

/// Append one exchange to the log, trimming old lines.
///
/// # Errors
/// The log could not be read or written; it is left as it was.
pub(crate) fn append(path: &Path, user: &str, assistant: &str, now: u64) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let lines: Vec<String> = [("user", user), ("assistant", assistant)]
        .iter()
        .filter(|(_, text)| !text.trim().is_empty())
        .filter_map(|(role, text)| {
            serde_json::to_string(&Line {
                role: (*role).to_owned(),
                text: clip(text),
                at: now,
            })
            .ok()
        })
        .collect();
    let existing = existing(path)?;
    let mut all: Vec<&str> = existing.lines().collect();
    all.extend(lines.iter().map(String::as_str));
    let skip = all.len().saturating_sub(FILE_MAX_LINES);
    let mut out = all[skip..].join("\n");
    out.push('\n');
    lumen_core::fsutil::write_atomic(path, out)
}

/// What a conversation log says at a glance.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ConversationSummary {
    /// First message the person sent, the conversation's name.
    pub title: String,
    /// Latest message.
    pub preview: String,
    /// Unix seconds of the latest message.
    pub last_at: u64,
    /// The latest message is the bot's.
    pub from_bot: bool,
}

/// Summarize the log at `path`; `None` when it is missing or holds no message.
#[must_use]
pub fn summary(path: &Path) -> Option<ConversationSummary> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut lines = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Line>(line).ok());
    let first = lines.next()?;
    let title = (first.role == "user").then(|| one_line(&first.text));
    let last = lines.next_back().unwrap_or(first);
    Some(ConversationSummary {
        title: title.unwrap_or_default(),
        preview: one_line(&last.text),
        last_at: last.at,
        from_bot: last.role == "assistant",
    })
}

/// The first non-blank line without Markdown lead marks, capped for a list row.
#[must_use]
pub fn one_line(text: &str) -> String {
    text.lines()
        .map(|line| {
            line.trim_start_matches(['#', '>', '-', '*', ' '])
                .trim_end()
        })
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect()
}

/// Forget the conversation.
pub(crate) fn clear(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn history_round_trips_and_clears() {
        let dir = TestDir::new("chatlog");
        let path = dir.join("chats/c.jsonl");
        assert!(load(&path).is_empty());
        append(&path, "hi", "hello", 1).expect("log");
        append(&path, "again", "yes", 2).expect("log");
        let turns = load(&path);
        assert_eq!(turns.len(), 4);
        assert!(!turns[0].assistant && turns[1].assistant);
        clear(&path);
        assert!(load(&path).is_empty());
    }

    #[test]
    fn only_recent_turns_load_and_start_with_the_user() {
        let dir = TestDir::new("chatlog-cap");
        let path = dir.join("c.jsonl");
        for n in 0..30 {
            append(&path, &format!("q{n}"), &format!("a{n}"), n).expect("log");
        }
        let turns = load(&path);
        assert!(turns.len() <= HISTORY_TURNS);
        assert!(!turns[0].assistant);
        assert_eq!(turns.last().map(|t| t.text.as_str()), Some("a29"));
    }

    #[test]
    fn a_summary_names_the_chat_and_quotes_its_latest_line() {
        let dir = TestDir::new("chatlog-summary");
        let path = dir.join("c.jsonl");
        assert_eq!(summary(&path), None);
        append(&path, "Flaky login test", "\n## Retried twice\nmore", 7).expect("log");
        let found = summary(&path).unwrap_or_default();
        assert_eq!(found.title, "Flaky login test");
        assert_eq!(found.preview, "Retried twice");
        assert_eq!((found.last_at, found.from_bot), (7, true));
    }

    #[test]
    fn a_damaged_log_is_never_written_over() {
        let dir = TestDir::new("chatlog-damaged");
        let path = dir.join("c.jsonl");
        for damaged in [&b"\xff\n"[..], b"{\"role\":\"us"] {
            std::fs::write(&path, damaged).expect("damaged");
            assert!(append(&path, "hi", "hello", 1).is_err());
            assert_eq!(std::fs::read(&path).expect("kept"), damaged);
        }
    }

    #[test]
    fn an_empty_reply_is_not_logged() {
        let dir = TestDir::new("chatlog-empty");
        let path = dir.join("c.jsonl");
        append(&path, "hi", "  ", 1).expect("log");
        assert_eq!(load(&path).len(), 1);
    }

    #[test]
    fn a_log_is_replaced_whole_and_never_rewritten_in_place() {
        let dir = TestDir::new("chatlog-atomic");
        let path = dir.join("c.jsonl");
        append(&path, "one", "two", 1).expect("log");
        let before = std::fs::read_to_string(&path).expect("log");
        let witness = dir.join("witness");
        std::fs::hard_link(&path, &witness).expect("link");
        append(&path, "three", "four", 2).expect("log");
        assert_eq!(std::fs::read_to_string(&witness).expect("old"), before);
        assert_eq!(load(&path).len(), 4);
    }
}
