//! Shell integration marks carried in the output stream.
//!
//! Shells that opt into OSC 133 write four short markers around each prompt and command:
//! `ESC ] 133 ; A` before the prompt, `B` after the prompt (input starts), `C` when the command
//! runs (output starts) and `D ; <exit-code>` when it finishes. Lumen reads them out of the PTY
//! byte stream without editing startup files; the emulator ignores them visually and keeps the
//! line positions for prompt navigation, exit badges and "copy last command output".

use std::fmt;

/// The four states in the OSC 133 protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// Prompt starts at the cursor.
    PromptStart,
    /// Prompt ended; the user's input starts at the cursor.
    PromptEnd,
    /// The command was accepted and its output starts at the cursor.
    CommandStart,
    /// The command finished; the optional exit status arrived with it.
    CommandFinished,
}

/// What one OSC 133 marker said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellEvent {
    pub kind: MarkKind,
    /// Exit code reported by `D;<code>` (negative for a signal-killed command).
    pub exit: Option<i32>,
    /// The command line a `C` mark carries (`cmdline_url=`), decoded.
    pub command: Option<String>,
    /// A `B` mark at the end of a continuation prompt (`k=s`).
    pub continuation: bool,
}

/// One running or finished command tracked from the markers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellCommand {
    /// Grid line of the prompt that started this command.
    pub prompt_line: i32,
    /// Grid line where the command's input began (`B`).
    pub input_line: i32,
    /// Column where the command's input began (`B`).
    pub input_col: u16,
    /// Grid line where output began (`C`).
    pub output_line: i32,
    /// Column where output began (`C`).
    pub output_col: u16,
    /// Grid line where the command finished (`D`), when it did.
    pub end_line: Option<i32>,
    /// Exit status (`0` success, non-zero failure, `None` until `D` arrives).
    pub exit: Option<i32>,
    /// The command line as the shell reported it, when it did.
    pub command: Option<String>,
    /// Line and column where input carries on after each continuation prompt.
    pub continuations: Vec<(i32, u16)>,
}

impl ShellCommand {
    /// True once `D` arrived and the status is non-zero (or a signal ended the command).
    pub fn failed(&self) -> bool {
        self.exit.is_some_and(|code| code != 0)
    }

    /// True while the command is still running.
    pub fn running(&self) -> bool {
        self.exit.is_none()
    }
}

/// A stateful scanner over arbitrary PTY chunks.
#[derive(Default)]
pub(crate) struct Osc133Scanner {
    pending: Vec<u8>,
}

/// Marker bytes including the `ESC ] 133 ;` prefix.
const PREFIX: &[u8] = b"\x1b]133;";
/// Longest marker payload accepted; longer sequences are dropped rather than buffered forever.
/// A `C` mark carries the command line, so this is generous.
const MAX_PENDING: usize = 16 * 1024;

impl Osc133Scanner {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Consume `bytes` and return `(offset, event)` pairs, where `offset` is the index in
    /// `bytes` just after the marker's terminator (a marker completed from an earlier chunk
    /// reports offset `0`). Bytes and internal state are kept independent of the emulator.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Vec<(usize, ShellEvent)> {
        let pending_len = self.pending.len();
        let mut data = std::mem::take(&mut self.pending);
        data.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut pos = 0usize;
        let mut hold_from = None;
        while let Some(found) = find(&data[pos..], PREFIX) {
            let start = pos + found;
            let payload_start = start + PREFIX.len();
            let Some((end, term_len)) = terminator(&data[payload_start..]) else {
                if data.len() - start <= MAX_PENDING {
                    hold_from = Some(start);
                }
                pos = start;
                break;
            };
            let payload_end = payload_start + end;
            let event = parse(&data[payload_start..payload_end]);
            let after = payload_end + term_len;
            if let Some(event) = event {
                let consumed = after.saturating_sub(pending_len).min(bytes.len());
                events.push((consumed, event));
            }
            pos = after;
        }
        let keep_from = if let Some(start) = hold_from {
            start
        } else {
            // Keep only a trailing partial prefix so the next chunk can complete it.
            data.len() - prefix_suffix_len(&data[pos..])
        };
        self.pending = data[keep_from..].to_vec();
        if self.pending.len() > MAX_PENDING {
            self.pending.clear();
        }
        events
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Length of the longest proper prefix of `PREFIX` that ends `tail`.
fn prefix_suffix_len(tail: &[u8]) -> usize {
    let max = PREFIX.len().saturating_sub(1).min(tail.len());
    (1..=max)
        .rev()
        .find(|&len| tail.ends_with(&PREFIX[..len]))
        .unwrap_or(0)
}

/// Offset of the terminator (`BEL` or `ESC \`) and its length.
fn terminator(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            0x07 => return Some((index, 1)),
            0x1b if bytes.get(index + 1) == Some(&b'\\') => return Some((index, 2)),
            // Another escape aborts the marker.
            0x1b => return Some((index, 0)),
            _ => index += 1,
        }
    }
    None
}

