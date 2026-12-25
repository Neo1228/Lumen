//! Applying a `WorkspaceEdit` to disk: planned in memory first (so a bad step changes nothing),
//! then committed step by step. Handles text edits in many files and create / rename / delete of
//! files and folders, all confined to the workspace root.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use super::PositionEncoding;
use super::actions::FileOp;
use super::results::apply_edits;
use crate::editor::{Decoded, Encoding, Eol, decode, encode};

/// Largest file an edit reads.
const MAX_FILE: u64 = 8 * 1024 * 1024;

/// The editor's open buffer: edits to it go to the buffer, not to disk.
#[derive(Clone, Copy, Debug)]
pub struct OpenBuffer<'a> {
    pub path: &'a Path,
    pub text: &'a str,
    /// Unsaved changes: the file cannot be renamed or deleted under them.
    pub dirty: bool,
}

/// One change to make, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Create {
        path: PathBuf,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
    },
    Delete {
        path: PathBuf,
        recursive: bool,
    },
    /// The final content of an edited or created file (after every structural step).
    Write {
        path: PathBuf,
        bytes: Vec<u8>,
        /// The new text with `\n` breaks (what the editor buffer takes).
        text: String,
        /// The file is the open buffer: apply `text` to it, do not write the file.
        buffer: bool,
    },
}

/// A validated list of steps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Files whose content changes.
    pub files: usize,
    /// Text edits in them.
    pub edits: usize,
    /// Files and folders created, renamed or deleted.
    pub operations: usize,
}

struct Doc {
    decoded: Decoded,
    original: String,
    buffer: bool,
    modified: bool,
}

impl Doc {
    fn empty() -> Self {
        Self {
            decoded: Decoded {
                text: String::new(),
                encoding: Encoding::Utf8,
                eol: Eol::Lf,
                mixed: None,
            },
            original: String::new(),
            buffer: false,
            modified: false,
        }
    }
}

struct Planner {
    root: PathBuf,
    encoding: PositionEncoding,
    /// The open buffer: path, text, unsaved changes.
    open: Option<(PathBuf, String, bool)>,
    /// Files read or created so far, with the edits applied to them.
    overlay: HashMap<PathBuf, Doc>,
    /// Renames so far: reads under the new name come from the old one.
    moved: Vec<(PathBuf, PathBuf)>,
    /// Paths (and what lies under them) that a rename or delete took away.
    removed: Vec<PathBuf>,
    steps: Vec<Step>,
    edits: usize,
    operations: usize,
}

/// `path` made absolute, cleaned of `.` and `..`, and checked to lie inside `root` (symlinks in
/// the existing part of the path are resolved first).
pub fn contain(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    let mut clean = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                if !clean.pop() {
                    return Err(format!("{} is outside the workspace", path.display()));
                }
            }
            Component::CurDir => {}
            other => clean.push(other.as_os_str()),
        }
    }
    // Resolve symlinks of the longest existing ancestor, keep the rest as is.
    let mut existing = clean.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(std::ffi::OsString::from) else {
            break;
        };
        tail.push(name);
        if !existing.pop() {
            break;
        }
    }
    let mut real = lumen_core::paths::canonicalize(&existing).unwrap_or(existing);
    for name in tail.into_iter().rev() {
        real.push(name);
    }
    if real.starts_with(root) {
        Ok(real)
    } else {
        Err(format!("{} is outside the workspace", path.display()))
    }
}

impl Planner {
    fn path(&self, path: &Path) -> Result<PathBuf, String> {
        contain(&self.root, path)
    }

    fn open_is_dirty_under(&self, path: &Path) -> bool {
        self.open
            .as_ref()
            .is_some_and(|(open, _, dirty)| *dirty && open.starts_with(path))
    }

    /// Where `path` is on disk right now (before the planned renames happen).
    fn on_disk(&self, path: &Path) -> PathBuf {
        let mut now = path.to_path_buf();
        for (from, to) in self.moved.iter().rev() {
            if let Ok(rest) = now.strip_prefix(to) {
                now = from.join(rest);
            }
        }
        now
    }

    fn exists(&self, path: &Path) -> bool {
        if self.overlay.contains_key(path) {
            return true;
        }
        let renamed_in = self.moved.iter().any(|(_, to)| path.starts_with(to));
        if !renamed_in && self.removed.iter().any(|gone| path.starts_with(gone)) {
            return false;
        }
        self.on_disk(path).exists()
    }

