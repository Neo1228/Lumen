//! What the person is told when a plugin that judges tool calls was passed over, or when nobody can
//! say which plugins judge.
//!
//! The app takes the notices of its own turns from memory. Any other process (`lumen hook gate`, a
//! tool server, a run of the command line) leaves them in a file of the data folder, where a
//! running app finds them.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Longest text of a plugin that is shown, in characters.
const MAX_REASON_CHARS: usize = 1_000;
/// Notices kept until someone reads them.
const MAX_NOTES: usize = 16;
const FILE: &str = "plugin-notices.jsonl";
const LOCK_FILE: &str = "plugin-notices.lock";
const LOCK_WAIT: Duration = Duration::from_secs(2);
const MAX_BYTES: u64 = 256 * 1024;

/// Why a plugin gave no usable answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// It answered in time with something that is no answer, while nothing about it had changed:
    /// the only cause for which `onError` counts.
    BadAnswer,
    Changed,
    Missing,
    Unreadable,
    /// The copy it ran from was changed.
    Copy,
    /// One question alone used up its time.
    Late,
    /// The call has more files than it could judge in its time.
    Split,
    /// The call does not fit into a question, or what the plugin says of it into an answer.
    TooLarge,
    /// Its process ended.
    Ended,
    /// Its program, or what runs it, is not there.
    NoProgram,
    /// The record of what the user allowed is damaged. Every call is refused, and no plugin is
    /// named.
    Record,
    /// It sent a message that is not valid JSON.
    Garbled,
    /// Its answer was none after a host call of it had failed.
    HostCall,
    /// It did judge: the system confines it less than when the user allowed it.
    WeakerSandbox,
    /// Anything else, also what a newer Lumen calls by another name.
    #[serde(other)]
    Unclear,
}

impl Cause {
    /// Whether the call is refused whatever the plugin's `onError` says. Every cause does but the
    /// one, so that an agent cannot rid itself of its judge in a way nobody thought of.
    #[must_use]
    pub fn refuses(self) -> bool {
        !matches!(self, Self::BadAnswer)
    }
}

/// A plugin that gave no usable answer about a call.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unanswered {
    pub plugin: String,
    pub cause: Cause,
    pub reason: String,
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            plugin,
            cause,
            reason,
        } = self;
        match cause {
            Cause::WeakerSandbox => write!(f, "plugin {plugin} has a weaker sandbox: {reason}"),
            Cause::Record => write!(f, "tool calls are refused: {reason}"),
            cause if cause.refuses() => write!(
                f,
                "plugin {plugin} could not judge a tool call, so the call is refused: {reason}"
            ),
            _ => write!(
                f,
                "plugin {plugin} gave no answer before a tool call, so the call goes on: {reason}"
            ),
        }
    }
}

static NOTES: Mutex<VecDeque<Unanswered>> = Mutex::new(VecDeque::new());
static SHOWN_HERE: AtomicBool = AtomicBool::new(false);

/// This process shows the notices to the person itself.
pub fn show_notices_here() {
    SHOWN_HERE.store(true, Ordering::SeqCst);
}

/// Take what was noted in this process since the last call, oldest first.
#[must_use]
pub fn take_unanswered() -> Vec<Unanswered> {
    let mut notes = NOTES.lock().unwrap_or_else(PoisonError::into_inner);
    notes.drain(..).collect()
}

/// Text of a plugin as it may be shown: one line without control characters or marks that reorder
/// text, and not longer than [`MAX_REASON_CHARS`].
pub(super) fn clean(text: &str) -> String {
    let shown: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_REASON_CHARS)
        .collect();
    shown.trim().to_owned()
}

pub(crate) fn note(data_dir: &Path, unanswered: Unanswered) {
    if !SHOWN_HERE.load(Ordering::SeqCst) {
        leave(data_dir, &unanswered);
    }
    {
        let mut notes = NOTES.lock().unwrap_or_else(PoisonError::into_inner);
        if notes.back() == Some(&unanswered) {
            return;
        }
        if notes.len() >= MAX_NOTES {
            notes.pop_front();
        }
        notes.push_back(unanswered);
    }
    lumen_core::jobs::notify_completion();
}

/// Tell that plugin `id` runs less confined than when the user allowed it.
pub(crate) fn note_weaker_sandbox(data_dir: &Path, id: &str, reason: String) {
    let plugin = id.to_owned();
    let cause = Cause::WeakerSandbox;
    note(
        data_dir,
        Unanswered {
            plugin,
            cause,
            reason,
        },
    );
}

fn read(path: &Path) -> Vec<Unanswered> {
    use std::io::Read as _;
    let mut text = String::new();
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    if file.take(MAX_BYTES).read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .take(MAX_NOTES)
        .collect()
}

/// Keep a notice for the app, once per plugin and cause.
fn leave(data_dir: &Path, unanswered: &Unanswered) {
    let path = data_dir.join(FILE);
    let Ok(_lock) = lumen_common::fslock::lock_file(&data_dir.join(LOCK_FILE), LOCK_WAIT) else {
        return;
    };
    let mut notes = read(&path);
    let same =
        |known: &Unanswered| known.plugin == unanswered.plugin && known.cause == unanswered.cause;
    if notes.len() >= MAX_NOTES || notes.iter().any(same) {
        return;
    }
    notes.push(unanswered.clone());
    let lines: Vec<String> = notes
        .iter()
        .filter_map(|note| serde_json::to_string(note).ok())
        .collect();
    // The call itself was decided; a notice that cannot be kept changes nothing about it.
    let _ = lumen_core::fsutil::write_private(&path, lines.join("\n"));
}

/// Take what other processes left in `data_dir`.
#[must_use]
pub fn take_left(data_dir: &Path) -> Vec<Unanswered> {
    let path = data_dir.join(FILE);
    if !path.exists() {
        return Vec::new();
    }
    let Ok(_lock) = lumen_common::fslock::lock_file(&data_dir.join(LOCK_FILE), LOCK_WAIT) else {
        return Vec::new();
    };
    let notes = read(&path);
    if std::fs::remove_file(&path).is_err() {
        return Vec::new();
    }
    notes
        .into_iter()
        .map(|note| Unanswered {
            plugin: clean(&note.plugin),
            cause: note.cause,
            reason: clean(&note.reason),
        })
        .collect()
}
