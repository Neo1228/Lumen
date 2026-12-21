//! Program Status Protocol (OSC 7501): a program reports its own `idle | working | done |
//! blocked | error` state (and `blocked` reasons `permission | question | auth`) into the
//! terminal stream. The terminal answers the `OSC 7501 ; ?` probe with the states and kinds it
//! understands; agents that ask first (Claude, pi, Grok) change what they paint once answered.
//!
//! The scanner is stateful across PTY chunks and never edits the stream: the emulator consumes
//! the same bytes for the screen and the shell-integration marker scanner.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Prefix of every program status sequence.
pub const PROGRAM_STATUS_OSC_PREFIX: &[u8] = b"\x1b]7501;";
/// Capability name advertised by a terminal that answers the protocol.
pub const PROGRAM_STATUS_RUNTIME_CAPABILITY: &str = "terminal.program-status.v1";
/// The only bytes a supporting terminal writes back to a `?` probe.
pub const PROGRAM_STATUS_QUERY_REPLY: &str =
    "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";
/// The spec caps the whole sequence at 4096 bytes; introducer and terminator take 9.
pub const PROGRAM_STATUS_MAX_BODY_BYTES: usize = 4087;

const MAX_KEY_BYTES: usize = 16;
const MAX_MSG_ENCODED: usize = 2732;
const MAX_MSG_DECODED: usize = 2048;
const MAX_TITLE_ENCODED: usize = 256;
const MAX_TITLE_DECODED: usize = 192;
const MAX_ID_LENGTH: usize = 128;
const MAX_ID_DEPTH: usize = 8;
const MAX_APP_BYTES: usize = 32;
const PROMPT_START_MARKER: &[u8] = b"\x1b]133;A";
const FULL_RESET_MARKER: &[u8] = b"\x1bc";
const MAX_PROMPT_START_OPTIONS_LENGTH: usize = 512;

/// A program's self-reported state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

impl ProgramState {
    pub const ALL: [Self; 5] = [
        Self::Idle,
        Self::Working,
        Self::Done,
        Self::Blocked,
        Self::Error,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Error => "error",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == value)
    }
}

/// Why a program is blocked. Approvals and questions belong to the running turn; a sign-in or
/// unnamed block outlives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

impl BlockedKind {
    pub const ALL: [Self; 3] = [Self::Permission, Self::Question, Self::Auth];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Auth => "auth",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// True for blocks scoped to the running turn (`permission`, `question`).
    pub const fn is_turn_scoped(self) -> bool {
        matches!(self, Self::Permission | Self::Question)
    }
}

/// The state a report carries: one of the five states or `clear` (drop the record).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReportedState {
    State(ProgramState),
    Clear,
}

/// One validated status report for the root record or a child id beneath it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramStatusReport {
    /// `None` addresses the root record; children use `/`-separated id segments.
    pub id: Option<String>,
    pub state: ReportedState,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

impl ProgramStatusReport {
    /// True while this state may carry `progress`.
    pub fn carries_progress(&self) -> bool {
        matches!(
            self.state,
            ReportedState::State(ProgramState::Working | ProgramState::Blocked)
        )
    }

    /// `done`/`error` outlive the program that reported them, so the user still finds the result.
    pub fn outlives_program(&self) -> bool {
        matches!(
            self.state,
            ReportedState::State(ProgramState::Done | ProgramState::Error)
        )
    }
}

/// A decoded OSC 7501 body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramStatusMessage {
    Query,
    Report(ProgramStatusReport),
}

/// Everything in a PTY stream that touches OSC 7501 records or ends their lifetime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramStatusEvent {
    Query,
    Report(ProgramStatusReport),
    /// A new shell prompt (`OSC 133 ; A`) ends the running program's records.
    PromptStart,
    /// A full terminal reset (`ESC c`) ends them too.
    FullReset,
}

impl fmt::Display for ProgramState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for BlockedKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn is_valid_id(id: &str) -> bool {
    if id.len() > MAX_ID_LENGTH {
        return false;
    }
    id.split('/').count() <= MAX_ID_DEPTH
        && id.split('/').all(|segment| {
            (1..=32).contains(&segment.len())
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'))
        })
}

fn is_key(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_lowercase())
}

fn is_value(value: &str) -> bool {
    value.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-')
    })
}

fn is_app(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'))
}