    fn load(&mut self, path: &Path) -> Result<(), String> {
        if self.overlay.contains_key(path) {
            return Ok(());
        }
        if !self.exists(path) {
            return Err(format!("{} does not exist", path.display()));
        }
        let doc = if let Some((_, text, _)) = self.open.as_ref().filter(|(open, _, _)| open == path)
        {
            Doc {
                decoded: Decoded {
                    text: text.clone(),
                    encoding: Encoding::Utf8,
                    eol: Eol::Lf,
                    mixed: None,
                },
                original: text.clone(),
                buffer: true,
                modified: false,
            }
        } else {
            let disk = self.on_disk(path);
            let meta =
                std::fs::metadata(&disk).map_err(|err| format!("{}: {err}", path.display()))?;
            if !meta.is_file() {
                return Err(format!("{} is not a file", path.display()));
            }
            if meta.len() > MAX_FILE {
                return Err(format!("{} is too large to edit", path.display()));
            }
            let bytes = std::fs::read(&disk).map_err(|err| format!("{}: {err}", path.display()))?;
            let decoded = decode(&bytes).map_err(|err| format!("{}: {err}", path.display()))?;
            Doc {
                original: decoded.text.clone(),
                decoded,
                buffer: false,
                modified: false,
            }
        };
        self.overlay.insert(path.to_path_buf(), doc);
        Ok(())
    }

    fn apply(&mut self, op: &FileOp) -> Result<(), String> {
        match op {
            FileOp::Edit { path, edits } => {
                let path = self.path(path)?;
                self.load(&path)?;
                if let Some(doc) = self.overlay.get_mut(&path) {
                    doc.decoded.text = apply_edits(&doc.decoded.text, edits, self.encoding)
                        .map_err(|err| format!("{}: {err}", path.display()))?;
                    doc.modified = true;
                    self.edits += edits.len();
                }
            }
            FileOp::Create {
                path,
                overwrite,
                ignore_if_exists,
            } => {
                let path = self.path(path)?;
                if self.exists(&path) {
                    if *ignore_if_exists && !overwrite {
                        return Ok(());
                    }
                    if !overwrite {
                        return Err(format!("{} already exists", path.display()));
                    }
                }
                self.steps.push(Step::Create { path: path.clone() });
                self.operations += 1;
                let mut doc = Doc::empty();
                doc.modified = true;
                self.overlay.insert(path, doc);
            }
            FileOp::Rename {
                from,
                to,
                overwrite,
                ignore_if_exists,
            } => {
                let (from, to) = (self.path(from)?, self.path(to)?);
                if !self.exists(&from) {
                    return Err(format!("{} does not exist", from.display()));
                }
                // A case-only rename on a case-insensitive disk "finds" the source itself.
                if self.exists(&to) && !same_entry(&from, &to) {
                    if *ignore_if_exists && !overwrite {
                        return Ok(());
                    }
                    if !overwrite {
                        return Err(format!("{} already exists", to.display()));
                    }
                }
                if self.open_is_dirty_under(&from) {
                    return Err(format!("{} has unsaved changes", from.display()));
                }
                self.steps.push(Step::Rename {
                    from: from.clone(),
                    to: to.clone(),
                    overwrite: *overwrite,
                });
                self.operations += 1;
                self.overlay.retain(|key, _| !key.starts_with(&to));
                let keys: Vec<PathBuf> = self
                    .overlay
                    .keys()
                    .filter(|key| key.starts_with(&from))
                    .cloned()
                    .collect();
                for key in keys {
                    if let (Some(mut doc), Ok(rest)) =
                        (self.overlay.remove(&key), key.strip_prefix(&from))
                    {
                        doc.buffer = false;
                        self.overlay.insert(to.join(rest), doc);
                    }
                }
                self.moved.push((from.clone(), to));
                self.removed.push(from);
            }
            FileOp::Delete {
                path,
                recursive,
                ignore_if_not_exists,
            } => {
                let path = self.path(path)?;
                if !self.exists(&path) {
                    return if *ignore_if_not_exists {
                        Ok(())
                    } else {
                        Err(format!("{} does not exist", path.display()))
                    };
                }
                if self.open_is_dirty_under(&path) {
                    return Err(format!("{} has unsaved changes", path.display()));
                }
                let disk = self.on_disk(&path);
                if disk.is_dir() && !recursive {
                    let empty =
                        std::fs::read_dir(&disk).is_ok_and(|mut entries| entries.next().is_none());
                    if !empty {
                        return Err(format!("{} is a folder that is not empty", path.display()));
                    }
                }
                self.steps.push(Step::Delete {
                    path: path.clone(),
                    recursive: *recursive,
                });
                self.operations += 1;
                self.overlay.retain(|key, _| !key.starts_with(&path));
                self.removed.push(path);
            }
        }
        Ok(())
    }
}

