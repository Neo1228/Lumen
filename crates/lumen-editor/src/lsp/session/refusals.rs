//! What a server in the sandbox says about a write that was refused. It reads the project and
//! writes only build folders; when it needs more, such as a lock file, it says so in a message or
//! on its error output, and the editor asks the person. What it was refused outside the project,
//! such as a package cache, is told once.

use std::collections::HashSet;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use lumen_common::sandbox::{RefusedWrite, refused_elsewhere, refused_writes};
use serde_json::{Value, json};

use super::types::Event;

/// Name of the message to the session; no server sends one like it.
const NOTE: &str = "__refused";

/// Error output looked at together: a path and the reason can be some lines apart.
const TAIL: usize = 2048;

/// Different paths of the project passed on for one server, whatever way it says them.
pub const MAX_REFUSED: usize = 8;

/// The refusal in a message of the session to itself.
pub(super) fn read(message: &Value) -> Option<Event> {
    let found = message.get(NOTE)?;
    let path = PathBuf::from(found.get("path")?.as_str()?);
    let is = |name: &str| found.get(name).and_then(Value::as_bool).unwrap_or(false);
    Some(if is("elsewhere") {
        Event::RefusedElsewhere(path)
    } else {
        Event::Refused(RefusedWrite {
            path,
            folder: is("folder"),
        })
    })
}

/// What was passed on for one server, by both ways it has to say something.
#[derive(Default)]
struct Passed {
    inside: HashSet<PathBuf>,
    elsewhere: bool,
}

/// Passes on the refusals in what one server says.
#[derive(Clone)]
pub(super) struct Refusals {
    root: PathBuf,
    tx: SyncSender<Value>,
    passed: Arc<Mutex<Passed>>,
}

impl Refusals {
    pub(super) fn new(root: PathBuf, tx: SyncSender<Value>) -> Self {
        Self {
            root,
            tx,
            passed: Arc::default(),
        }
    }

    /// Read the error output of a server to its end, which also keeps the server from waiting on
    /// a full pipe.
    pub(super) fn listen(self, mut pipe: impl Read + Send + 'static) -> JoinHandle<()> {
        thread::spawn(move || {
            let mut tail = String::new();
            let mut chunk = [0u8; 4096];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => return,
                    Ok(read) => tail.push_str(&String::from_utf8_lossy(&chunk[..read])),
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => return,
                }
                if self.heard(&tail) {
                    lumen_core::jobs::notify_completion();
                }
                let cut = tail.len().saturating_sub(TAIL);
                tail.drain(..tail.ceil_char_boundary(cut));
            }
        })
    }

    /// Look at `value`, a message of the server to the person or the log.
    pub(super) fn message(&self, value: &Value) {
        let Some(params) = value.get("params") else {
            return;
        };
        let text = |of: &Value| of.get("message").and_then(Value::as_str).map(str::to_owned);
        let said: Vec<String> = match value.get("method").and_then(Value::as_str) {
            Some("window/logMessage" | "window/showMessage" | "window/showMessageRequest") => {
                text(params).into_iter().collect()
            }
            Some("textDocument/publishDiagnostics") => {
                let items = params.get("diagnostics").and_then(Value::as_array);
                items.into_iter().flatten().filter_map(text).collect()
            }
            _ => return,
        };
        for text in &said {
            self.heard(text);
        }
    }

    /// Pass on what is new in `said`; whether there was anything. A full inbox loses it, and the
    /// server says it again when it tries again.
    fn heard(&self, said: &str) -> bool {
        let mut passed = self.passed.lock().unwrap_or_else(PoisonError::into_inner);
        let mut any = false;
        for refused in refused_writes(said, &self.root) {
            if passed.inside.len() >= MAX_REFUSED || passed.inside.contains(&refused.path) {
                continue;
            }
            let path = refused.path.to_string_lossy();
            let note = json!({ NOTE: { "path": path, "folder": refused.folder } });
            if self.tx.try_send(note).is_ok() {
                passed.inside.insert(refused.path);
                any = true;
            }
        }
        if !passed.elsewhere
            && let Some(path) = refused_elsewhere(said, &self.root).first()
        {
            let note = json!({ NOTE: { "path": path.to_string_lossy(), "elsewhere": true } });
            passed.elsewhere = self.tx.try_send(note).is_ok();
            any |= passed.elsewhere;
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn message(text: &str) -> Value {
        json!({"method": "window/showMessage", "params": {"message": text}})
    }

    #[test]
    fn a_refusal_is_heard_in_messages_and_on_the_error_output() {
        let root = Path::new("/w");
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let refusals = Refusals::new(root.to_path_buf(), tx);
        refusals.message(&message("all is well"));
        refusals.message(&message("open /w/go.sum: read-only file system"));
        let said = b"failed to write `/w/Cargo.lock`\n\nCaused by:\n  Operation not permitted\n\
                     mkdir /h/go/pkg: operation not permitted\n";
        let twice = [&said[..], &said[..]].concat();
        assert!(refusals.listen(std::io::Cursor::new(twice)).join().is_ok());
        let heard: Vec<Event> = rx.iter().filter_map(|message| read(&message)).collect();
        let inside = |name: &str| {
            Event::Refused(RefusedWrite {
                path: root.join(name),
                folder: false,
            })
        };
        let elsewhere = Event::RefusedElsewhere(PathBuf::from("/h/go/pkg"));
        assert_eq!(heard, [inside("go.sum"), inside("Cargo.lock"), elsewhere]);
    }

    /// A plugin of the project can send any number of them, by either way.
    #[test]
    fn a_server_that_says_it_without_end_is_heard_a_few_times() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1000);
        let refusals = Refusals::new(PathBuf::from("/w"), tx);
        let said = |at: usize| format!("open /w/f{at}: read-only file system\n");
        for at in 0..100 {
            refusals.message(&message(&said(at)));
        }
        let errors: String = (100..200).map(said).collect();
        let errors = std::io::Cursor::new(errors.into_bytes());
        assert!(refusals.listen(errors).join().is_ok());
        assert_eq!(rx.iter().count(), MAX_REFUSED);
    }
}
