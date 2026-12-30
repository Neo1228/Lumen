//! Cutting replies to a service's message limit, and streaming agent output as it grows.

use lumen_common::secrets::scan::redact_certain;

/// Split `text` into pieces of at most `limit` characters, cutting at a blank line, a line end
/// or a space when one is near the end of the piece. Never splits inside a character.
#[must_use]
pub fn split_message(text: &str, limit: usize) -> Vec<String> {
    // Every reply leaves through here: keys and webhook addresses never do.
    let text = &*redact_certain(text, "[redacted]");
    let limit = limit.max(1);
    let mut pieces = Vec::new();
    let mut rest = text.trim_end();
    while !rest.is_empty() {
        if rest.chars().count() <= limit {
            pieces.push(rest.to_owned());
            break;
        }
        let end = rest
            .char_indices()
            .nth(limit)
            .map_or(rest.len(), |(at, _)| at);
        let window = &rest[..end];
        let floor = window.len() / 2;
        let cut = if rest[end..].starts_with([' ', '\n']) {
            end
        } else {
            ["\n\n", "\n", " "]
                .iter()
                .find_map(|sep| {
                    window
                        .rfind(sep)
                        .filter(|at| *at >= floor)
                        .map(|at| at + sep.len())
                })
                .unwrap_or(end)
        };
        let (piece, tail) = rest.split_at(cut);
        let piece = piece.trim_end();
        if !piece.is_empty() {
            pieces.push(piece.to_owned());
        }
        rest = tail.trim_start_matches([' ', '\n']);
    }
    pieces
}

/// Collects streamed text and hands back whole messages as soon as enough has arrived, so a
/// long agent turn shows up in the chat in blocks instead of one wait at the end.
#[derive(Debug)]
pub struct Streamer {
    limit: usize,
    flush_at: usize,
    buffer: String,
}

impl Streamer {
    /// A streamer for messages of at most `limit` characters that flushes at a paragraph break
    /// once `flush_at` characters are waiting.
    #[must_use]
    pub fn new(limit: usize, flush_at: usize) -> Self {
        Self {
            limit,
            flush_at: flush_at.min(limit).max(1),
            buffer: String::new(),
        }
    }

    /// Add streamed text; returns the messages that are ready.
    pub fn push(&mut self, delta: &str) -> Vec<String> {
        self.buffer.push_str(delta);
        let mut ready = Vec::new();
        loop {
            if self.buffer.chars().count() < self.flush_at {
                break;
            }
            let Some(at) = self.break_point() else { break };
            let tail = self.buffer.split_off(at);
            let head = std::mem::replace(&mut self.buffer, tail);
            ready.extend(split_message(&head, self.limit));
        }
        ready
    }

    /// The last paragraph break at or after the flush threshold, so a paragraph is never cut.
    fn break_point(&self) -> Option<usize> {
        let at = self.buffer.rfind("\n\n")?;
        (self.buffer[..at].chars().count() >= self.flush_at).then_some(at + 2)
    }

    /// Everything still buffered, as messages.
    pub fn finish(&mut self) -> Vec<String> {
        let text = std::mem::take(&mut self.buffer);
        split_message(&text, self.limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_never_carries_a_key() {
        let key = format!("glpat-{}", "Ab3Cd5Ef7Gh9Jk2Lm4Np6");
        let sent = split_message(&format!("use {key} here"), 100).join("");
        assert_eq!(sent, "use [redacted] here");
    }

    #[test]
    fn short_text_is_one_piece() {
        assert_eq!(split_message("hello", 10), vec!["hello"]);
        assert!(split_message("   ", 10).is_empty());
    }

    #[test]
    fn long_text_cuts_at_paragraphs_then_lines_then_spaces() {
        let text = format!("{}\n\n{}", "a".repeat(6), "b".repeat(6));
        assert_eq!(split_message(&text, 8), vec!["a".repeat(6), "b".repeat(6)]);
        assert_eq!(split_message("aaa bbb ccc", 7), vec!["aaa bbb", "ccc"]);
        assert_eq!(split_message("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn pieces_respect_the_limit_in_characters_not_bytes() {
        let text = "한".repeat(25);
        let pieces = split_message(&text, 10);
        assert_eq!(pieces.len(), 3);
        assert!(pieces.iter().all(|p| p.chars().count() <= 10));
        assert_eq!(pieces.concat(), text);
    }

    #[test]
    fn every_limit_keeps_all_words() {
        let text = "one two three four five six seven eight nine ten ".repeat(40);
        for limit in [7, 20, 100, 2000] {
            let rejoined = split_message(&text, limit).join(" ");
            assert_eq!(
                rejoined.split_whitespace().collect::<Vec<_>>(),
                text.split_whitespace().collect::<Vec<_>>(),
                "limit {limit}"
            );
        }
    }

    #[test]
    fn streamer_flushes_whole_paragraphs() {
        let mut streamer = Streamer::new(100, 20);
        assert!(streamer.push("first paragraph is here").is_empty());
        assert!(streamer.push("\n\nsecond").len() == 1);
        let rest = streamer.finish();
        assert_eq!(rest, vec!["second"]);
    }

    #[test]
    fn streamer_never_exceeds_the_limit() {
        let mut streamer = Streamer::new(30, 10);
        let mut all = Vec::new();
        for chunk in [
            "abc def ghi jkl mno pqr stu vwx yz\n\n",
            "0123456789 0123456789 0123456789 tail",
        ] {
            all.extend(streamer.push(chunk));
        }
        all.extend(streamer.finish());
        assert!(all.iter().all(|m| m.chars().count() <= 30), "{all:?}");
        assert!(all.concat().replace(' ', "").contains("tail"));
    }
}
