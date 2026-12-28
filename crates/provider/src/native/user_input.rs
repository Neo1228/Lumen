//! `request_secret` and `wait_for_user`: the two things only the person at the screen can do.
//!
//! A typed secret never becomes text the agent holds. It waits in the turn's [`Vault`] for the
//! next `run_command`, is handed to that one process as an environment variable (or as a private
//! temporary file), and is masked in everything that command and later tools of the turn report.
//! The vault is dropped, and the value overwritten, when the turn ends. Copies the operating
//! system makes (the child's environment, the pipe buffers) are outside that guarantee.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lumen_common::ToolStatus;
use lumen_common::secrets::Secret;
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use crate::types::{
    ApprovalDecision, ApprovalKind, ApprovalPreview, ApprovalRequest, ChatRequest, FileChange,
    FileContent, SecretAsk, SecretSlot,
};

pub(crate) const REQUEST_SECRET: &str = "request_secret";
pub(crate) const WAIT_FOR_USER: &str = "wait_for_user";

/// Shortest value that can be masked without masking ordinary text.
pub(crate) const MIN_SECRET_BYTES: usize = 4;
const MAX_NAME_BYTES: usize = 64;
/// What stands in for a secret in a tool's output.
const MASK: &[u8] = b"[redacted secret]";
/// Longest run of a secret that may show up alone (a cut or partial print) without being masked.
const MAX_WINDOW: usize = 16;

pub(crate) fn is_user_input(name: &str) -> bool {
    matches!(name, REQUEST_SECRET | WAIT_FOR_USER)
}

pub(crate) fn definitions() -> [Value; 2] {
    [
        json!({
            "type": "function",
            "function": {
                "name": REQUEST_SECRET,
                "description": "Ask the user for a secret (API key, token, password) that your next command needs. The user types it into a masked field; you never see it. It is set as the environment variable `name` for your next run_command only and is masked in that command's output. Call this right before the command that needs it. Never ask for a secret in chat.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "Environment variable to set, such as API_TOKEN."},
                        "reason": {"type": "string", "description": "What the secret is and what you will do with it. The user reads this."},
                        "as_file": {"type": "boolean", "description": "Write the value to a private temporary file and set `name` to its path, for tools that read a key file. Defaults to false."}
                    },
                    "required": ["name", "reason"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": WAIT_FOR_USER,
                "description": "Pause until the user has done a step only a person can do (approve a sign-in, click in another application, plug in a device). The call returns when the user confirms or replies.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "instructions": {"type": "string", "description": "Exactly what the user should do, then what you will do next."}
                    },
                    "required": ["instructions"]
                }
            }
        }),
    ]
}

/// A value waiting for the next command.
pub(crate) struct Grant {
    name: String,
    value: Secret,
    as_file: bool,
}

#[derive(Default)]
struct VaultState {
    pending: Vec<Grant>,
    /// Every value typed this turn: all of them are masked until it ends.
    values: Vec<Secret>,
    patterns: Option<Arc<Patterns>>,
}

/// The secrets of one turn. Subagent threads see the values, to mask them, but never receive one.
#[derive(Clone, Default)]
pub(crate) struct Vault {
    state: Arc<Mutex<VaultState>>,
    borrowed: bool,
}

thread_local! {
    static CURRENT: RefCell<Option<Vault>> = const { RefCell::new(None) };
}

/// The vault of the turn this thread works for; an empty one outside a turn.
pub(crate) fn current() -> Vault {
    CURRENT.with(|vault| vault.borrow().clone().unwrap_or_default())
}

/// Run `work` with `vault` as this thread's vault.
pub(crate) fn scope<T>(vault: &Vault, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<Vault>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|vault| *vault.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(CURRENT.with(|slot| slot.borrow_mut().replace(vault.clone())));
    work()
}

/// `work` for another thread of the same turn: it masks what this turn masks.
pub(crate) fn carried<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let vault = Vault {
        borrowed: true,
        ..current()
    };
    move || scope(&vault, work)
}