fn parse(payload: &[u8]) -> Option<ShellEvent> {
    let text = std::str::from_utf8(payload).ok()?;
    let mut parts = text.split(';');
    let kind = match parts.next()?.trim() {
        "A" => MarkKind::PromptStart,
        "B" => MarkKind::PromptEnd,
        "C" => MarkKind::CommandStart,
        "D" => MarkKind::CommandFinished,
        _ => return None,
    };
    let mut event = ShellEvent {
        kind,
        exit: None,
        command: None,
        continuation: false,
    };
    match kind {
        MarkKind::CommandFinished => {
            event.exit = parts.next().and_then(|value| value.trim().parse().ok());
        }
        MarkKind::CommandStart => {
            event.command = parts
                .find_map(|part| part.strip_prefix("cmdline_url="))
                .and_then(command_line);
        }
        MarkKind::PromptEnd => event.continuation = parts.any(|part| part == "k=s"),
        MarkKind::PromptStart => {}
    }
    Some(event)
}

/// A reported command line. The history picker runs it, so one with control bytes (which a
/// program could use to hide text) is refused.
fn command_line(encoded: &str) -> Option<String> {
    let text = super::cwd::percent_decode(encoded);
    let plain = !text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'));
    (plain && !text.trim().is_empty()).then(|| text.trim().to_owned())
}

impl fmt::Display for MarkKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let letter = match self {
            Self::PromptStart => "A",
            Self::PromptEnd => "B",
            Self::CommandStart => "C",
            Self::CommandFinished => "D",
        };
        f.write_str(letter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_and_a_continuation_prompt_are_read() {
        let mut scanner = Osc133Scanner::new();
        let events = scanner.feed(
            b"\x1b]133;C;cmdline_url=echo%20a%3Bb%0Ac\x07\x1b]133;B;k=s\x07\
              \x1b]133;C;cmdline_url=rm%1B%5B2K\x07",
        );
        assert_eq!(events[0].1.command.as_deref(), Some("echo a;b\nc"));
        assert!(events[1].1.continuation);
        assert_eq!(events[2].1.command, None, "control bytes are refused");
    }

    #[test]
    fn scanner_parses_bel_and_string_terminators() {
        let mut scanner = Osc133Scanner::new();
        let events = scanner.feed(b"pre\x1b]133;A\x07mid\x1b]133;C\x1b\\post\x1b]133;D;0\x07");
        let kinds: Vec<MarkKind> = events.iter().map(|(_, event)| event.kind).collect();
        assert_eq!(
            kinds,
            [
                MarkKind::PromptStart,
                MarkKind::CommandStart,
                MarkKind::CommandFinished
            ]
        );
        assert_eq!(events[1].0, b"pre\x1b]133;A\x07mid\x1b]133;C\x1b\\".len());
        assert_eq!(events[2].1.exit, Some(0));
    }

    #[test]
    fn scanner_survives_every_split_position() {
        let stream = b"x\x1b]133;A\x07cmd\x1b]133;B\x1b\\out\x1b]133;C\x07\x1b]133;D;130\x1b\\";
        for split in 0..=stream.len() {
            let mut scanner = Osc133Scanner::new();
            let mut events = scanner.feed(&stream[..split]);
            events.extend(scanner.feed(&stream[split..]));
            let kinds: Vec<MarkKind> = events.iter().map(|(_, event)| event.kind).collect();
            assert_eq!(
                kinds,
                [
                    MarkKind::PromptStart,
                    MarkKind::PromptEnd,
                    MarkKind::CommandStart,
                    MarkKind::CommandFinished
                ],
                "split at {split}"
            );
            assert_eq!(events.last().map(|(_, event)| event.exit), Some(Some(130)));
        }
    }

    #[test]
    fn unrelated_sequences_are_ignored() {
        let mut scanner = Osc133Scanner::new();
        assert!(
            scanner
                .feed(b"\x1b]0;title\x07\x1b]133;Z\x07\x1b]133;D\x07")
                .len()
                == 1
        );
        assert!(scanner.feed(b"plain").is_empty());
    }
}
