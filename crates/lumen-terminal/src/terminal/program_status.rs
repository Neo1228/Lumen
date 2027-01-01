//! Status reports that a program in the terminal sends about itself (`OSC 7501`).
//!
//! [`Osc7501Scanner`] is a byte-at-a-time state machine over the output stream. Everything it looks
//! for starts with `ESC`: a status sequence, a prompt start (`OSC 133 ; A`) and a full reset
//! (`ESC c`). It is not a general terminal parser, so these are found inside other control strings
//! too. [`parse_program_status_body`] reads the text of one status sequence.

use std::fmt;

use lumen_core::program_status::{
    BlockedKind, ProgramState, ProgramStatusEvent, ProgramStatusReport, ReportedState,
};

/// `ESC ] 7501 ;`, the start of every status sequence.
pub const PROGRAM_STATUS_OSC_PREFIX: &[u8] = b"\x1b]7501;";
/// The answer a terminal writes back to a query.
pub const PROGRAM_STATUS_QUERY_REPLY: &str =
    "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";
/// The longest body of one sequence, without prefix and terminator.
pub const PROGRAM_STATUS_MAX_BODY_BYTES: usize = 4087;

/// The most bytes between the `A` of a prompt start and its terminator.
const MAX_PROMPT_OPTION_BYTES: usize = 511;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;

const MAX_KEY_BYTES: usize = 16;
const MAX_ID_BYTES: usize = 128;
const MAX_ID_SEGMENTS: usize = 8;
const MAX_ID_SEGMENT_BYTES: usize = 32;
const MAX_APP_BYTES: usize = 32;

/// Size limits of a base64 text field, before and after decoding.
#[derive(Clone, Copy)]
struct TextLimit {
    encoded: usize,
    decoded: usize,
}

const TITLE_LIMIT: TextLimit = TextLimit {
    encoded: 256,
    decoded: 192,
};
const MSG_LIMIT: TextLimit = TextLimit {
    encoded: 2732,
    decoded: 2048,
};

/// What one status sequence says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramStatusMessage {
    Query,
    Report(ProgramStatusReport),
}

/// A sequence that has its whole introducer and waits for its terminator.
#[derive(Clone, Copy)]
enum Frame {
    /// A status sequence. Its body is kept in the scanner.
    Status,
    /// A prompt start. Only the number of option bytes matters.
    Prompt { options: usize },
}

/// Where the scanner stands between two bytes.
#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Ground,
    /// After `ESC`.
    Escape,
    /// After `ESC ]`.
    Osc,
    /// Inside an introducer, with `rest` still to match.
    Introducer { rest: &'static [u8], frame: Frame },
    /// Inside a frame. `escaped` marks an `ESC` whose next byte has not arrived; it does not count
    /// toward the size limit.
    Open { frame: Frame, escaped: bool },
}

/// Finds status sequences, prompt starts and full resets in terminal output, however the stream
/// is cut into reads.
#[derive(Default)]
pub struct Osc7501Scanner {
    state: State,
    body: Vec<u8>,
}