impl Vault {
    fn lock(&self) -> MutexGuard<'_, VaultState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, grant: Grant) {
        let mut state = self.lock();
        state.pending.retain(|known| known.name != grant.name);
        state.values.push(grant.value.clone());
        state.patterns = Some(Arc::new(Patterns::new(&state.values)));
        state.pending.push(grant);
    }

    /// Names the next command receives.
    pub(crate) fn pending_names(&self) -> Vec<String> {
        if self.borrowed {
            return Vec::new();
        }
        self.lock()
            .pending
            .iter()
            .map(|grant| grant.name.clone())
            .collect()
    }

    /// The values for the command about to run; the next one gets none.
    pub(crate) fn take_pending(&self) -> Vec<Grant> {
        if self.borrowed {
            return Vec::new();
        }
        std::mem::take(&mut self.lock().pending)
    }

    /// What to mask; `None` while the turn holds no secret.
    pub(crate) fn patterns(&self) -> Option<Arc<Patterns>> {
        self.lock().patterns.clone()
    }

    /// `text` with every secret of the turn masked.
    pub(crate) fn scrub(&self, text: String) -> String {
        match self.patterns() {
            Some(patterns) => patterns.scrub(&text),
            None => text,
        }
    }

    /// `bytes` with every secret of the turn masked, for a copy that goes to disk.
    pub(crate) fn masked(&self, bytes: &[u8]) -> Vec<u8> {
        match self.patterns() {
            Some(patterns) if patterns.found_in(bytes) => {
                let mut scrubber = Scrubber::default();
                let mut out = scrubber.push(&patterns, bytes);
                out.extend(scrubber.finish());
                out
            }
            _ => bytes.to_vec(),
        }
    }

    /// A file holding a secret is recorded without its content, so no checkpoint keeps it.
    pub(crate) fn scrub_changes(&self, changes: &mut [FileChange]) {
        let Some(patterns) = self.patterns() else {
            return;
        };
        for change in changes {
            for side in [&mut change.before, &mut change.after] {
                if side.bytes().is_some_and(|bytes| patterns.found_in(bytes)) {
                    *side = FileContent::Unknown;
                }
            }
        }
    }

    /// Mask secrets in the lines an approval card would show and send to a phone.
    pub(crate) fn scrub_preview(&self, preview: &mut ApprovalPreview) {
        let Some(patterns) = self.patterns() else {
            return;
        };
        for line in preview
            .files
            .iter_mut()
            .flat_map(|file| file.hunks.iter_mut())
            .flat_map(|hunk| hunk.lines.iter_mut())
        {
            line.text = patterns.scrub(&line.text);
        }
    }
}

/// Byte strings that give a secret away: the value and its common encodings, each matched in
/// windows so that a cut, wrapped or partial print is masked too.
pub(crate) struct Patterns {
    windows: Vec<(usize, HashSet<Vec<u8>>)>,
}

impl Drop for Patterns {
    fn drop(&mut self) {
        for (_, known) in &mut self.windows {
            for mut window in known.drain() {
                window.zeroize();
            }
        }
    }
}

impl Patterns {
    fn new(values: &[Secret]) -> Self {
        let mut windows: Vec<(usize, HashSet<Vec<u8>>)> = Vec::new();
        for value in values {
            for variant in variants(value.expose()) {
                let len = variant.len();
                if len < MIN_SECRET_BYTES {
                    continue;
                }
                let width = if len <= 8 {
                    len
                } else {
                    (len / 4).clamp(8, MAX_WINDOW)
                };
                let at = match windows.iter().position(|(known, _)| *known == width) {
                    Some(at) => at,
                    None => {
                        windows.push((width, HashSet::new()));
                        windows.len() - 1
                    }
                };
                for window in variant.windows(width) {
                    windows[at].1.insert(window.to_vec());
                }
            }
        }
        Self { windows }
    }

    fn longest(&self) -> usize {
        self.windows
            .iter()
            .map(|(width, _)| *width)
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn scrub(&self, text: &str) -> String {
        let mut scrubber = Scrubber::default();
        let mut out = scrubber.push(self, text.as_bytes());
        out.extend(scrubber.finish());
        String::from_utf8_lossy(&out).into_owned()
    }

    fn found_in(&self, bytes: &[u8]) -> bool {
        self.windows
            .iter()
            .any(|(width, known)| bytes.windows(*width).any(|window| known.contains(window)))
    }
}

/// Masks a stream as it arrives, so an unmasked value is never buffered for display or saved:
/// the bytes a window may still reach are held back until the next chunk decides them.
#[derive(Default)]
pub(crate) struct Scrubber {
    held: Zeroizing<Vec<u8>>,
    covered: Vec<bool>,
    in_mask: bool,
}

impl Scrubber {
    pub(crate) fn push(&mut self, patterns: &Patterns, chunk: &[u8]) -> Vec<u8> {
        let before = self.held.len();
        self.held.extend_from_slice(chunk);
        self.covered.resize(self.held.len(), false);
        for (width, known) in &patterns.windows {
            let first = (before + 1).saturating_sub(*width);
            for start in first..(self.held.len() + 1).saturating_sub(*width) {
                if known.contains(&self.held[start..start + width]) {
                    self.covered[start..start + width].fill(true);
                }
            }
        }
        let decided = self
            .held
            .len()
            .saturating_sub(patterns.longest().saturating_sub(1));
        self.release(decided)
    }

