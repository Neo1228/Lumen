//! iMessage through the Messages app on this Mac: the bot reads the owner's own conversation
//! (the "message yourself" thread) from the Messages database, read-only, and answers by asking
//! Messages to send into that same thread with `osascript`. There is no network protocol; both
//! halves need macOS permissions (Full Disk Access to read, Automation to send).
//!
//! Only a conversation whose single participant is an allowed address is read, so no other
//! thread of the owner's is ever looked at. The bot's own replies come back through the same
//! database; they are recognised by their text and skipped.

use super::resume;
use super::session::{self, RecentIds};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, params};

use super::net::{ConnectorError, ErrorKind};
use super::{
    ConnectorEnv, ConnectorStatus, Delivery, Inbound, Poster, StatusCell, deliver, hold_position,
    set_status, sleep_unless_stopped,
};
use super::{ConnectorForm, ConnectorKind, ConnectorSpec};

const DEFAULT_PROGRAM: &str = "/usr/bin/osascript";
const POLL: Duration = Duration::from_secs(2);
const SEND_TIMEOUT: Duration = Duration::from_secs(15);
/// Messages older than this are not answered when the bot starts after a pause.
const RECOVERY: Duration = Duration::from_secs(3600);
/// Rows read per poll.
const PAGE: i64 = 100;
/// Longest body read from the database, in bytes.
const MAX_BODY: usize = 262_144;
/// Seconds between the Unix epoch and the Messages epoch (2001-01-01).
const APPLE_EPOCH: i64 = 978_307_200;
/// Replies remembered for echo detection.
const ECHO_CAP: usize = 64;
const ECHO_TTL: Duration = Duration::from_secs(900);

/// Sends `text` to the chat with id `chat`. Both arrive as arguments, never inside the script.
const SEND_SCRIPT: &str = r#"on run argv
  set chatId to item 1 of argv
  set bodyText to item 2 of argv
  tell application "Messages"
    set targetChat to first chat whose id is chatId
    send bodyText to targetChat
  end tell
end run"#;

/// Typedstream prefix of an `NSAttributedString` whose first object is an `NSString`.
const RICH_HEADER: [u8; 73] = [
    0x04, 0x0b, 0x73, 0x74, 0x72, 0x65, 0x61, 0x6d, 0x74, 0x79, 0x70, 0x65, 0x64, 0x81, 0xe8, 0x03,
    0x84, 0x01, 0x40, 0x84, 0x84, 0x84, 0x12, 0x4e, 0x53, 0x41, 0x74, 0x74, 0x72, 0x69, 0x62, 0x75,
    0x74, 0x65, 0x64, 0x53, 0x74, 0x72, 0x69, 0x6e, 0x67, 0x00, 0x84, 0x84, 0x08, 0x4e, 0x53, 0x4f,
    0x62, 0x6a, 0x65, 0x63, 0x74, 0x00, 0x85, 0x92, 0x84, 0x84, 0x84, 0x08, 0x4e, 0x53, 0x53, 0x74,
    0x72, 0x69, 0x6e, 0x67, 0x01, 0x94, 0x84, 0x01, 0x2b,
];

