//! Copies of unsaved editor text, kept while it is unsaved so that a crash, a forced quit or a
//! power cut does not lose it.
//!
//! Every window writes into its own folder under `unsaved/` and holds a lock there for as long as
//! it runs. A folder whose lock can be taken belonged to a window that is gone: its copies are
//! moved into the folder of the window that found them and offered for restoring. Writing happens
//! on a worker thread, after a short pause in typing and every few seconds of steady typing.

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::hash::{Hash, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lumen_core::fsutil::{ensure_private_dir, write_private};
use lumen_editor::editor::{EditorState, Interrupted, interrupted_save};
use lumen_i18n::{Arg, display_arg, tr, tr_args};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::overlay_dialogs::{ConfirmFocus, ConfirmKind, ConfirmState};
use crate::status::StatusMessage;

/// Folder in the data directory that holds the copies.
pub(crate) const DIR: &str = "unsaved";
const LOCK: &str = ".lock";
/// Name prefix of a copy taken over from a window that is gone.
const FOUND: &str = "found-";
/// Typing pause after which a changed buffer is copied.
const IDLE: Duration = Duration::from_secs(1);
/// Longest a change waits during steady typing.
const AT_LEAST_EVERY: Duration = Duration::from_secs(5);
/// Largest buffer a copy is kept of.
pub(crate) const MAX_COPY_BYTES: usize = 8 * 1024 * 1024;
/// How old a folder without copies must be before it is removed: a window that just made it may
/// not have locked it yet.
const EMPTY_AFTER: Duration = Duration::from_secs(3600);

#[derive(Clone, Serialize, Deserialize)]
struct Copy {
    /// The workspace the buffer's path is relative to.
    root: PathBuf,
    path: String,
    /// Hash of the file the edits started from.
    base: String,
    text: String,
}

/// A copy from a window that is gone, waiting for the user.
struct Found {
    file: PathBuf,
    copy: Copy,
}

enum Work {
    Write(PathBuf, Box<Copy>),
    Remove(PathBuf),
}

struct Worker {
    send: Sender<Work>,
    failed: Receiver<String>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn start() -> Self {
        let (send, work) = channel::<Work>();
        let (report, failed) = channel();
        let thread = std::thread::spawn(move || {
            for item in work {
                let outcome = match item {
                    Work::Write(path, copy) => serde_json::to_vec(&*copy)
                        .map_err(std::io::Error::other)
                        .and_then(|bytes| write_private(&path, bytes)),
                    Work::Remove(path) => match std::fs::remove_file(path) {
                        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
                        _ => Ok(()),
                    },
                };
                if let Err(err) = outcome {
                    let _ = report.send(err.to_string());
                }
            }
        });
        Self {
            send,
            failed,
            thread,
        }
    }
}

/// This window's folder and the lock that says it is alive.
struct Own {
    dir: PathBuf,
    _lock: File,
}

#[derive(Default)]
pub(crate) struct Recovery {
    own: Option<Own>,
    worker: Option<Worker>,
    /// What the dirty buffers looked like at the last tick.
    seen: u64,
    /// First and latest change not copied yet.
    waiting: Option<(Instant, Instant)>,
    /// Buffers with a copy on disk, by copy name, with the hash of the copied text.
    written: BTreeMap<String, u64>,
    /// Buffers too large to copy that the user was told about.
    too_large: Vec<String>,
    /// Copies of windows that are gone.
    found: Vec<Found>,
    /// Accepted copies on their way into the editor.
    restoring: VecDeque<Found>,
    /// The front of `restoring` has been asked to open.
    opening: bool,
    /// The workspace the user was last asked about.
    asked_in: PathBuf,
}

fn hash(value: &impl Hash) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// One stable name per buffer.
fn copy_name(root: &Path, path: &str) -> String {
    let full = root.join(path);
    let name = full
        .file_name()
        .map(|name| name.to_string_lossy().chars().take(60).collect::<String>())
        .unwrap_or_default();
    format!("{:016x}-{name}.json", hash(&full))
}

fn read_copy(file: &Path) -> Option<Copy> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn copies(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect()
}

impl State {
    fn dirty_buffers(&self) -> impl Iterator<Item = &EditorState> {
        let resting = self
            .code
            .tools
            .tabs
            .slots
            .iter()
            .filter_map(|slot| slot.payload.as_ref())
            .filter_map(|payload| payload.editor.as_ref());
        self.code
            .editor
            .iter()
            .chain(resting)
            .filter(|editor| editor.dirty)
    }

    /// This window's folder, made and locked on first use.
    fn own_copies(&mut self) -> std::io::Result<PathBuf> {
        if let Some(own) = &self.code.tools.recovery.own {
            return Ok(own.dir.clone());
        }
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let top = self.host.data_dir.join(DIR);
        ensure_private_dir(&top)?;
        let dir = top.join(format!(
            "{}-{}-{}",
            std::process::id(),
            lumen_core::timeutil::now_secs(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        ensure_private_dir(&dir)?;
        let lock = lumen_common::fslock::lock_file(&dir.join(LOCK), Duration::ZERO)?;
        self.code.tools.recovery.own = Some(Own {
            dir: dir.clone(),
            _lock: lock,
        });
        Ok(dir)
    }

    fn send_copy_work(&mut self, work: Work) {
        let worker = self
            .code
            .tools
            .recovery
            .worker
            .get_or_insert_with(Worker::start);
        // The worker only stops when this end is dropped.
        let _ = worker.send.send(work);
    }

    fn report_copy_failure(&mut self, err: &str) {
        self.status = StatusMessage::error(tr_args(
            "editor_files.recovery.copy_failed",
            &[("err", Arg::Str(&display_arg(&err)))],
        ));
    }

    /// Why a copy could not be written, if one could not.
    pub(crate) fn copy_failure(&mut self) -> Option<String> {
        let worker = self.code.tools.recovery.worker.as_ref()?;
        worker.failed.try_iter().last()
    }

    /// Whether a change still has to reach the disk or the editor.
    pub(crate) fn recovery_pending(&self) -> bool {
        let recovery = &self.code.tools.recovery;
        recovery.waiting.is_some() || !recovery.restoring.is_empty()
    }

    /// Notice changes, copy rested ones, drop the copies of saved buffers.
    pub(crate) fn recovery_tick(&mut self) -> bool {
        let mut changed = self.restore_step();
        if let Some(err) = self.copy_failure() {
            self.report_copy_failure(&err);
            changed = true;
        }
        let recovery = &self.code.tools.recovery;
        if !recovery.found.is_empty() && recovery.asked_in != self.ws.cwd {
            changed |= self.ask_about_found(false);
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.code.tools.text_rev.hash(&mut hasher);
        for editor in self.dirty_buffers() {
            (&editor.path, editor.text.len()).hash(&mut hasher);
        }
        let now = self.store.clock.now();
        let seen = hasher.finish();
        if seen != self.code.tools.recovery.seen {
            self.code.tools.recovery.seen = seen;
            self.drop_saved_copies();
            let waiting = &mut self.code.tools.recovery.waiting;
            *waiting = Some((waiting.map_or(now, |(first, _)| first), now));
        }
        if let Some((first, last)) = self.code.tools.recovery.waiting
            && (now.saturating_duration_since(last) >= IDLE
                || now.saturating_duration_since(first) >= AT_LEAST_EVERY)
        {
            self.code.tools.recovery.waiting = None;
            changed |= self.copy_dirty_buffers();
        }
        changed
    }

    /// Remove the copies of buffers that were saved, discarded or closed.
    fn drop_saved_copies(&mut self) {
        let Some(dir) = self
            .code
            .tools
            .recovery
            .own
            .as_ref()
            .map(|own| own.dir.clone())
        else {
            return;
        };
        let dirty: Vec<String> = self
            .dirty_buffers()
            .map(|editor| copy_name(&self.ws.cwd, &editor.path))
            .collect();
        let gone: Vec<String> = self
            .code
            .tools
            .recovery
            .written
            .keys()
            .filter(|name| !dirty.contains(name))
            .cloned()
            .collect();
        for name in gone {
            self.code.tools.recovery.written.remove(&name);
            self.send_copy_work(Work::Remove(dir.join(name)));
        }
    }

    /// Hand the worker every dirty buffer whose text has not been copied.
    fn copy_dirty_buffers(&mut self) -> bool {
        let mut work = Vec::new();
        let mut large = Vec::new();
        for editor in self.dirty_buffers() {
            if editor.text.len() > MAX_COPY_BYTES {
                large.push((editor.path.clone(), copy_name(&self.ws.cwd, &editor.path)));
                continue;
            }
            let name = copy_name(&self.ws.cwd, &editor.path);
            let text = hash(&editor.text);
            if self.code.tools.recovery.written.get(&name) != Some(&text) {
                let copy = Copy {
                    root: self.ws.cwd.clone(),
                    path: editor.path.clone(),
                    base: editor.original_hash.clone(),
                    text: editor.text.clone(),
                };
                work.push((name, text, Box::new(copy)));
            }
        }
        let mut changed = false;
        for (path, name) in large {
            // A copy from when it was smaller is no longer its unsaved text.
            if let Some(dir) = self
                .code
                .tools
                .recovery
                .own
                .as_ref()
                .map(|own| own.dir.clone())
            {
                self.code.tools.recovery.written.remove(&name);
                self.send_copy_work(Work::Remove(dir.join(name)));
            }
            if !self.code.tools.recovery.too_large.contains(&path) {
                self.status = StatusMessage::error(tr_args(
                    "editor_files.recovery.too_large",
                    &[
                        ("path", Arg::Str(&display_arg(&path))),
                        ("limit", Arg::Usize(MAX_COPY_BYTES / (1024 * 1024))),
                    ],
                ));
                self.code.tools.recovery.too_large.push(path);
                changed = true;
            }
        }
        if work.is_empty() {
            return changed;
        }
        match self.own_copies() {
            Ok(dir) => {
                for (name, text, copy) in work {
                    self.send_copy_work(Work::Write(dir.join(&name), copy));
                    self.code.tools.recovery.written.insert(name, text);
                }
                changed
            }
            Err(err) => {
                self.report_copy_failure(&err.to_string());
                true
            }
        }
    }

    /// Wait for the worker to finish what it was given; why something could not be written.
    fn settle_copies(&mut self) -> Option<String> {
        let worker = self.code.tools.recovery.worker.take()?;
        drop(worker.send);
        let _ = worker.thread.join();
        worker.failed.try_iter().last()
    }

    /// Copy what is unsaved now and wait for it; why that failed, if it did.
    pub(crate) fn write_copies_now(&mut self) -> Option<String> {
        self.code.tools.recovery.waiting = None;
        // A failed write must be tried again.
        self.code.tools.recovery.written.clear();
        let dir_failed = self.dirty_buffers().next().is_some() && {
            self.copy_dirty_buffers();
            self.code.tools.recovery.own.is_none()
        };
        let failed = self.settle_copies();
        failed.or_else(|| dir_failed.then(|| self.status.to_string()))
    }

    /// On drop: keep what is unsaved unless the user discarded it, and tidy up.
    pub(crate) fn close_recovery(&mut self, discarded: bool) {
        if discarded {
            if let Some(own) = &self.code.tools.recovery.own {
                let dir = own.dir.clone();
                for name in std::mem::take(&mut self.code.tools.recovery.written).into_keys() {
                    self.send_copy_work(Work::Remove(dir.join(name)));
                }
            }
            let _ = self.settle_copies();
        } else if let Some(err) = self.write_copies_now() {
            eprintln!("lumen: could not keep a copy of unsaved text: {err}");
        }
        if let Some(own) = self.code.tools.recovery.own.take()
            && copies(&own.dir).is_empty()
        {
            let Own { dir, _lock: lock } = own;
            drop(lock);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// At launch: take over the copies of windows that are gone and ask about them.
    pub(crate) fn offer_recovery(&mut self) {
        let top = self.host.data_dir.join(DIR);
        let Ok(entries) = std::fs::read_dir(&top) else {
            return;
        };
        let mine = self
            .code
            .tools
            .recovery
            .own
            .as_ref()
            .map(|own| own.dir.clone());
        for dir in entries.flatten().map(|entry| entry.path()) {
            if !dir.is_dir() || mine.as_ref() == Some(&dir) {
                continue;
            }
            // A lock that is held belongs to a running window.
            let Ok(lock) = lumen_common::fslock::lock_file(&dir.join(LOCK), Duration::ZERO) else {
                continue;
            };
            // A save that was cut off: its old text is offered as a copy of this window.
            if let Some(cut_off) = interrupted_save(&dir) {
                if let Some(cut_off) = cut_off
                    && !self.adopt_interrupted(&dir, cut_off)
                {
                    continue;
                }
                drop(lock);
                let _ = std::fs::remove_dir_all(&dir);
                continue;
            }
            let left = copies(&dir);
            let old = dir
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|time| time.elapsed().is_ok_and(|age| age >= EMPTY_AFTER));
            if left.is_empty() && !old {
                continue;
            }
            if !left.is_empty() {
                let Ok(own) = self.own_copies() else {
                    return;
                };
                let from = dir.file_name().unwrap_or_default().to_string_lossy();
                let moved = left.iter().all(|file| {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    let name = name.strip_prefix(FOUND).unwrap_or(&name);
                    std::fs::rename(file, own.join(format!("{FOUND}{from}-{name}"))).is_ok()
                });
                if !moved {
                    continue;
                }
            }
            drop(lock);
            let _ = std::fs::remove_dir_all(&dir);
        }
        if let Some(own) = &self.code.tools.recovery.own {
            self.code.tools.recovery.found = copies(&own.dir)
                .into_iter()
                .filter(|file| {
                    file.file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with(FOUND))
                })
                .filter_map(|file| read_copy(&file).map(|copy| Found { file, copy }))
                .collect();
        }
        self.ask_about_found(true);
    }

    /// Turn the old text of an interrupted save into a found copy; false when it could not.
    fn adopt_interrupted(&mut self, dir: &Path, cut_off: Interrupted) -> bool {
        let Ok(own) = self.own_copies() else {
            return false;
        };
        let from = dir.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{FOUND}{from}-{}", copy_name(&cut_off.root, &cut_off.path));
        let copy = Copy {
            root: cut_off.root,
            path: cut_off.path,
            base: cut_off.disk_hash,
            text: cut_off.old_text,
        };
        serde_json::to_vec(&copy)
            .map_err(std::io::Error::other)
            .and_then(|bytes| write_private(&own.join(name), bytes))
            .is_ok()
    }

    /// Ask about the found copies: all of them at launch, later those of the open workspace.
    fn ask_about_found(&mut self, at_launch: bool) -> bool {
        if self.confirm_state().is_some() {
            return false;
        }
        self.code.tools.recovery.asked_in.clone_from(&self.ws.cwd);
        let names: Vec<String> = self
            .code
            .tools
            .recovery
            .found
            .iter()
            .filter(|found| at_launch || found.copy.root == self.ws.cwd)
            .map(|found| found.copy.root.join(&found.copy.path).display().to_string())
            .collect();
        if names.is_empty() {
            return false;
        }
        let names = display_arg(&names.join(", "));
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RestoreUnsaved,
            title: tr("editor_files.recovery.title"),
            body: tr_args("editor_files.recovery.body", &[("files", Arg::Str(&names))]),
            confirm_label: tr("editor_files.recovery.restore"),
            destructive: false,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Confirm,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
        true
    }

    /// Restore dialog: put the copies of the open workspace back into the editor, switching to
    /// their workspace first when the open one has none.
    pub(crate) fn restore_unsaved(&mut self) {
        let found = &self.code.tools.recovery.found;
        if !found.iter().any(|found| found.copy.root == self.ws.cwd)
            && let Some(root) = found.first().map(|found| found.copy.root.clone())
        {
            if self.guard_switch_unsaved(&root) {
                return;
            }
            self.set_workspace(&root);
        }
        let cwd = self.ws.cwd.clone();
        let (here, elsewhere) = std::mem::take(&mut self.code.tools.recovery.found)
            .into_iter()
            .partition::<Vec<_>, _>(|found| found.copy.root == cwd);
        self.code.tools.recovery.found = elsewhere;
        self.code.tools.recovery.restoring.extend(here);
        self.code.tools.recovery.asked_in = cwd;
    }

    /// Restore dialog: delete the copies.
    pub(crate) fn discard_recovered(&mut self) {
        self.confirm_cancel();
        for found in std::mem::take(&mut self.code.tools.recovery.found) {
            let _ = std::fs::remove_file(found.file);
        }
    }

    /// Open the next accepted copy's file, then put its text into the editor.
    fn restore_step(&mut self) -> bool {
        let Some(path) = self
            .code
            .tools
            .recovery
            .restoring
            .front()
            .map(|found| found.copy.path.clone())
        else {
            return false;
        };
        if !self.code.tools.recovery.opening {
            self.code.tools.recovery.opening = true;
            self.open_file(&path);
            return true;
        }
        let shown = self
            .preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == path);
        if !shown && self.files.tree.pending_open > 0 {
            return false;
        }
        if shown {
            self.enter_edit_mode();
        }
        self.code.tools.recovery.opening = false;
        let Some(found) = self.code.tools.recovery.restoring.pop_front() else {
            return false;
        };
        let Some(editor) = self
            .code
            .editor
            .as_mut()
            // Unsaved text already there (typed, or another window's copy of this file) wins; this
            // copy stays for the next launch.
            .filter(|editor| shown && editor.path == path)
            .filter(|editor| !editor.dirty || editor.text == found.copy.text)
        else {
            // The file is gone or cannot be edited: the copy stays where it is.
            self.status = StatusMessage::error(tr_args(
                "editor_files.recovery.kept",
                &[("path", Arg::Str(&display_arg(&found.file.display())))],
            ));
            return true;
        };
        editor.text = found.copy.text;
        editor.cursor = 0;
        editor.anchor = None;
        editor.dirty = editor.text != editor.original_text;
        // The file changed since the edits began: saving has to ask.
        editor.conflict = editor.original_hash != found.copy.base;
        self.code.tools.text_rev = self.code.tools.text_rev.wrapping_add(1);
        // The text is in this window's own copy before the found one goes.
        if self.write_copies_now().is_none() {
            let _ = std::fs::remove_file(found.file);
        }
        true
    }
}