    /// The bytes still held back, at the end of the stream.
    pub(crate) fn finish(&mut self) -> Vec<u8> {
        self.release(self.held.len())
    }

    fn release(&mut self, count: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(count);
        for (byte, covered) in self.held.drain(..count).zip(self.covered.drain(..count)) {
            if !covered {
                out.push(byte);
            } else if !self.in_mask {
                out.extend_from_slice(MASK);
            }
            self.in_mask = covered;
        }
        out
    }
}

/// The value as is, JSON-escaped, percent-encoded, in hex and in base64 (all three alignments,
/// for a value encoded inside a longer string such as a Basic authorization header).
fn variants(value: &str) -> Vec<Zeroizing<Vec<u8>>> {
    let bytes = value.as_bytes();
    let mut out = vec![Zeroizing::new(bytes.to_vec())];
    if let Ok(quoted) = serde_json::to_string(value) {
        let quoted = Zeroizing::new(quoted);
        out.push(Zeroizing::new(
            quoted.as_bytes()[1..quoted.len() - 1].to_vec(),
        ));
    }
    for upper in [false, true] {
        let hex = |byte: &u8| {
            if upper {
                format!("{byte:02X}")
            } else {
                format!("{byte:02x}")
            }
        };
        out.push(Zeroizing::new(
            bytes.iter().map(hex).collect::<String>().into_bytes(),
        ));
        let percent: String = bytes
            .iter()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() || b"-_.~".contains(byte) {
                    char::from(*byte).to_string()
                } else {
                    format!("%{}", hex(byte))
                }
            })
            .collect();
        out.push(Zeroizing::new(percent.into_bytes()));
    }
    for offset in 0..3usize {
        let mut shifted = Zeroizing::new(vec![0u8; offset]);
        shifted.extend_from_slice(bytes);
        // Characters that mix in the bytes before or after the value differ with them.
        let from = (offset * 8).div_ceil(6);
        let to = shifted.len() * 8 / 6;
        for alphabet in [
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/",
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_",
        ] {
            let encoded = base64(&shifted, alphabet);
            if from < to {
                out.push(Zeroizing::new(encoded[from..to].to_vec()));
            }
        }
    }
    out
}

fn base64(bytes: &[u8], alphabet: &[u8; 64]) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(bytes.len().div_ceil(3) * 4));
    for chunk in bytes.chunks(3) {
        let mut block = [0u8; 3];
        block[..chunk.len()].copy_from_slice(chunk);
        let number = u32::from(block[0]) << 16 | u32::from(block[1]) << 8 | u32::from(block[2]);
        for index in 0..=chunk.len() {
            out.push(alphabet[(number >> (18 - 6 * index) & 63) as usize]);
        }
    }
    out
}

/// What one command receives; its temporary files are wiped when this is dropped.
#[derive(Default)]
pub(crate) struct Exposed {
    pub(crate) env: Vec<(String, OsString)>,
    files: Vec<(PathBuf, usize)>,
}

impl Exposed {
    pub(crate) fn new(grants: &[Grant]) -> Result<Self, String> {
        let mut exposed = Self::default();
        // One folder per command, so a confined command reads its own files and no others.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let folder = secret_root().join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
        for grant in grants {
            let value = if grant.as_file {
                let path = write_private_file(&folder, grant.value.expose().as_bytes())
                    .map_err(|err| format!("could not write the secret file: {err}"))?;
                exposed
                    .files
                    .push((path.clone(), grant.value.expose().len()));
                path.into_os_string()
            } else {
                OsString::from(grant.value.expose())
            };
            exposed.env.push((grant.name.clone(), value));
        }
        Ok(exposed)
    }

    /// The folder of the temporary secret files, when the command gets one.
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        let (path, _) = self.files.first()?;
        path.parent().map(PathBuf::from)
    }
}