/// The text of a message row: the plain column, or the string inside the rich-text blob.
/// `None` for an empty body, a body that is not valid UTF-8, one with an attachment marker, or
/// a blob in a layout this reader does not know.
pub(crate) fn decode_body(plain: Option<&[u8]>, rich: Option<&[u8]>) -> Option<String> {
    let bytes = match (plain.filter(|p| !p.is_empty()), rich) {
        (Some(plain), _) => plain.to_vec(),
        (None, Some(rich)) => rich_string(rich)?,
        (None, None) => return None,
    };
    if bytes.len() > MAX_BODY {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    (!text.trim().is_empty() && !text.contains('\u{fffc}')).then_some(text)
}

/// The string payload of the typedstream: the header the Messages app writes, then the
/// string's length (one byte, or a `0x81`/`0x82` marker and a little-endian 2 or 4 byte count)
/// and the bytes, closed by `0x86`.
fn rich_string(blob: &[u8]) -> Option<Vec<u8>> {
    let rest = blob.strip_prefix(RICH_HEADER.as_slice())?;
    let (marker, rest) = rest.split_first()?;
    let (size, rest) = match *marker {
        0..=0x7f => (usize::from(*marker), rest),
        0x81 => {
            let (n, rest) = rest.split_at_checked(2)?;
            (usize::from(u16::from_le_bytes([n[0], n[1]])), rest)
        }
        0x82 => {
            let (n, rest) = rest.split_at_checked(4)?;
            (
                usize::try_from(u32::from_le_bytes([n[0], n[1], n[2], n[3]])).ok()?,
                rest,
            )
        }
        _ => return None,
    };
    if rest.get(size) != Some(&0x86) {
        return None;
    }
    Some(rest[..size].to_vec())
}

/// The canonical form of an iMessage address: a lower-case email, or `+` and digits for a phone
/// number. `None` for anything else.
#[must_use]
pub fn canonical_address(raw: &str) -> Option<String> {
    let value = raw.trim();
    let value = value
        .strip_prefix("iMessage;-;")
        .unwrap_or(value)
        .trim_start_matches("mailto:")
        .trim_start_matches("tel:");
    if value.contains('@') {
        let ok = !value.contains(char::is_whitespace)
            && !value.contains([':', ';'])
            && value.split('@').count() == 2
            && value.split('@').all(|part| !part.is_empty());
        return ok.then(|| value.to_lowercase());
    }
    let cleaned: String = value
        .chars()
        .filter(|c| {
            !matches!(
                c,
                ' ' | '(' | ')' | '.' | '-' | '\u{a0}' | '\u{202f}' | '\u{200e}' | '\u{200f}'
            )
        })
        .collect();
    let digits = cleaned.strip_prefix('+')?;
    let long_enough = (8..=15).contains(&digits.len());
    (long_enough && digits.chars().all(|c| c.is_ascii_digit()) && !digits.starts_with('0'))
        .then_some(cleaned)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Milliseconds since the Unix epoch of a Messages `date` column (nanoseconds, or on old systems
/// seconds, since 2001-01-01).
fn date_ms(raw: i64) -> i64 {
    let secs = if raw.abs() > 10_000_000_000 {
        raw / 1_000_000_000
    } else {
        raw
    };
    secs.saturating_add(APPLE_EPOCH).saturating_mul(1000)
}

/// Replies the bot sent, so they are not read back as questions.
#[derive(Debug, Default)]
struct Echoes {
    sent: Mutex<VecDeque<(String, Instant)>>,
}

impl Echoes {
    fn note(&self, text: &str) {
        if let Ok(mut sent) = self.sent.lock() {
            sent.push_back((text.trim().to_owned(), Instant::now()));
            while sent.len() > ECHO_CAP {
                sent.pop_front();
            }
        }
    }

    /// Whether `text` is one of our replies; the match is used up.
    fn take(&self, text: &str) -> bool {
        let Ok(mut sent) = self.sent.lock() else {
            return false;
        };
        let now = Instant::now();
        sent.retain(|(_, at)| now.duration_since(*at) < ECHO_TTL);
        let wanted = text.trim();
        sent.iter()
            .position(|(known, _)| known == wanted)
            .is_some_and(|index| sent.remove(index).is_some())
    }
}

#[derive(Debug)]
struct IMessagePoster {
    program: PathBuf,
    echoes: Arc<Echoes>,
}

/// Run the send helper with a deadline; its stderr (bounded) explains a failure.
fn run_sender(program: &Path, chat: &str, text: &str) -> Result<(), ConnectorError> {
    let mut command = lumen_common::proc::command(lumen_common::host::program(program));
    command
        .arg("-e")
        .arg(SEND_SCRIPT)
        .arg(chat)
        .arg(text)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = lumen_common::proc::spawn_group(&mut command).map_err(|err| {
        ConnectorError::new(
            ErrorKind::Rejected,
            format!("cannot start the Messages helper: {err}"),
        )
    })?;
    // Drained while the helper runs, so a chatty child never blocks on a full pipe.
    let stderr_reader = child
        .stderr
        .take()
        .map(|pipe| std::thread::spawn(move || lumen_common::proc::read_bounded(pipe, 4096).0));
    let deadline = Instant::now() + SEND_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                lumen_common::proc::kill_tree(&mut child);
                let _ = child.wait();
                return Err(ConnectorError::transient("Messages did not answer in time"));
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    let stderr = stderr_reader
        .and_then(|reader| reader.join().ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let message = if stderr.contains("-1743") || stderr.contains("-1744") {
        "Allow Lumen to control Messages in System Settings > Privacy & Security > Automation"
            .to_owned()
    } else if stderr.contains("-1728") || stderr.contains("-1719") {
        "Messages has no conversation to send into; open Messages and message yourself once"
            .to_owned()
    } else {
        format!("Messages could not send: {}", stderr.trim())
    };
    Err(ConnectorError::new(ErrorKind::Rejected, message))
}

impl Poster for IMessagePoster {
    fn post(
        &self,
        chat: &str,
        _thread: Option<&str>,
        _reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConnectorError> {
        // Noted first: the row can reach the database before the helper returns.
        self.echoes.note(text);
        run_sender(&self.program, chat, text)
    }
}

fn database_path(env: &ConnectorEnv) -> Option<PathBuf> {
    let custom = env.config.endpoint.trim();
    if !custom.is_empty() {
        return Some(PathBuf::from(custom));
    }
    Some(lumen_core::proc::home_dir()?.join("Library/Messages/chat.db"))
}

fn cursor_path(env: &ConnectorEnv) -> Option<PathBuf> {
    resume::state_path(env, "imessage", "cursor")
}

fn load_cursor(env: &ConnectorEnv) -> Option<i64> {
    resume::load(cursor_path(env))
}

fn save_cursor(env: &ConnectorEnv, cursor: i64) {
    resume::save(cursor_path(env), &cursor.to_string());
}

/// Save `cursor` unless another connector is already further on. Call while holding it.
fn advance_cursor(env: &ConnectorEnv, cursor: i64) {
    if load_cursor(env).is_none_or(|current| current < cursor) {
        save_cursor(env, cursor);
    }
}

fn open(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).map_err(|err| {
        if path.exists() {
            "Messages cannot be read. Give Lumen Full Disk Access in System Settings > Privacy & Security.".to_owned()
        } else {
            format!("No Messages database at {} ({err})", path.display())
        }
    })?;
    conn.busy_timeout(Duration::from_secs(2))
        .map_err(|err| err.to_string())?;
    // A first read proves access and the layout.
    conn.query_row("SELECT 1 FROM message LIMIT 1", [], |_| Ok(()))
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(()),
            other => Err(other),
        })
        .map_err(|_| {
            "Messages cannot be read. Give Lumen Full Disk Access in System Settings > Privacy & Security.".to_owned()
        })?;
    Ok(conn)
}

fn max_rowid(conn: &Connection) -> i64 {
    conn.query_row("SELECT COALESCE(MAX(ROWID), 0) FROM message", [], |row| {
        row.get(0)
    })
    .unwrap_or(0)
}

/// One candidate row.
struct Row {
    id: i64,
    guid: String,
    plain: Option<Vec<u8>>,
    rich: Option<Vec<u8>>,
    created_ms: i64,
    chat: String,
    chat_id: i64,
}

fn read_rows(conn: &Connection, after: i64) -> Result<Vec<Row>, rusqlite::Error> {
    let mut statement = conn.prepare(
        "SELECT m.ROWID, m.guid, CAST(NULLIF(m.text, '') AS BLOB), m.attributedBody, m.date, c.guid, c.ROWID \
         FROM message m \
         JOIN chat_message_join j ON j.message_id = m.ROWID \
         JOIN chat c ON c.ROWID = j.chat_id \
         WHERE m.ROWID > ?1 AND m.service = 'iMessage' AND m.associated_message_type = 0 \
           AND m.item_type = 0 AND m.group_action_type = 0 AND m.cache_has_attachments = 0 \
           AND m.balloon_bundle_id IS NULL \
           AND (SELECT count(*) FROM chat_message_join x WHERE x.message_id = m.ROWID) = 1 \
         ORDER BY m.ROWID LIMIT ?2",
    )?;
    let rows = statement.query_map(params![after, PAGE], |row| {
        Ok(Row {
            id: row.get(0)?,
            guid: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
            plain: row.get(2)?,
            rich: row.get(3)?,
            created_ms: date_ms(row.get::<_, Option<i64>>(4)?.unwrap_or(0)),
            chat: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
            chat_id: row.get(6)?,
        })
    })?;
    rows.collect()
}

/// The single participant of a conversation, canonical; `None` for a group or a chat with nobody.
fn sole_participant(conn: &Connection, chat_id: i64) -> Option<String> {
    let mut statement = conn
        .prepare(
            "SELECT h.id FROM chat_handle_join x JOIN handle h ON h.ROWID = x.handle_id \
             WHERE x.chat_id = ?1 LIMIT 2",
        )
        .ok()?;
    let ids: Vec<String> = statement
        .query_map(params![chat_id], |row| row.get::<_, String>(0))
        .ok()?
        .flatten()
        .collect();
    match ids.as_slice() {
        [only] => canonical_address(only),
        _ => None,
    }
}

pub(super) const SPEC: ConnectorSpec = ConnectorSpec {
    slug: "imessage",
    title: "iMessage",
    // The Messages app signs in for the bot; nothing to store.
    message_limit: 4000,
    secret_fields: &[],
    form: ConnectorForm {
        chats: false,
        people_hint: "Your own iMessage address: a phone number with country code, or an email. \
                      Only your conversation with yourself is read.",
        people_placeholder: "me@mail.test, +15550100000",
        apply_hint: "Saving restarts this connector. Lumen needs Full Disk Access to read \
                     Messages and Automation permission to send.",
        shared_access: false,
        ..ConnectorForm::BOT
    },
    spawn,
};

pub(super) fn spawn(
    env: ConnectorEnv,
    inbox: Sender<Delivery>,
    status: StatusCell,
    stop: Arc<AtomicBool>,
) -> (Arc<dyn Poster>, JoinHandle<()>) {
    let echoes = Arc::new(Echoes::default());
    let program = env
        .sender
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_PROGRAM));
    let poster: Arc<dyn Poster> = Arc::new(IMessagePoster {
        program,
        echoes: echoes.clone(),
    });
    let handle = std::thread::spawn(move || run(&env, &echoes, &inbox, &status, &stop));
    (poster, handle)
}