/// Whether `to` names the same directory entry as `from`: the same path, or one differing only
/// in letter case where the folder holds no entry spelled like `to` (so removing `to` would
/// remove the source).
fn same_entry(from: &Path, to: &Path) -> bool {
    if from == to {
        return true;
    }
    let (Some(dir), Some(a), Some(b)) = (to.parent(), from.file_name(), to.file_name()) else {
        return false;
    };
    from.parent() == Some(dir)
        && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        && std::fs::read_dir(dir)
            .is_ok_and(|mut entries| !entries.any(|entry| entry.is_ok_and(|e| e.file_name() == b)))
}

/// Check every step of `ops` against the files as they are (and as the earlier steps leave
/// them) and return what to do. Nothing is changed.
pub fn plan(
    ops: &[FileOp],
    root: &Path,
    encoding: PositionEncoding,
    open: Option<OpenBuffer<'_>>,
) -> Result<Plan, String> {
    let root = lumen_core::paths::canonicalize(root).map_err(|err| err.to_string())?;
    let open = open.and_then(|open| {
        contain(&root, open.path)
            .ok()
            .map(|path| (path, open.text.to_owned(), open.dirty))
    });
    let mut planner = Planner {
        root,
        encoding,
        open,
        overlay: HashMap::new(),
        moved: Vec::new(),
        removed: Vec::new(),
        steps: Vec::new(),
        edits: 0,
        operations: 0,
    };
    for op in ops {
        planner.apply(op)?;
    }
    let mut writes: Vec<(PathBuf, Doc)> = planner
        .overlay
        .drain()
        .filter(|(_, doc)| doc.modified && doc.decoded.text != doc.original)
        .collect();
    writes.sort_by(|a, b| a.0.cmp(&b.0));
    let files = writes.len();
    for (path, doc) in writes {
        let bytes = encode(
            &doc.decoded.text,
            doc.decoded.encoding,
            doc.decoded.eol,
            &doc.original,
            doc.decoded.mixed.as_deref(),
        );
        planner.steps.push(Step::Write {
            path,
            bytes,
            text: doc.decoded.text,
            buffer: doc.buffer,
        });
    }
    Ok(Plan {
        steps: planner.steps,
        files,
        edits: planner.edits,
        operations: planner.operations,
    })
}

impl Plan {
    /// Run the steps. Returns what changed on disk as `(path, kind)` (1 created, 2 changed,
    /// 3 deleted) for the server's file watcher. Stops at the first failure.
    pub fn commit(&self) -> Result<Vec<(PathBuf, u8)>, String> {
        let mut changes = Vec::new();
        for step in &self.steps {
            match step {
                Step::Create { path } => {
                    ensure_parent(path)?;
                    lumen_core::fsutil::write_atomic(path, b"")
                        .map_err(|err| format!("{}: {err}", path.display()))?;
                    changes.push((path.clone(), 1));
                }
                Step::Rename {
                    from,
                    to,
                    overwrite,
                } => {
                    ensure_parent(to)?;
                    if *overwrite && to.exists() && !same_entry(from, to) {
                        remove(to, true)?;
                    }
                    std::fs::rename(from, to)
                        .map_err(|err| format!("{} -> {}: {err}", from.display(), to.display()))?;
                    changes.push((from.clone(), 3));
                    changes.push((to.clone(), 1));
                }
                Step::Delete { path, recursive } => {
                    remove(path, *recursive)?;
                    changes.push((path.clone(), 3));
                }
                Step::Write {
                    path,
                    bytes,
                    buffer,
                    ..
                } => {
                    if *buffer {
                        continue;
                    }
                    ensure_parent(path)?;
                    lumen_core::fsutil::write_atomic(path, bytes)
                        .map_err(|err| format!("{}: {err}", path.display()))?;
                    changes.push((path.clone(), 2));
                }
            }
        }
        Ok(changes)
    }

    /// The text the open buffer must take, if the plan edits it.
    pub fn buffer_text(&self) -> Option<&str> {
        self.steps.iter().find_map(|step| match step {
            Step::Write {
                text, buffer: true, ..
            } => Some(text.as_str()),
            _ => None,
        })
    }

