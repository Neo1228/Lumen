//! What Claude Code's own tools write, so a turn can be reviewed and undone like any other.
//!
//! A file tool names its file: it is read right before the call may run and again once the call
//! is over. A command can write anything, so the folders are compared around it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::native::{WorkspaceSnapshot, capture_workspace, diff_workspace, line_counts};
use crate::types::{ChatRequest, FileChange, FileContent};

/// The tools whose calls are recorded, as a hook matcher.
pub(super) const RECORDED_TOOLS: &str = "Write|Edit|MultiEdit|NotebookEdit|Bash|PowerShell|Monitor";
/// Largest file kept for undo (the checkpoint store's per-object cap).
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// One side of a file: its content, and what tells two unread contents apart.
struct Seen {
    content: FileContent,
    stamp: Option<(u64, Option<SystemTime>)>,
}

impl Seen {
    fn of(path: &Path) -> Self {
        let meta = std::fs::metadata(path);
        let stamp = meta.as_ref().ok().map(|m| (m.len(), m.modified().ok()));
        let content = match meta {
            Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES => {
                std::fs::read(path).map_or(FileContent::Unknown, FileContent::Bytes)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => FileContent::Absent,
            _ => FileContent::Unknown,
        };
        Self { content, stamp }
    }
}

enum Before {
    File {
        full: PathBuf,
        /// The path a change is reported under.
        shown: String,
        seen: Seen,
    },
    /// Every folder of the turn; all but the first report absolute paths.
    Folders(Vec<(PathBuf, WorkspaceSnapshot)>),
}

/// Names one call of the CLI: its id when the message has one, and the tool with its input.
pub(super) struct CallKey {
    id: Option<String>,
    signature: String,
}

impl CallKey {
    pub(super) fn new(tool: &str, id: Option<&str>, input: &Value) -> Self {
        Self {
            id: id.filter(|id| !id.is_empty()).map(str::to_string),
            signature: format!("{tool} {input}"),
        }
    }

    fn matches(&self, other: &Self) -> bool {
        match (&self.id, &other.id) {
            (Some(a), Some(b)) => a == b,
            _ => self.signature == other.signature,
        }
    }
}

/// The calls that may be writing right now.
#[derive(Default)]
pub(super) struct Changes {
    pending: Vec<(CallKey, Before)>,
}

impl Changes {
    /// Remember what `tool` may change. Called again for the same call, it starts over: the
    /// user may have edited the file while deciding.
    pub(super) fn before(
        &mut self,
        request: &ChatRequest,
        key: CallKey,
        tool: &str,
        input: &Value,
    ) {
        self.forget(&key);
        let before = match tool {
            "Bash" | "PowerShell" | "Monitor" => Before::Folders(
                std::iter::once(&request.cwd)
                    .chain(&request.extra_roots)
                    .map(|root| (root.clone(), capture_workspace(root)))
                    .collect(),
            ),
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
                let Some(path) = input
                    .get("file_path")
                    .or_else(|| input.get("notebook_path"))
                    .and_then(Value::as_str)
                else {
                    return;
                };
                let full = request.cwd.join(path);
                let Some(shown) = shown_path(request, &full) else {
                    return;
                };
                let seen = Seen::of(&full);
                Before::File { full, shown, seen }
            }
            _ => return,
        };
        self.pending.push((key, before));
    }

    /// The call will not run.
    pub(super) fn forget(&mut self, key: &CallKey) {
        if let Some(at) = self
            .pending
            .iter()
            .position(|(known, _)| known.matches(key))
        {
            self.pending.remove(at);
        }
    }

    /// The call is over: what it changed.
    pub(super) fn after(&mut self, key: &CallKey) -> Vec<FileChange> {
        let Some(at) = self
            .pending
            .iter()
            .position(|(known, _)| known.matches(key))
        else {
            return Vec::new();
        };
        changed(self.pending.remove(at).1)
    }

    /// Calls the CLI never reported the end of: a cancelled or crashed turn.
    pub(super) fn flush(&mut self) -> Vec<FileChange> {
        self.pending
            .drain(..)
            .flat_map(|(_, before)| changed(before))
            .collect()
    }
}

/// The path a change of `full` is reported under: relative to the working directory, absolute in
/// another repository of the task, `None` outside all of them.
fn shown_path(request: &ChatRequest, full: &Path) -> Option<String> {
    let real = |path: &Path| {
        // The file may not exist yet: resolve its deepest existing folder.
        let mut tail = Vec::new();
        let mut probe = path.to_path_buf();
        loop {
            if let Ok(mut real) = lumen_common::paths::canonicalize(&probe) {
                real.extend(tail.iter().rev());
                return Some(real);
            }
            tail.push(probe.file_name()?.to_os_string());
            if !probe.pop() {
                return None;
            }
        }
    };
    let full = real(full)?;
    let relative = |root: &Path| Some(full.strip_prefix(real(root)?).ok()?.to_path_buf());
    if let Some(inside) = relative(&request.cwd) {
        return Some(inside.to_string_lossy().replace('\\', "/"));
    }
    request
        .extra_roots
        .iter()
        .find_map(|root| Some(root.join(relative(root)?).to_string_lossy().into_owned()))
}

fn changed(before: Before) -> Vec<FileChange> {
    match before {
        Before::File { full, shown, seen } => {
            let now = Seen::of(&full);
            let same = seen.content == now.content
                && (seen.content != FileContent::Unknown || seen.stamp == now.stamp);
            if same {
                return Vec::new();
            }
            let unread = |content: &FileContent| *content == FileContent::Unknown;
            let (added, removed) = if unread(&seen.content) || unread(&now.content) {
                (0, 0)
            } else {
                line_counts(
                    seen.content.bytes().unwrap_or_default(),
                    now.content.bytes(),
                )
            };
            vec![FileChange {
                path: shown,
                before: seen.content,
                after: now.content,
                added,
                removed,
                executable: false,
            }]
        }
        Before::Folders(folders) => folders
            .into_iter()
            .enumerate()
            .flat_map(|(index, (root, snapshot))| {
                let mut changes = diff_workspace(&snapshot, &capture_workspace(&root));
                if index > 0 {
                    for change in &mut changes {
                        change.path = root.join(&change.path).to_string_lossy().into_owned();
                    }
                }
                changes
            })
            .collect(),
    }
}