fn fail(status: &StatusCell, text: &str) {
    set_status(status, ConnectorStatus::Failed(text.to_owned()));
}

fn run(
    env: &ConnectorEnv,
    echoes: &Echoes,
    inbox: &Sender<Delivery>,
    status: &StatusCell,
    stop: &AtomicBool,
) {
    if env.config.endpoint.trim().is_empty() && !cfg!(target_os = "macos") {
        fail(
            status,
            "iMessage needs the Messages app, which only runs on macOS",
        );
        return;
    }
    // Canonical address and the entry as the owner typed it: the allow-list compares the latter.
    let entries: Vec<(String, String)> = env
        .config
        .allowed_users
        .iter()
        .filter_map(|raw| canonical_address(raw).map(|canonical| (canonical, raw.clone())))
        .collect();
    let owners: Vec<String> = entries
        .iter()
        .map(|(canonical, _)| canonical.clone())
        .collect();
    if owners.is_empty() {
        fail(
            status,
            "Enter your own iMessage address (a phone number with country code, or an email) under Allowed people",
        );
        return;
    }
    let Some(path) = database_path(env) else {
        fail(status, "Cannot find the home folder");
        return;
    };
    let Some(conn) = session::connect(
        status,
        stop,
        |err| err.message.clone(),
        || {
            open(&path).map_err(|problem| {
                let kind = if problem.starts_with("Messages cannot be read") {
                    ErrorKind::Auth
                } else {
                    ErrorKind::Transient
                };
                ConnectorError::new(kind, problem)
            })
        },
    ) else {
        return;
    };
    set_status(
        status,
        ConnectorStatus::Connected(owners.first().cloned().unwrap_or_default()),
    );
    // Start after what is already there, so history is never answered; a saved cursor resumes
    // after a restart and still skips anything older than an hour.
    let started = now_ms();
    let saved = cursor_path(env);
    // Waits out a predecessor that is still handing a message over.
    let Some(mut cursor) = hold_position(saved.as_deref(), stop).map(|_hold| {
        let cursor = load_cursor(env)
            .unwrap_or_else(|| max_rowid(&conn))
            .min(max_rowid(&conn));
        save_cursor(env, cursor);
        cursor
    }) else {
        return;
    };
    let mut seen = RecentIds::default();
    let mut recent: VecDeque<(String, i64)> = VecDeque::new();
    let kind = ConnectorKind::IMessage;
    while !stop.load(Ordering::SeqCst) {
        let rows = match read_rows(&conn, cursor) {
            Ok(rows) => rows,
            Err(err) => {
                set_status(status, ConnectorStatus::Retrying(err.to_string()));
                if !sleep_unless_stopped(POLL, stop) {
                    return;
                }
                continue;
            }
        };
        // Rows read after stop are left for the next connector.
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let full = rows.len() as i64 >= PAGE;
        for row in rows {
            let handled = cursor;
            cursor = cursor.max(row.id);
            let Some(owner) = sole_participant(&conn, row.chat_id) else {
                continue;
            };
            if !owners.contains(&owner) {
                continue;
            }
            let Some(text) = decode_body(row.plain.as_deref(), row.rich.as_deref()) else {
                continue;
            };
            if row.created_ms < started.saturating_sub(RECOVERY.as_millis() as i64)
                || row.created_ms > now_ms() + 60_000
            {
                continue;
            }
            if is_repeat(&row, &text, &mut seen, &mut recent) || echoes.take(&text) {
                continue;
            }
            let typed = entries
                .iter()
                .find(|(canonical, _)| *canonical == owner)
                .map_or_else(|| owner.clone(), |(_, raw)| raw.clone());
            let message = Inbound {
                kind,
                chat: row.chat.clone(),
                user: typed,
                user_name: owner,
                text: text.trim().to_owned(),
                message_id: row.guid,
                thread: None,
                direct: true,
                mentioned: true,
                media: Vec::new(),
            };
            // Held from before the hand-over until the cursor is saved.
            let Some(_hold) = hold_position(saved.as_deref(), stop) else {
                return;
            };
            // Another connector may have handled this row since it was read.
            if load_cursor(env).is_some_and(|current| current >= row.id) {
                continue;
            }
            if !deliver(inbox, message) {
                advance_cursor(env, handled);
                return;
            }
            advance_cursor(env, cursor);
        }
        if let Some(_hold) = hold_position(saved.as_deref(), stop) {
            advance_cursor(env, cursor);
        } else {
            return;
        }
        if !full && !sleep_unless_stopped(POLL, stop) {
            return;
        }
    }
}

