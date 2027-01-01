//! What a server in the sandbox says about a write that was refused. It reads the project and
//! writes only build folders; when it needs more, such as a lock file, it says so in a message or
//! on its error output, and the editor asks the person.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;
use std::thread::{self, JoinHandle};

use lumen_common::sandbox::{RefusedWrite, refused_write};
use serde_json::{Value, json};

/// Name of the message to the session; no server sends one like it.
const NOTE: &str = "__refused";

/// Error output looked at together: a path and the reason can be some lines apart.
const TAIL: usize = 2048;

/// Different paths passed on for one server.
const MAX_PATHS: usize = 32;

fn note(refused: &RefusedWrite) -> Value {
    json!({ NOTE: { "path": refused.path.to_string_lossy(), "folder": refused.folder } })
}

/// The refusal in a message of the session to itself.
pub(super) fn read(message: &Value) -> Option<RefusedWrite> {
    let found = message.get(NOTE)?;
    Some(RefusedWrite {
        path: PathBuf::from(found.get("path")?.as_str()?),
        folder: found
            .get("folder")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Read the error output of a server to its end, which also keeps the server from waiting on a
/// full pipe, and pass on the refusals in it.
pub(super) fn listen(
    mut pipe: impl Read + Send + 'static,
    root: PathBuf,
    tx: SyncSender<Value>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut seen = HashSet::new();
        let mut tail = String::new();
        let mut chunk = [0u8; 4096];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => return,
                Ok(read) => tail.push_str(&String::from_utf8_lossy(&chunk[..read])),
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            }
            if let Some(refused) = refused_write(&tail, &root) {
                tail.clear();
                if seen.len() < MAX_PATHS && seen.insert(refused.path.clone()) {
                    // A full inbox loses it; the server says it again when it tries again.
                    let _ = tx.try_send(note(&refused));
                    lumen_core::jobs::notify_completion();
                }
            }
            let cut = tail.len().saturating_sub(TAIL);
            tail.drain(..tail.ceil_char_boundary(cut));
        }
    })
}

/// Pass on a refusal that `value`, a message of the server, tells the person or the log about.
pub(super) fn pass_on(value: &Value, root: &Path, tx: &SyncSender<Value>) {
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
    if let Some(refused) = said.iter().find_map(|text| refused_write(text, root)) {
        let _ = tx.try_send(note(&refused));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_heard_in_messages_and_on_the_error_output() {
        let root = Path::new("/w");
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let message =
            |text: &str| json!({"method": "window/showMessage", "params": {"message": text}});
        pass_on(&message("all is well"), root, &tx);
        pass_on(&message("open /w/go.sum: read-only file system"), root, &tx);
        let said = b"failed to write `/w/Cargo.lock`\n\nCaused by:\n  Operation not permitted\n";
        let twice = [&said[..], &said[..]].concat();
        assert!(
            listen(std::io::Cursor::new(twice), root.to_path_buf(), tx)
                .join()
                .is_ok()
        );
        let heard: Vec<PathBuf> = rx
            .iter()
            .filter_map(|message| read(&message))
            .map(|refused| refused.path)
            .collect();
        assert_eq!(heard, [root.join("go.sum"), root.join("Cargo.lock")]);
    }
}