impl fmt::Debug for Osc7501Scanner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The carried bytes are program output, so only their number is shown.
        f.debug_struct("Osc7501Scanner")
            .field("carried", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl Osc7501Scanner {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the next bytes of terminal output and returns the events they complete, in stream
    /// order.
    pub fn feed(&mut self, mut bytes: &[u8]) -> Vec<ProgramStatusEvent> {
        let mut events = Vec::new();
        loop {
            // Most output is plain text: jump to the next byte that can start something.
            if matches!(self.state, State::Ground) {
                let start = bytes.iter().position(|&byte| byte == ESC);
                bytes = &bytes[start.unwrap_or(bytes.len())..];
            }
            let Some((&byte, rest)) = bytes.split_first() else {
                return events;
            };
            bytes = rest;
            self.step(byte, &mut events);
        }
    }

    fn step(&mut self, byte: u8, events: &mut Vec<ProgramStatusEvent>) {
        self.state = match self.state {
            State::Ground => after_mismatch(byte),
            State::Escape => match byte {
                b'c' => {
                    events.push(ProgramStatusEvent::FullReset);
                    State::Ground
                }
                b']' => State::Osc,
                _ => after_mismatch(byte),
            },
            State::Osc => match byte {
                b'7' => State::Introducer {
                    rest: &PROGRAM_STATUS_OSC_PREFIX[3..],
                    frame: Frame::Status,
                },
                b'1' => State::Introducer {
                    rest: b"33;A",
                    frame: Frame::Prompt { options: 0 },
                },
                _ => after_mismatch(byte),
            },
            State::Introducer { rest, frame } => match rest.split_first() {
                Some((&expected, rest)) if expected == byte => self.advance(rest, frame),
                _ => after_mismatch(byte),
            },
            State::Open {
                frame,
                escaped: false,
            } => self.inside(frame, byte, events),
            State::Open {
                frame,
                escaped: true,
            } => {
                // Any byte after the `ESC` ends the frame. Unless it completes `ESC \`, that
                // `ESC` starts whatever comes next.
                self.finish(frame, events);
                if byte == b'\\' {
                    State::Ground
                } else {
                    self.state = State::Escape;
                    return self.step(byte, events);
                }
            }
        };
    }

    /// One more byte of an introducer has matched.
    fn advance(&mut self, rest: &'static [u8], frame: Frame) -> State {
        if rest.is_empty() {
            self.body.clear();
            State::Open {
                frame,
                escaped: false,
            }
        } else {
            State::Introducer { rest, frame }
        }
    }

    /// A byte of an open frame that does not follow an `ESC`.
    fn inside(&mut self, frame: Frame, byte: u8, events: &mut Vec<ProgramStatusEvent>) -> State {
        match byte {
            ESC => State::Open {
                frame,
                escaped: true,
            },
            BEL => {
                self.finish(frame, events);
                State::Ground
            }
            CAN | SUB => {
                self.body.clear();
                State::Ground
            }
            _ => self.extend(frame, byte),
        }
    }

    /// Adds a content byte, and forgets the frame once it can no longer be valid.
    fn extend(&mut self, frame: Frame, byte: u8) -> State {
        let frame = match frame {
            Frame::Status if self.body.len() < PROGRAM_STATUS_MAX_BODY_BYTES => {
                self.body.push(byte);
                Frame::Status
            }
            // Options follow a `;`. Any other byte right after the `A` is another marker.
            Frame::Prompt { options }
                if options < MAX_PROMPT_OPTION_BYTES && (options > 0 || byte == b';') =>
            {
                Frame::Prompt {
                    options: options + 1,
                }
            }
            _ => {
                self.body.clear();
                return State::Ground;
            }
        };
        State::Open {
            frame,
            escaped: false,
        }
    }

    /// The terminator of `frame` has arrived.
    fn finish(&mut self, frame: Frame, events: &mut Vec<ProgramStatusEvent>) {
        match frame {
            Frame::Prompt { .. } => events.push(ProgramStatusEvent::PromptStart),
            Frame::Status => {
                let body = String::from_utf8_lossy(&self.body);
                events.extend(
                    parse_program_status_body(&body).map(|message| match message {
                        ProgramStatusMessage::Query => ProgramStatusEvent::Query,
                        ProgramStatusMessage::Report(report) => ProgramStatusEvent::Report(report),
                    }),
                );
                self.body.clear();
            }
        }
    }
}

/// The state after a byte that does not continue what was being matched.
fn after_mismatch(byte: u8) -> State {
    if byte == ESC {
        State::Escape
    } else {
        State::Ground
    }
}

/// Reads one sequence body, without prefix and terminator. `None` for an invalid message.
#[must_use]
pub fn parse_program_status_body(body: &str) -> Option<ProgramStatusMessage> {
    if body.len() > PROGRAM_STATUS_MAX_BODY_BYTES {
        return None;
    }
    if body.trim() == "?" {
        return Some(ProgramStatusMessage::Query);
    }
    let mut fields = Fields::default();
    for (key, value) in body.split(':').filter_map(|piece| piece.split_once('=')) {
        fields.take(key.trim(), value.trim())?;
    }
    fields.into_report().map(ProgramStatusMessage::Report)
}

/// The winning value of each known key, which is the last pair that was not ignored.
#[derive(Default)]
struct Fields<'a> {
    state: Option<&'a str>,
    id: Option<&'a str>,
    kind: Option<&'a str>,
    progress: Option<&'a str>,
    app: Option<&'a str>,
    title: Option<String>,
    msg: Option<String>,
}