/// Whether this message was already taken, by its id or as a second copy from another device.
fn is_repeat(
    row: &Row,
    text: &str,
    seen: &mut RecentIds,
    recent: &mut VecDeque<(String, i64)>,
) -> bool {
    if !row.guid.is_empty() {
        if seen.contains(&row.guid) {
            return true;
        }
        seen.remember(row.guid.clone());
    }
    // A message typed on another device can appear twice (sent and received copy).
    if recent
        .iter()
        .any(|(known, at)| known == text && (row.created_ms - at).abs() < 5000)
    {
        return true;
    }
    recent.push_back((text.to_owned(), row.created_ms));
    if recent.len() > 32 {
        recent.pop_front();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_canonicalised() {
        assert_eq!(
            canonical_address(" Me@Mail.TEST "),
            Some("me@mail.test".into())
        );
        assert_eq!(
            canonical_address("iMessage;-;+1 (555) 010-1234"),
            Some("+15550101234".into())
        );
        assert_eq!(
            canonical_address("tel:+82 10-1234-5678"),
            Some("+821012345678".into())
        );
        assert_eq!(canonical_address("010-1234-5678"), None, "no country code");
        assert_eq!(canonical_address("+0123456789"), None);
        assert_eq!(canonical_address("+123"), None);
        assert_eq!(canonical_address("a b@x.test"), None);
        assert_eq!(canonical_address("a@b@c"), None);
        assert_eq!(canonical_address(""), None);
    }

    #[test]
    fn dates_convert_from_the_messages_epoch() {
        // 2024-01-01T00:00:00Z is 725_760_000 s after 2001-01-01.
        assert_eq!(date_ms(725_760_000_000_000_000), 1_704_067_200_000);
        assert_eq!(
            date_ms(725_760_000),
            1_704_067_200_000,
            "old second-based rows"
        );
    }

    fn rich(text: &str) -> Vec<u8> {
        let mut blob = rich_header();
        let bytes = text.as_bytes();
        if bytes.len() < 0x80 {
            blob.push(bytes.len() as u8);
        } else if bytes.len() <= 0xffff {
            blob.push(0x81);
            blob.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        } else {
            blob.push(0x82);
            blob.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        }
        blob.extend_from_slice(bytes);
        blob.push(0x86);
        blob
    }

    fn rich_header() -> Vec<u8> {
        RICH_HEADER.to_vec()
    }

    #[test]
    fn plain_and_rich_bodies_decode() {
        assert_eq!(decode_body(Some(b"hello"), None), Some("hello".into()));
        assert_eq!(
            decode_body(None, Some(&rich("hi there"))),
            Some("hi there".into())
        );
        let long = "x".repeat(300);
        assert_eq!(decode_body(None, Some(&rich(&long))), Some(long));
        assert_eq!(
            decode_body(None, Some(&rich("안녕하세요 🙂"))),
            Some("안녕하세요 🙂".into())
        );
    }

    #[test]
    fn bad_bodies_are_refused() {
        assert_eq!(decode_body(None, None), None);
        assert_eq!(decode_body(Some(b"   "), None), None);
        assert_eq!(decode_body(Some(&[0xff, 0xfe]), None), None);
        assert_eq!(
            decode_body(Some("a\u{fffc}b".as_bytes()), None),
            None,
            "attachment marker"
        );
        assert_eq!(decode_body(None, Some(b"not a typedstream")), None);
        let mut cut = rich("hello");
        cut.pop();
        assert_eq!(decode_body(None, Some(&cut)), None, "missing terminator");
        let mut lie = rich_header();
        lie.extend_from_slice(&[0x82, 0xff, 0xff, 0xff, 0x7f, b'a']);
        assert_eq!(decode_body(None, Some(&lie)), None, "length past the end");
        assert_eq!(decode_body(Some(&vec![b'a'; MAX_BODY + 1]), None), None);
    }

    #[test]
    fn echoes_are_matched_once() {
        let echoes = Echoes::default();
        echoes.note("Echo: hi ");
        assert!(echoes.take("Echo: hi"));
        assert!(!echoes.take("Echo: hi"), "used up");
        assert!(!echoes.take("something else"));
    }
}