fn decode_base64(encoded: &str) -> Option<Vec<u8>> {
    let unpadded = encoded.trim_end_matches('=');
    if unpadded.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(unpadded.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in unpadded.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}

/// Decoded single-line text, or `None` when the report must be discarded whole.
fn decode_text(encoded: &str, max_decoded: usize) -> Option<String> {
    if !encoded
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return None;
    }
    let bytes = decode_base64(encoded)?;
    if bytes.len() > max_decoded {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    // The spec refuses decoded C0/DEL/C1 controls.
    if text
        .chars()
        .any(|c| matches!(c as u32, 0x00..=0x1f | 0x7f..=0x9f))
    {
        return None;
    }
    Some(text)
}

/// Parse the body between `OSC 7501;` and its terminator. `None` means ignore.
pub fn parse_program_status_body(body: &str) -> Option<ProgramStatusMessage> {
    if body.len() > PROGRAM_STATUS_MAX_BODY_BYTES {
        return None;
    }
    if body.trim() == "?" {
        return Some(ProgramStatusMessage::Query);
    }
    let mut values: Vec<(String, String)> = Vec::new();
    let mut texts: Vec<(String, String)> = Vec::new();
    for pair in body.split(':') {
        let Some(equals) = pair.find('=') else {
            continue;
        };
        let key = pair[..equals].trim();
        let value = pair[equals + 1..].trim();
        // Per occurrence and before the grammar skip: a broken cap voids the report, even when a
        // duplicate follows. The encoded caps also bound decoding work.
        if key.len() > MAX_KEY_BYTES
            || (key == "app" && value.len() > MAX_APP_BYTES)
            || (key == "msg" && value.len() > MAX_MSG_ENCODED)
            || (key == "title" && value.len() > MAX_TITLE_ENCODED)
            || (key == "id" && !is_valid_id(value))
        {
            return None;
        }
        // Malformed pairs are skipped; the rest of the report still applies.
        if !is_key(key) || !is_value(value) {
            continue;
        }
        if key == "msg" || key == "title" {
            let limit = if key == "msg" {
                MAX_MSG_DECODED
            } else {
                MAX_TITLE_DECODED
            };
            let text = decode_text(value, limit)?;
            texts.push((key.to_owned(), text));
            continue;
        }
        values.push((key.to_owned(), value.to_owned()));
    }
    let lookup = |key: &str| {
        values
            .iter()
            .rev()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let state = lookup("state")?;
    let state = if state == "clear" {
        ReportedState::Clear
    } else {
        ReportedState::State(ProgramState::parse(state)?)
    };
    let mut report = ProgramStatusReport {
        id: lookup("id").map(str::to_owned),
        state,
        kind: None,
        progress: None,
        app: None,
        title: None,
        msg: None,
    };
    if state == ReportedState::State(ProgramState::Blocked)
        && let Some(kind) = lookup("kind").and_then(BlockedKind::parse)
    {
        report.kind = Some(kind);
    }
    if report.carries_progress()
        && let Some(raw) = lookup("progress")
    {
        let digits = raw.trim_start_matches('0');
        let digits = if digits.is_empty() { "0" } else { digits };
        // Leading zeros collapse; more than three remaining digits are out of range.
        if digits.len() <= 3
            && let Ok(value) = digits.parse::<u16>()
            && value <= 100
        {
            report.progress = u8::try_from(value).ok();
        }
    }
    if let Some(app) = lookup("app")
        && is_app(app)
    {
        report.app = Some(app.to_owned());
    }
    let last_text = |key: &str| {
        texts
            .iter()
            .rev()
            .find(|(name, _)| name == key)
            .map(|(_, text)| text.as_str())
            .filter(|text| !text.is_empty())
    };
    report.msg = last_text("msg").map(str::to_owned);
    report.title = last_text("title").map(str::to_owned);
    Some(ProgramStatusMessage::Report(report))
}

enum FrameEnd {
    Bel(usize),
    St(usize),
    Aborted(usize),
    Esc(usize),
    Pending,
}

/// Find where an OSC frame starting at `from` ends within `limit`.
fn find_osc_terminator(data: &[u8], from: usize, limit: usize) -> FrameEnd {
    let end = limit.min(data.len());
    let mut index = from;
    while index < end {
        match data[index] {
            0x07 => return FrameEnd::Bel(index),
            0x18 | 0x1a => return FrameEnd::Aborted(index),
            0x1b => {
                if index + 1 < data.len() {
                    return if data[index + 1] == b'\\' {
                        FrameEnd::St(index)
                    } else {
                        FrameEnd::Esc(index)
                    };
                }
                return FrameEnd::Pending;
            }
            _ => {}
        }
        index += 1;
    }
    FrameEnd::Pending
}

fn frame_end_index(end: &FrameEnd) -> Option<usize> {
    match end {
        FrameEnd::Bel(index) | FrameEnd::Aborted(index) => Some(*index + 1),
        FrameEnd::Esc(index) => Some(*index),
        FrameEnd::St(index) => Some(*index + 2),
        FrameEnd::Pending => None,
    }
}

fn frame_aborted(end: &FrameEnd) -> bool {
    matches!(end, FrameEnd::Aborted(_))
}

fn starts_with_at(data: &[u8], at: usize, needle: &[u8]) -> bool {
    data.get(at..at + needle.len()) == Some(needle)
}

/// Longest suffix of `data` that could still grow into a marker.
fn marker_prefix_carry(data: &[u8]) -> usize {
    let Some(last_esc) = data.iter().rposition(|b| *b == 0x1b) else {
        return data.len();
    };
    let suffix = &data[last_esc..];
    if suffix.len() >= PROGRAM_STATUS_OSC_PREFIX.len() {
        return data.len();
    }
    let markers: [&[u8]; 3] = [
        PROGRAM_STATUS_OSC_PREFIX,
        PROMPT_START_MARKER,
        FULL_RESET_MARKER,
    ];
    for marker in markers {
        if marker.len() > suffix.len() && marker.starts_with(suffix) {
            return last_esc;
        }
    }
    data.len()
}

/// Stateful OSC 7501 scanner for one PTY stream. Does not strip anything from the stream.
#[derive(Default)]
pub struct Osc7501Scanner {
    pending: Vec<u8>,
}

impl fmt::Debug for Osc7501Scanner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Osc7501Scanner")
            .field("pending", &self.pending.len())
            .finish()
    }
}