impl Drop for Exposed {
    fn drop(&mut self) {
        for (path, len) in &self.files {
            let _ = std::fs::write(path, vec![0u8; *len]);
            let _ = std::fs::remove_file(path);
        }
        if let Some(folder) = self.folder() {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

/// Where this process keeps secret files while their command runs.
pub(crate) fn secret_root() -> PathBuf {
    std::env::temp_dir().join(format!("lumen-secret-{}", std::process::id()))
}

/// A new file only this user can read, in a directory only this user can enter.
fn write_private_file(dir: &std::path::Path, content: &[u8]) -> std::io::Result<PathBuf> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    let path = dir.join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    // A leftover of an earlier process with this id is not reused.
    let _ = std::fs::remove_file(&path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&path)?.write_all(content)?;
    Ok(path)
}

/// A variable name a shell accepts and that does not change how the command or its loader runs.
fn check_name(name: &str) -> Result<(), String> {
    const RESERVED: [&str; 16] = [
        "PATH",
        "HOME",
        "SHELL",
        "ENV",
        "BASH_ENV",
        "IFS",
        "TERM",
        "LANG",
        "TMPDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "COMSPEC",
        "PATHEXT",
    ];
    let plain = !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && !name.starts_with(|ch: char| ch.is_ascii_digit())
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    if !plain {
        return Err(format!(
            "`name` must be an environment variable name (letters, digits and _, at most {MAX_NAME_BYTES})"
        ));
    }
    let upper = name.to_ascii_uppercase();
    if RESERVED.contains(&upper.as_str())
        || ["LD_", "DYLD_", "GIT_"]
            .iter()
            .any(|prefix| upper.starts_with(prefix))
    {
        return Err(format!("`{name}` is reserved; use another variable name"));
    }
    Ok(())
}

/// Run one of the two tools: put the card in front of the user and wait.
pub(crate) fn run(name: &str, args: &Value, request: &ChatRequest) -> (String, ToolStatus) {
    let vault = current();
    if vault.borrowed {
        return (
            format!("{name} is only available to the main agent; report what you need instead"),
            ToolStatus::Error,
        );
    }
    let text = |key: &str| {
        super::defs::arg_str(args, key)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (kind, detail) = if name == REQUEST_SECRET {
        let (Some(variable), Some(reason)) = (text("name"), text("reason")) else {
            return (
                "request_secret requires `name` and `reason`".to_string(),
                ToolStatus::Error,
            );
        };
        if let Err(message) = check_name(variable) {
            return (message, ToolStatus::Error);
        }
        let ask = SecretAsk {
            name: variable.to_string(),
            reason: reason.to_string(),
            as_file: args.get("as_file").and_then(Value::as_bool) == Some(true),
            slot: SecretSlot::default(),
        };
        (ApprovalKind::Secret(ask), format!("{name} {variable}"))
    } else {
        let Some(instructions) = text("instructions") else {
            return (
                "wait_for_user requires `instructions`".to_string(),
                ToolStatus::Error,
            );
        };
        let detail = format!("{name} {}", super::defs::escape_controls(instructions));
        (
            ApprovalKind::ManualStep {
                instructions: instructions.to_string(),
            },
            detail,
        )
    };
    let decision = request.approval.as_ref().map(|hook| {
        hook(ApprovalRequest {
            kind: kind.clone(),
            ..ApprovalRequest::tool(name, detail)
        })
    });
    match (decision, kind) {
        (Some(ApprovalDecision::Approve | ApprovalDecision::ApproveAlways), kind) => match kind {
            ApprovalKind::Secret(ask) => grant(&vault, ask),
            _ => (
                "The user says the step is done.".to_string(),
                ToolStatus::Done,
            ),
        },
        (Some(ApprovalDecision::DenyWith(reply)), ApprovalKind::Secret(_)) => (
            format!(
                "The user did not provide the secret: {}",
                vault.scrub(reply.trim().to_string())
            ),
            ToolStatus::Denied,
        ),
        (Some(ApprovalDecision::DenyWith(reply)), _) => (
            format!(
                "The user did not confirm the step and replied: {}",
                vault.scrub(reply.trim().to_string())
            ),
            ToolStatus::Denied,
        ),
        _ => (
            format!(
                "{name} got no answer: nobody can respond in this run (headless or unattended), or the request expired. Do not ask again; tell the user what they need to do, then stop."
            ),
            ToolStatus::Error,
        ),
    }
}

fn grant(vault: &Vault, ask: SecretAsk) -> (String, ToolStatus) {
    let Some(value) = ask.slot.take() else {
        return (
            "no value was entered for the secret".to_string(),
            ToolStatus::Error,
        );
    };
    let raw = value.expose();
    if raw.len() < MIN_SECRET_BYTES || raw.contains('\0') {
        return (
            format!(
                "the value was not used: it must have at least {MIN_SECRET_BYTES} characters and no NUL byte"
            ),
            ToolStatus::Error,
        );
    }
    let what = if ask.as_file {
        "the path of a private temporary file that holds the value"
    } else {
        "the value"
    };
    let variable = ask.name;
    let message = format!(
        "The user entered the secret. Your next run_command gets {what} in the environment variable {variable}; after that command it is gone. You cannot see it, and it is masked in output. Do not print or store it."
    );
    vault.add(Grant {
        name: variable,
        value,
        as_file: ask.as_file,
    });
    (message, ToolStatus::Done)
}

#[cfg(test)]
mod tests;