impl<'a> Fields<'a> {
    /// Takes one trimmed pair. `None` when the pair makes the whole message invalid.
    fn take(&mut self, key: &'a str, value: &'a str) -> Option<()> {
        // These limits hold for every pair, also one that is ignored for its characters.
        let fits = match key {
            "id" => is_id(value),
            "app" => value.len() <= MAX_APP_BYTES,
            "title" => value.len() <= TITLE_LIMIT.encoded,
            "msg" => value.len() <= MSG_LIMIT.encoded,
            _ => key.len() <= MAX_KEY_BYTES,
        };
        if !fits {
            return None;
        }
        if !value.bytes().all(is_value_byte) {
            return Some(());
        }
        // An unknown key, or one that is not all lower case letters, matches no arm.
        match key {
            "state" => self.state = Some(value),
            "id" => self.id = Some(value),
            "kind" => self.kind = Some(value),
            "progress" => self.progress = Some(value),
            "app" => self.app = Some(value),
            "title" => self.title = Some(decode_text(value, TITLE_LIMIT.decoded)?),
            "msg" => self.msg = Some(decode_text(value, MSG_LIMIT.decoded)?),
            _ => {}
        }
        Some(())
    }

    fn into_report(self) -> Option<ProgramStatusReport> {
        let state = match self.state? {
            "clear" => ReportedState::Clear,
            name => ReportedState::State(ProgramState::parse(name)?),
        };
        let blocked = state == ReportedState::State(ProgramState::Blocked);
        let mut report = ProgramStatusReport {
            id: self.id.map(str::to_owned),
            state,
            kind: self.kind.filter(|_| blocked).and_then(BlockedKind::parse),
            progress: None,
            app: self.app.filter(|app| is_app(app)).map(str::to_owned),
            title: self.title.filter(|text| !text.is_empty()),
            msg: self.msg.filter(|text| !text.is_empty()),
        };
        if report.carries_progress() {
            report.progress = self.progress.and_then(percent);
        }
        Some(report)
    }
}

fn is_value_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_.,+/=-".contains(&byte)
}

/// A byte of a program name or of an id segment.
fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_.+-".contains(&byte)
}

fn is_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES
        && id.split('/').count() <= MAX_ID_SEGMENTS
        && id.split('/').all(|segment| {
            (1..=MAX_ID_SEGMENT_BYTES).contains(&segment.len()) && segment.bytes().all(is_name_byte)
        })
}

fn is_app(app: &str) -> bool {
    !app.is_empty() && app.bytes().all(is_name_byte)
}

/// A progress value from 0 to 100. Leading zeros are dropped first, so nothing left means 0.
fn percent(value: &str) -> Option<u8> {
    let digits = value.trim_start_matches('0');
    if digits.is_empty() {
        return Some(0);
    }
    // Parsing an unsigned number accepts one leading `+`, as the format does.
    (digits.len() <= 3)
        .then(|| digits.parse().ok())
        .flatten()
        .filter(|&percent| percent <= 100)
}

/// Decodes a `title` or `msg` value into text without control characters.
fn decode_text(value: &str, max_bytes: usize) -> Option<String> {
    // A single symbol in the last group cannot hold a byte; the lenient decoder would drop it.
    if value.trim_end_matches('=').len() % 4 == 1 {
        return None;
    }
    let bytes = lumen_common::base64::decode_lenient(value.as_bytes()).ok()?;
    if bytes.len() > max_bytes {
        return None;
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_drops_leading_zeros_before_it_reads() {
        assert_eq!(percent("000"), Some(0));
        assert_eq!(percent("0+5"), Some(5));
        assert_eq!(percent("0100"), Some(100));
        assert_eq!(percent("0+"), None);
        assert_eq!(percent("+100"), None);
    }

    #[test]
    fn decode_text_refuses_a_lone_last_symbol() {
        assert_eq!(decode_text("Zg", 1).as_deref(), Some("f"));
        assert_eq!(decode_text("====", 1).as_deref(), Some(""));
        assert_eq!(decode_text("Zm9vZ", 8), None);
        assert_eq!(decode_text("Zm8", 1), None);
    }

    #[test]
    fn scanner_carries_no_bytes_after_a_frame_ends() {
        for end in [&b"\x07"[..], b"\x18", b"\x1b\\"] {
            let mut scanner = Osc7501Scanner::new();
            scanner.feed(b"\x1b]7501;state=idle");
            scanner.feed(end);
            assert!(scanner.body.is_empty(), "{end:?}");
            assert!(matches!(scanner.state, State::Ground), "{end:?}");
        }
    }
}