impl Osc7501Scanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consume `bytes` and return every event in stream order.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<ProgramStatusEvent> {
        if self.pending.is_empty() && !bytes.contains(&0x1b) {
            return Vec::new();
        }
        let mut data = std::mem::take(&mut self.pending);
        data.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut cursor = 0usize;
        let mut hold_from: Option<usize> = None;
        while cursor < data.len() {
            let Some(esc_rel) = data[cursor..].iter().position(|b| *b == 0x1b) else {
                break;
            };
            let esc = cursor + esc_rel;
            if starts_with_at(&data, esc, FULL_RESET_MARKER) {
                cursor = esc + FULL_RESET_MARKER.len();
                events.push(ProgramStatusEvent::FullReset);
                continue;
            }
            if starts_with_at(&data, esc, PROMPT_START_MARKER) {
                let after_mark = esc + PROMPT_START_MARKER.len();
                let next = data.get(after_mark).copied();
                // The whole frame matters: `133;AB` is another mark, and a split frame must not
                // end the program early.
                let is_prompt_start = matches!(next, None | Some(0x07 | 0x1b | b';'));
                if is_prompt_start {
                    let limit = after_mark + MAX_PROMPT_START_OPTIONS_LENGTH;
                    let terminator = find_osc_terminator(&data, after_mark, limit);
                    if let Some(after) = frame_end_index(&terminator) {
                        cursor = after;
                        if !frame_aborted(&terminator) {
                            events.push(ProgramStatusEvent::PromptStart);
                        }
                        continue;
                    }
                    if data.len().saturating_sub(after_mark) < MAX_PROMPT_START_OPTIONS_LENGTH {
                        hold_from = Some(esc);
                        break;
                    }
                }
                cursor = after_mark;
                continue;
            }
            if starts_with_at(&data, esc, PROGRAM_STATUS_OSC_PREFIX) {
                let body_start = esc + PROGRAM_STATUS_OSC_PREFIX.len();
                let limit = body_start + PROGRAM_STATUS_MAX_BODY_BYTES + 1;
                let terminator = find_osc_terminator(&data, body_start, limit);
                let Some(after) = frame_end_index(&terminator) else {
                    // A trailing ESC may open the ST of a body already at the cap.
                    let retainable =
                        PROGRAM_STATUS_MAX_BODY_BYTES + usize::from(data.last() == Some(&0x1b));
                    if data.len().saturating_sub(body_start) <= retainable {
                        hold_from = Some(esc);
                        break;
                    }
                    // Over the sequence cap: discard whole and resume after the introducer.
                    cursor = body_start;
                    continue;
                };
                if !frame_aborted(&terminator) {
                    let body_end = match terminator {
                        FrameEnd::Bel(index) | FrameEnd::Aborted(index) | FrameEnd::Esc(index) => {
                            index
                        }
                        FrameEnd::St(index) => index,
                        FrameEnd::Pending => body_start,
                    };
                    if let Some(body) = data.get(body_start..body_end) {
                        let body = String::from_utf8_lossy(body);
                        match parse_program_status_body(&body) {
                            Some(ProgramStatusMessage::Query) => {
                                events.push(ProgramStatusEvent::Query);
                            }
                            Some(ProgramStatusMessage::Report(report)) => {
                                events.push(ProgramStatusEvent::Report(report));
                            }
                            None => {}
                        }
                    }
                }
                cursor = after;
                continue;
            }
            // A truncated prefix of a marker at the end of the chunk waits for the next chunk.
            let remaining = &data[esc..];
            let markers: [&[u8]; 3] = [
                PROGRAM_STATUS_OSC_PREFIX,
                PROMPT_START_MARKER,
                FULL_RESET_MARKER,
            ];
            if remaining.len() < PROGRAM_STATUS_OSC_PREFIX.len()
                && markers
                    .iter()
                    .any(|marker| marker.len() > remaining.len() && marker.starts_with(remaining))
            {
                hold_from = Some(esc);
                break;
            }
            cursor = esc + 1;
        }
        let keep_from = match hold_from {
            Some(start) => start,
            None => marker_prefix_carry(&data),
        };
        self.pending = data[keep_from..].to_vec();
        if self.pending.len() > PROGRAM_STATUS_MAX_BODY_BYTES + 16 {
            self.pending.clear();
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(body: &str) -> Option<ProgramStatusReport> {
        match parse_program_status_body(body) {
            Some(ProgramStatusMessage::Report(report)) => Some(report),
            _ => None,
        }
    }

    #[test]
    fn parses_a_working_root_report() {
        let report = parse("state=working:app=claude-code:msg=d29ybGQ=").expect("report");
        assert_eq!(report.id, None);
        assert_eq!(report.state, ReportedState::State(ProgramState::Working));
        assert_eq!(report.app.as_deref(), Some("claude-code"));
        assert_eq!(report.msg.as_deref(), Some("world"));
    }

    #[test]
    fn blocked_kind_only_applies_when_blocked() {
        let blocked = parse("state=blocked:kind=permission:progress=50").expect("blocked");
        assert_eq!(blocked.kind, Some(BlockedKind::Permission));
        assert_eq!(blocked.progress, Some(50));
        let working = parse("state=working:kind=auth:progress=101").expect("working");
        assert_eq!(working.kind, None);
        assert_eq!(working.progress, None);
    }

    #[test]
    fn rejects_malformed_reports_and_keeps_valid_pairs() {
        assert!(parse("state=bogus").is_none());
        assert!(parse("state=working:id=a//b").is_none());
        assert!(parse("state=working:msg=abcde").is_none());
        assert!(parse("state=working:msg=AA==").is_none());
        assert!(parse("state=working:msg=***").is_some());
        let report = parse("junk:state=working").expect("report");
        assert_eq!(report.state, ReportedState::State(ProgramState::Working));
        let clear = parse("state=clear").expect("clear");
        assert_eq!(clear.state, ReportedState::Clear);
    }

    #[test]
    fn query_and_reply() {
        assert_eq!(
            parse_program_status_body(" ? "),
            Some(ProgramStatusMessage::Query)
        );
        assert_eq!(
            PROGRAM_STATUS_QUERY_REPLY,
            "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
        );
    }

    #[test]
    fn scanner_handles_split_chunks_and_lifetimes() {
        let mut scanner = Osc7501Scanner::new();
        let first = scanner.feed(b"hello \x1b]7501;state=work");
        assert!(first.is_empty());
        let second = scanner.feed(b"ing:app=codex\x07tail\x1b]133;A\x07\x1bc");
        assert_eq!(
            second,
            vec![
                ProgramStatusEvent::Report(ProgramStatusReport {
                    id: None,
                    state: ReportedState::State(ProgramState::Working),
                    kind: None,
                    progress: None,
                    app: Some("codex".to_owned()),
                    title: None,
                    msg: None,
                }),
                ProgramStatusEvent::PromptStart,
                ProgramStatusEvent::FullReset,
            ]
        );
    }

    #[test]
    fn scanner_reads_query_with_st_and_ignores_oversize() {
        let mut scanner = Osc7501Scanner::new();
        let events = scanner.feed(b"\x1b]7501;?\x1b\\");
        assert_eq!(events, vec![ProgramStatusEvent::Query]);
        let mut big = Vec::new();
        big.extend_from_slice(b"\x1b]7501;state=working:");
        big.extend(std::iter::repeat_n(
            b'a',
            PROGRAM_STATUS_MAX_BODY_BYTES + 40,
        ));
        big.extend_from_slice(b"\x07\x1b]7501;state=done\x07");
        let events = scanner.feed(&big);
        assert_eq!(
            events,
            vec![ProgramStatusEvent::Report(ProgramStatusReport {
                id: None,
                state: ReportedState::State(ProgramState::Done),
                kind: None,
                progress: None,
                app: None,
                title: None,
                msg: None,
            })]
        );
    }
}