    /// Where the open file ends up when the plan renames it (or one of its folders).
    pub fn renamed(&self, path: &Path) -> Option<PathBuf> {
        let mut now = path.to_path_buf();
        let mut moved = false;
        for step in &self.steps {
            if let Step::Rename { from, to, .. } = step
                && let Ok(rest) = now.strip_prefix(from)
            {
                now = to.join(rest);
                moved = true;
            }
        }
        moved.then_some(now)
    }

    /// Whether the plan deletes `path` (or a folder above it).
    pub fn deletes(&self, path: &Path) -> bool {
        let mut now = path.to_path_buf();
        for step in &self.steps {
            match step {
                Step::Rename { from, to, .. } => {
                    if let Ok(rest) = now.strip_prefix(from) {
                        now = to.join(rest);
                    }
                }
                Step::Delete { path: gone, .. } if now.starts_with(gone) => return true,
                _ => {}
            }
        }
        false
    }
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            std::fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))
        }
        _ => Ok(()),
    }
}

fn remove(path: &Path, recursive: bool) -> Result<(), String> {
    let result = if path.is_dir() {
        if recursive {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_dir(path)
        }
    } else {
        std::fs::remove_file(path)
    };
    result.map_err(|err| format!("{}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::results::TextEdit;

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Self {
            let dir = lumen_core::paths::canonicalize(std::env::temp_dir())
                .unwrap_or_default()
                .join(format!("lumen-apply-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert!(std::fs::create_dir_all(&dir).is_ok());
            Self(dir)
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            assert!(std::fs::write(&path, text).is_ok());
            path
        }

        fn read(&self, name: &str) -> Option<String> {
            std::fs::read_to_string(self.0.join(name)).ok()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn replace(line: u32, from: u32, to: u32, text: &str) -> TextEdit {
        TextEdit {
            start: (line, from),
            end: (line, to),
            new_text: text.into(),
        }
    }

    const ENC: PositionEncoding = PositionEncoding::Utf16;

    #[test]
    fn edits_creates_renames_and_deletes_run_in_order_across_files_and_folders() {
        let dir = Dir::new("ops");
        let a = dir.file("a.rs", "let old = 1;\nold();\n");
        let _b = dir.file("sub/b.rs", "old\n");
        let gone = dir.file("gone.txt", "bye");
        let _crlf = dir.file("c.rs", "old\r\nold\r\n");
        let ops = vec![
            FileOp::Edit {
                path: a.clone(),
                edits: vec![replace(0, 4, 7, "new"), replace(1, 0, 3, "new")],
            },
            FileOp::Create {
                path: dir.0.join("made/deep/n.rs"),
                overwrite: false,
                ignore_if_exists: false,
            },
            FileOp::Edit {
                path: dir.0.join("made/deep/n.rs"),
                edits: vec![replace(0, 0, 0, "fn n() {}\n")],
            },
            FileOp::Rename {
                from: dir.0.join("sub"),
                to: dir.0.join("renamed"),
                overwrite: false,
                ignore_if_exists: false,
            },
            FileOp::Edit {
                path: dir.0.join("renamed/b.rs"),
                edits: vec![replace(0, 0, 3, "new")],
            },
            FileOp::Delete {
                path: gone.clone(),
                recursive: false,
                ignore_if_not_exists: false,
            },
            FileOp::Edit {
                path: dir.0.join("c.rs"),
                edits: vec![replace(1, 0, 3, "new")],
            },
        ];
        let plan = plan(&ops, &dir.0, ENC, None).expect("plan");
        assert_eq!((plan.files, plan.edits, plan.operations), (4, 5, 3));
        assert_eq!(
            dir.read("a.rs").as_deref(),
            Some("let old = 1;\nold();\n"),
            "planning changes nothing"
        );
        let changes = plan.commit().expect("commit");
        assert_eq!(dir.read("a.rs").as_deref(), Some("let new = 1;\nnew();\n"));
        assert_eq!(dir.read("made/deep/n.rs").as_deref(), Some("fn n() {}\n"));
        assert_eq!(
            dir.read("renamed/b.rs").as_deref(),
            Some("new\n"),
            "edit through the new folder name"
        );
        assert_eq!(dir.read("sub/b.rs"), None);
        assert_eq!(dir.read("gone.txt"), None);
        assert_eq!(
            dir.read("c.rs").as_deref(),
            Some("old\r\nnew\r\n"),
            "line endings survive"
        );
        assert!(changes.contains(&(gone, 3)));
        assert!(changes.contains(&(a, 2)));
    }

    #[test]
    fn a_bad_step_or_a_path_outside_the_workspace_changes_nothing() {
        let dir = Dir::new("refuse");
        let a = dir.file("a.rs", "x\n");
        let outside =
            std::env::temp_dir().join(format!("lumen-apply-outside-{}.txt", std::process::id()));
        for ops in [
            vec![FileOp::Delete {
                path: outside,
                recursive: false,
                ignore_if_not_exists: true,
            }],
            vec![FileOp::Rename {
                from: a.clone(),
                to: dir.0.join("../escape.rs"),
                overwrite: false,
                ignore_if_exists: false,
            }],
            vec![FileOp::Create {
                path: a.clone(),
                overwrite: false,
                ignore_if_exists: false,
            }],
            vec![FileOp::Edit {
                path: dir.0.join("missing.rs"),
                edits: vec![replace(0, 0, 0, "y")],
            }],
            vec![FileOp::Edit {
                path: a.clone(),
                edits: vec![replace(0, 0, 1, "y"), replace(0, 0, 1, "z")],
            }],
        ] {
            assert!(plan(&ops, &dir.0, ENC, None).is_err(), "{ops:?}");
        }
        // A failing last step means the first one is never committed.
        let ops = vec![
            FileOp::Edit {
                path: a.clone(),
                edits: vec![replace(0, 0, 1, "changed")],
            },
            FileOp::Delete {
                path: dir.0.join("nothing"),
                recursive: false,
                ignore_if_not_exists: false,
            },
        ];
        assert!(plan(&ops, &dir.0, ENC, None).is_err());
        assert_eq!(dir.read("a.rs").as_deref(), Some("x\n"));
        // Options make the same steps harmless.
        let lenient = vec![
            FileOp::Create {
                path: a,
                overwrite: false,
                ignore_if_exists: true,
            },
            FileOp::Delete {
                path: dir.0.join("nothing"),
                recursive: false,
                ignore_if_not_exists: true,
            },
        ];
        let plan = plan(&lenient, &dir.0, ENC, None).expect("plan");
        assert!(plan.steps.is_empty());
    }

    #[test]
    fn the_open_buffer_takes_edits_in_memory_and_refuses_moves_while_it_has_unsaved_changes() {
        let dir = Dir::new("buffer");
        let a = dir.file("a.rs", "disk\n");
        let b = dir.file("b.rs", "other\n");
        let ops = vec![
            FileOp::Edit {
                path: a.clone(),
                edits: vec![replace(0, 0, 6, "memory")],
            },
            FileOp::Edit {
                path: b,
                edits: vec![replace(0, 0, 5, "done")],
            },
        ];
        let open = OpenBuffer {
            path: &a,
            text: "buffer text\n",
            dirty: true,
        };
        let plan = plan(&ops, &dir.0, ENC, Some(open)).expect("plan");
        assert_eq!(
            plan.buffer_text(),
            Some("memory text\n"),
            "edits apply to the buffer's text"
        );
        plan.commit().expect("commit");
        assert_eq!(
            dir.read("a.rs").as_deref(),
            Some("disk\n"),
            "the file under the buffer is untouched"
        );
        assert_eq!(dir.read("b.rs").as_deref(), Some("done\n"));
        let rename = vec![FileOp::Rename {
            from: a.clone(),
            to: dir.0.join("z.rs"),
            overwrite: false,
            ignore_if_exists: false,
        }];
        assert!(plan_for(&rename, &dir, open).is_err());
        let clean = OpenBuffer {
            dirty: false,
            ..open
        };
        let moved = plan_for(&rename, &dir, clean).expect("plan");
        assert_eq!(moved.renamed(&a), Some(dir.0.join("z.rs")));
        assert!(!moved.deletes(&a));
        let delete = vec![FileOp::Delete {
            path: a.clone(),
            recursive: false,
            ignore_if_not_exists: false,
        }];
        assert!(plan_for(&delete, &dir, clean).expect("plan").deletes(&a));
    }

    fn plan_for(ops: &[FileOp], dir: &Dir, open: OpenBuffer<'_>) -> Result<Plan, String> {
        plan(ops, &dir.0, ENC, Some(open))
    }

    #[test]
    fn a_case_only_rename_with_overwrite_keeps_the_file() {
        let dir = Dir::new("case-rename");
        dir.file("Name.rs", "body");
        let ops = vec![FileOp::Rename {
            from: dir.0.join("Name.rs"),
            to: dir.0.join("name.rs"),
            overwrite: true,
            ignore_if_exists: false,
        }];
        plan(&ops, &dir.0, ENC, None)
            .expect("plan")
            .commit()
            .expect("commit");
        assert_eq!(dir.read("name.rs").as_deref(), Some("body"));
    }
}
