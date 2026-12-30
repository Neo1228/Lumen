//! The "Add a project" dialog: open a folder that is already on disk, clone a repository from
//! a URL (a `git clone --progress` child on a worker, with its phase and percentage, cancellable)
//! or create a new Git repository. Every failure ends in a message the dialog shows under the
//! fields; nothing is created outside the chosen parent folder.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::TextField;
use lumen_input::KeyInput;

use super::create::FieldView;
use super::dialog::{NavOverlay, edit_field, field};
use crate::State;
use crate::status::StatusMessage;

/// The page of the dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddRepoStep {
    /// The three ways to add a project.
    #[default]
    Start,
    /// A folder that exists already.
    Open,
    /// `git clone` from a URL.
    Clone,
    /// A new folder with `git init`.
    Create,
}

/// A field of the dialog (which fields show depends on the step).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddRepoField {
    #[default]
    Path,
    Url,
    Parent,
    Name,
}

impl AddRepoStep {
    fn fields(self) -> &'static [AddRepoField] {
        match self {
            Self::Start => &[],
            Self::Open => &[AddRepoField::Path],
            Self::Clone => &[AddRepoField::Url, AddRepoField::Parent],
            Self::Create => &[AddRepoField::Name, AddRepoField::Parent],
        }
    }
}

/// Rows of the start page, in order.
pub const ADD_REPO_ACTIONS: [AddRepoStep; 3] =
    [AddRepoStep::Open, AddRepoStep::Clone, AddRepoStep::Create];

/// What the dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddRepoView {
    pub step: AddRepoStep,
    pub focus: AddRepoField,
    pub path: FieldView,
    pub url: FieldView,
    pub parent: FieldView,
    pub name: FieldView,
    /// Highlighted row of the start page.
    pub cursor: usize,
    pub error: Option<String>,
    /// A clone is running.
    pub busy: bool,
    /// Git's phase (`Receiving objects`) and its percentage while cloning.
    pub phase: String,
    pub percent: u8,
    /// Where the clone or the new project will land, once the fields allow one.
    pub target: Option<String>,
    /// Projects already added.
    pub projects: usize,
    /// Host choices: the local computer first, then each saved remote host (`Settings > Remote
    /// hosts`) as `(label, address)`.
    pub hosts: Vec<(String, String)>,
    /// Chosen host: `0` is this computer, `n` is saved remote host `n - 1`.
    pub host: usize,
    /// The host menu is open.
    pub host_open: bool,
}

struct CloneRun {
    job: Job<Result<PathBuf, String>>,
    progress: Arc<Mutex<(String, u8)>>,
    cancel: Arc<AtomicBool>,
}

pub(crate) struct AddRepoState {
    step: AddRepoStep,
    focus: AddRepoField,
    pub(crate) path: TextField,
    pub(crate) url: TextField,
    pub(crate) parent: TextField,
    pub(crate) name: TextField,
    cursor: usize,
    host: usize,
    host_open: bool,
    error: Option<String>,
    run: Option<CloneRun>,
    /// A native folder chooser that is open and the field its answer fills.
    picker: Option<(AddRepoField, Receiver<Option<PathBuf>>)>,
    /// The chooser came from `File > Open Folder…`: its answer opens without a second press.
    open_on_pick: bool,
    /// The chooser was opened by first-run setup: its answer fills that step's folder field.
    pick_for_onboarding: bool,
}

impl AddRepoState {
    /// Scenes: a fixed parent folder, so renders do not depend on the machine.
    pub(super) fn set_scene_parent(&mut self, parent: &str) {
        self.parent = field(parent);
    }
}

impl Default for AddRepoState {
    fn default() -> Self {
        Self {
            step: AddRepoStep::Start,
            focus: AddRepoField::Path,
            path: field(""),
            url: field(""),
            parent: field(""),
            name: field(""),
            cursor: 0,
            host: 0,
            host_open: false,
            error: None,
            run: None,
            picker: None,
            open_on_pick: false,
            pick_for_onboarding: false,
        }
    }
}

impl std::fmt::Debug for AddRepoState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddRepoState")
            .field("step", &self.step)
            .field("cloning", &self.run.is_some())
            .finish_non_exhaustive()
    }
}

/// The folder name a clone of `url` gets: the last path segment without `.git`.
#[must_use]
pub fn repo_name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let tail = trimmed
        .rsplit(['/', ':', '\\'])
        .find(|part| !part.is_empty())?;
    let name = tail.strip_suffix(".git").unwrap_or(tail);
    let name = name.trim();
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_owned())
}

/// Whether `url` looks like something `git clone` takes: a scheme URL, an scp-like `host:path`
/// or an absolute / home-relative path.
#[must_use]
pub fn looks_like_git_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
        return false;
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        return matches!(scheme, "http" | "https" | "ssh" | "git" | "file") && !rest.is_empty();
    }
    if url.starts_with('/') || url.starts_with("~/") || url.starts_with("./") {
        return true;
    }
    // `git@github.com:owner/repo.git`
    url.split_once(':')
        .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty() && !host.contains('/'))
}

/// `Receiving objects:  45% (45/100), 1.2 MiB | 2 MiB/s` -> (`Receiving objects`, 45).
#[must_use]
pub fn parse_clone_progress(line: &str) -> Option<(String, u8)> {
    let line = line.trim().strip_prefix("remote:").unwrap_or(line).trim();
    let (phase, rest) = line.split_once(':')?;
    let percent: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if percent.is_empty() || !rest.trim_start()[percent.len()..].starts_with('%') {
        return None;
    }
    Some((
        phase.trim().to_owned(),
        percent.parse::<u8>().ok()?.min(100),
    ))
}

/// A catalog message by a computed id (the id-literal lint only reads literal ids).
fn catalog_text(id: &str) -> String {
    lumen_i18n::tr(id)
}

/// The message for a failed `git clone`, from the last lines git printed.
fn clone_error(tail: &[String]) -> String {
    let text = tail.join("\n").to_lowercase();
    let id = if text.contains("authentication failed")
        || text.contains("could not read username")
        || text.contains("permission denied")
        || text.contains("terminal prompts disabled")
    {
        "addrepo.err.auth"
    } else if text.contains("not found") || text.contains("does not appear to be a git repository")
    {
        "addrepo.err.not_found"
    } else if text.contains("could not resolve host")
        || text.contains("unable to access")
        || text.contains("connection timed out")
        || text.contains("network is unreachable")
    {
        "addrepo.err.network"
    } else if text.contains("already exists and is not an empty") {
        "addrepo.err.exists"
    } else {
        return tail
            .iter()
            .rev()
            .find(|line| !line.trim().is_empty())
            .map_or_else(
                || lumen_i18n::tr("addrepo.err.failed"),
                |line| line.trim().trim_start_matches("fatal: ").to_owned(),
            );
    };
    catalog_text(id)
}

/// A clone that runs this long is stopped; a hung remote must not hold the worker forever.
const CLONE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Progress lines waiting for the clone worker. A full queue holds the reader, and with it git's
/// stderr pipe: a chatty remote cannot fill memory, and no line is lost.
const PROGRESS_QUEUE: usize = 64;
/// Longest stderr line kept; the rest of a longer one is dropped.
const MAX_PROGRESS_LINE: usize = 4096;

/// Read git's stderr on a thread of its own. Git rewrites its progress line with `\r`: split on
/// both separators. Drop the receiver before joining, or a full queue never lets the thread end.
fn progress_reader(mut stderr: impl Read + Send + 'static) -> (Receiver<String>, JoinHandle<()>) {
    let (sender, receiver) = mpsc::sync_channel::<String>(PROGRESS_QUEUE);
    let reader = std::thread::spawn(lumen_i18n::inherit(move || {
        let mut chunk = [0u8; 2048];
        let mut line = Vec::new();
        while let Ok(count) = stderr.read(&mut chunk) {
            if count == 0 {
                break;
            }
            for byte in &chunk[..count] {
                if *byte == b'\r' || *byte == b'\n' {
                    if !line.is_empty() {
                        if sender
                            .send(String::from_utf8_lossy(&line).into_owned())
                            .is_err()
                        {
                            return;
                        }
                        line.clear();
                    }
                } else if line.len() < MAX_PROGRESS_LINE {
                    line.push(*byte);
                }
            }
        }
        if !line.is_empty() {
            let _ = sender.send(String::from_utf8_lossy(&line).into_owned());
        }
    }));
    (receiver, reader)
}

/// Worker half of a clone: run `git clone --progress`, publish phase and percentage, stop when
/// `cancel` is set (removing what the clone created).
fn clone_worker(
    url: &str,
    dest: &Path,
    progress: &Mutex<(String, u8)>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let existed = dest.exists();
    let mut command = lumen_common::proc::git_command();
    command
        .args(["clone", "--progress", "--"])
        .arg(url)
        .arg(dest)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // Own process group: cancelling must also stop `git-remote-https` or `ssh`, which would
    // otherwise keep the stderr pipe open and block the reader join below.
    let mut child = lumen_common::proc::spawn_group(&mut command).map_err(|error| {
        lumen_i18n::tr_with("korean.msg.could_not_run_git_2", &[("error", &error)])
    })?;
    let started = std::time::Instant::now();
    let Some(stderr) = child.stderr.take() else {
        return Err(lumen_i18n::tr("addrepo.err.failed"));
    };
    let (receiver, reader) = progress_reader(stderr);
    let mut tail: Vec<String> = Vec::new();
    let status = loop {
        let timed_out = started.elapsed() >= CLONE_TIMEOUT;
        if cancel.load(Ordering::Relaxed) || timed_out {
            lumen_common::proc::kill_tree(&mut child);
            let _ = child.wait();
            drop(receiver);
            let _ = reader.join();
            if !existed {
                let _ = std::fs::remove_dir_all(dest);
            }
            return Err(lumen_i18n::tr(if timed_out {
                "addrepo.err.failed"
            } else {
                "addrepo.err.cancelled"
            }));
        }
        match receiver.recv_timeout(Duration::from_millis(80)) {
            Ok(line) => {
                if let Some(found) = parse_clone_progress(&line) {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = found;
                    }
                } else {
                    tail.push(line);
                    if tail.len() > 6 {
                        tail.remove(0);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                break child.wait().map_err(|error| error.to_string())?;
            }
        }
    };
    let _ = reader.join();
    if status.success() {
        Ok(lumen_common::paths::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf()))
    } else {
        if !existed {
            let _ = std::fs::remove_dir_all(dest);
        }
        Err(clone_error(&tail))
    }
}

/// `~` and `~/x` expanded against the home directory.
fn expand_home(text: &str) -> PathBuf {
    let text = text.trim();
    let home = lumen_core::proc::home_dir();
    match (text, home) {
        ("~", Some(home)) => home,
        (text, Some(home)) if text.starts_with("~/") => home.join(&text[2..]),
        (text, _) => PathBuf::from(text),
    }
}

/// A folder name that stays inside the parent: no separators, no dot-only names.
fn valid_folder_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.starts_with('-')
}

impl State {
    /// Open the dialog on its start page.
    pub fn open_add_repo(&mut self) {
        let mut add = AddRepoState::default();
        let parent = self
            .ws
            .nav
            .list
            .repos
            .first()
            .and_then(|repo| repo.root.parent())
            .map(Path::to_path_buf)
            .or_else(|| self.ws.cwd.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.ws.cwd.clone());
        add.parent = field(&parent.to_string_lossy());
        add.path = field(&self.ws.cwd.to_string_lossy());
        self.ws.nav.add_repo = add;
        self.ws.nav.overlay = NavOverlay::AddRepo;
    }

    /// Open the dialog on its Open page with `path` filled in (a folder dropped on the sidebar).
    pub fn open_add_repo_with_path(&mut self, path: &Path) {
        self.open_add_repo();
        let add = &mut self.ws.nav.add_repo;
        add.step = AddRepoStep::Open;
        add.focus = AddRepoField::Path;
        add.path = field(&path.to_string_lossy());
        add.error = None;
    }

    /// `File > Open Folder…`: the add-project dialog on its Open page with the system folder
    /// chooser already up. Without a chooser the path field takes the folder.
    pub fn open_folder_dialog(&mut self) {
        self.open_add_repo_with_path(&self.ws.cwd.clone());
        self.add_repo_browse(AddRepoField::Path);
        self.ws.nav.add_repo.open_on_pick = self.ws.nav.add_repo.picker.is_some();
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn add_repo_view(&self) -> Option<AddRepoView> {
        if self.ws.nav.overlay != NavOverlay::AddRepo {
            return None;
        }
        let add = &self.ws.nav.add_repo;
        let (phase, percent) = add
            .run
            .as_ref()
            .and_then(|run| run.progress.lock().ok().map(|slot| slot.clone()))
            .unwrap_or_default();
        let target = match add.step {
            AddRepoStep::Clone => repo_name_from_url(add.url.text())
                .map(|name| expand_home(add.parent.text()).join(name)),
            AddRepoStep::Create => Some(&add.name)
                .map(|name| name.text())
                .filter(|name| valid_folder_name(name))
                .map(|name| expand_home(add.parent.text()).join(name.trim())),
            _ => None,
        };
        Some(AddRepoView {
            step: add.step,
            focus: add.focus,
            path: FieldView::of(&add.path),
            url: FieldView::of(&add.url),
            parent: FieldView::of(&add.parent),
            name: FieldView::of(&add.name),
            cursor: add.cursor,
            error: add.error.clone(),
            busy: add.run.is_some(),
            phase,
            percent,
            target: target.map(|path| path.to_string_lossy().into_owned()),
            projects: self.ws.recent_workspaces.len(),
            hosts: std::iter::once((
                lumen_i18n::tr(if cfg!(target_os = "macos") {
                    "addrepo.host_local_mac"
                } else {
                    "addrepo.host_local"
                }),
                String::new(),
            ))
            .chain(
                self.remote_hosts()
                    .iter()
                    .map(|host| (host.label.clone(), host.host.clone())),
            )
            .collect(),
            host: add.host.min(self.remote_hosts().len()),
            host_open: add.host_open,
        })
    }

    pub fn add_repo_go(&mut self, step: AddRepoStep) {
        let add = &mut self.ws.nav.add_repo;
        if add.run.is_some() {
            return;
        }
        add.step = step;
        add.error = None;
        add.focus = step.fields().first().copied().unwrap_or_default();
    }

    /// Open or close the host menu of the start page.
    pub fn add_repo_toggle_host_menu(&mut self) {
        let add = &mut self.ws.nav.add_repo;
        if add.run.is_none() && add.step == AddRepoStep::Start {
            add.host_open = !add.host_open;
        }
    }

    /// Choose where the project lives: `0` is this computer, `n` saved remote host `n - 1`.
    pub fn add_repo_select_host(&mut self, host: usize) {
        let count = self.remote_hosts().len();
        let add = &mut self.ws.nav.add_repo;
        add.host = host.min(count);
        add.host_open = false;
        add.error = None;
    }

    /// A start-page row: this computer goes to the page; a remote host has only `Open a folder`,
    /// which connects it and shows its workspaces in `Settings > Remote hosts`.
    pub fn add_repo_choose(&mut self, step: AddRepoStep) {
        let host = self.ws.nav.add_repo.host;
        if host == 0 || self.remote_hosts().get(host - 1).is_none() {
            self.add_repo_go(step);
            return;
        }
        if step != AddRepoStep::Open {
            return;
        }
        let index = host - 1;
        if !self.remote_session(index).is_some_and(|s| s.connected()) {
            self.settings_remote_connect(index);
        }
        self.close_nav_overlay();
        self.show_settings_pane(crate::SettingsPane::Remote);
    }

    /// Back arrow: to the start page, or cancel a running clone.
    pub fn add_repo_back(&mut self) {
        if self.ws.nav.add_repo.run.is_some() {
            self.add_repo_cancel();
        } else if self.ws.nav.add_repo.step != AddRepoStep::Start {
            self.add_repo_go(AddRepoStep::Start);
        }
    }

    pub fn add_repo_cancel(&mut self) {
        if let Some(run) = &self.ws.nav.add_repo.run {
            run.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn add_repo_focus(&mut self, focus: AddRepoField) {
        if self.ws.nav.add_repo.step.fields().contains(&focus) {
            self.ws.nav.add_repo.focus = focus;
        }
    }

    fn add_repo_fail(&mut self, id: &str) {
        self.ws.nav.add_repo.error = Some(lumen_i18n::tr(id));
    }

    /// The primary button of the current page.
    pub fn add_repo_submit(&mut self) {
        if self.ws.nav.add_repo.run.is_some() {
            return;
        }
        self.ws.nav.add_repo.error = None;
        match self.ws.nav.add_repo.step {
            AddRepoStep::Start => {
                if self.ws.nav.add_repo.host_open {
                    self.ws.nav.add_repo.host_open = false;
                    return;
                }
                let step = ADD_REPO_ACTIONS[self.ws.nav.add_repo.cursor.min(2)];
                self.add_repo_choose(step);
            }
            AddRepoStep::Open => self.add_repo_open_folder(),
            AddRepoStep::Clone => self.add_repo_clone(),
            AddRepoStep::Create => self.add_repo_create(),
        }
    }

    fn add_repo_open_folder(&mut self) {
        let text = self.ws.nav.add_repo.path.text();
        if text.trim().is_empty() {
            return self.add_repo_fail("addrepo.err.path_empty");
        }
        let path = expand_home(text);
        if !path.is_dir() {
            return self.add_repo_fail("addrepo.err.not_a_folder");
        }
        self.add_repo_finish(&path);
    }

    fn add_repo_parent(&mut self) -> Option<PathBuf> {
        let text = self.ws.nav.add_repo.parent.text();
        if text.trim().is_empty() {
            self.add_repo_fail("addrepo.err.parent_empty");
            return None;
        }
        let parent = expand_home(text);
        if parent.exists() && !parent.is_dir() {
            self.add_repo_fail("addrepo.err.parent_file");
            return None;
        }
        Some(parent)
    }

    fn add_repo_clone(&mut self) {
        let url = self.ws.nav.add_repo.url.text().trim().to_owned();
        if url.is_empty() {
            return self.add_repo_fail("addrepo.err.url_empty");
        }
        if !looks_like_git_url(&url) {
            return self.add_repo_fail("addrepo.err.url_invalid");
        }
        let Some(name) = repo_name_from_url(&url) else {
            return self.add_repo_fail("addrepo.err.url_invalid");
        };
        let Some(parent) = self.add_repo_parent() else {
            return;
        };
        let dest = parent.join(&name);
        if dest.exists()
            && dest
                .read_dir()
                .map_or(true, |mut entries| entries.next().is_some())
        {
            return self.add_repo_fail("addrepo.err.exists");
        }
        if let Err(error) = std::fs::create_dir_all(&parent) {
            self.ws.nav.add_repo.error = Some(lumen_i18n::tr_args(
                "addrepo.err.parent_create",
                &[("reason", lumen_i18n::Arg::Str(&error.to_string()))],
            ));
            return;
        }
        let progress = Arc::new(Mutex::new((String::new(), 0u8)));
        let cancel = Arc::new(AtomicBool::new(false));
        let (worker_progress, worker_cancel) = (Arc::clone(&progress), Arc::clone(&cancel));
        self.ws.nav.add_repo.run = Some(CloneRun {
            job: Job::spawn(lumen_i18n::inherit(move || {
                clone_worker(&url, &dest, &worker_progress, &worker_cancel)
            })),
            progress,
            cancel,
        });
    }

    fn add_repo_create(&mut self) {
        let name = self.ws.nav.add_repo.name.text().to_string();
        if name.trim().is_empty() {
            return self.add_repo_fail("addrepo.err.name_empty");
        }
        if !valid_folder_name(&name) {
            return self.add_repo_fail("addrepo.err.name_invalid");
        }
        let Some(parent) = self.add_repo_parent() else {
            return;
        };
        let dest = parent.join(name.trim());
        if dest.exists() {
            return self.add_repo_fail("addrepo.err.exists");
        }
        if let Err(error) = std::fs::create_dir_all(&dest) {
            self.ws.nav.add_repo.error = Some(lumen_i18n::tr_args(
                "addrepo.err.parent_create",
                &[("reason", lumen_i18n::Arg::Str(&error.to_string()))],
            ));
            return;
        }
        let init = lumen_common::proc::git_command()
            .arg("-C")
            .arg(&dest)
            .args(["init", "-q", "-b", "main"])
            .stdin(Stdio::null())
            .output();
        match init {
            Ok(output) if output.status.success() => {
                let path = lumen_common::paths::canonicalize(&dest).unwrap_or(dest);
                self.add_repo_finish(&path);
            }
            Ok(output) => {
                let _ = std::fs::remove_dir(&dest);
                let tail: Vec<String> = String::from_utf8_lossy(&output.stderr)
                    .lines()
                    .map(str::to_owned)
                    .collect();
                self.ws.nav.add_repo.error = Some(clone_error(&tail));
            }
            Err(error) => {
                let _ = std::fs::remove_dir(&dest);
                self.ws.nav.add_repo.error =
                    Some(lumen_i18n::error_text::localize(&error.to_string()));
            }
        }
    }

    /// The project is on disk: switch to it and close the dialog.
    fn add_repo_finish(&mut self, path: &Path) {
        if !super::lineage::is_project_root(path) && !path.join(".git").exists() {
            self.ws.nav.add_repo.error = Some(lumen_i18n::tr("state_fix.project.home_or_root"));
            return;
        }
        self.close_nav_overlay();
        self.set_workspace(path);
        self.remember_folder_project(path);
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "addrepo.added",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path.display())),
            )],
        ));
    }

    /// Open the native folder chooser; its answer fills `field`.
    pub fn add_repo_browse(&mut self, field: AddRepoField) {
        if self.ws.nav.add_repo.picker.is_some() {
            return;
        }
        let Some(command) = crate::settings::folder_chooser() else {
            return;
        };
        // Unbounded: one folder-dialog answer.
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("lumen-folder-picker".to_owned())
            .spawn(lumen_i18n::inherit(move || {
                let _ = tx.send(crate::settings::run_folder_chooser(command));
            }));
        if spawned.is_ok() {
            self.ws.nav.add_repo.picker = Some((field, rx));
        }
    }

    /// First-run setup: the same chooser, answering into the onboarding folder field.
    pub fn onboarding_browse(&mut self) {
        if self.ws.nav.add_repo.picker.is_some() {
            return;
        }
        self.add_repo_browse(AddRepoField::Path);
        self.ws.nav.add_repo.pick_for_onboarding = self.ws.nav.add_repo.picker.is_some();
    }

    fn land_add_repo_picker(&mut self) -> bool {
        let Some((target, rx)) = self.ws.nav.add_repo.picker.take() else {
            return false;
        };
        let picked = match rx.try_recv() {
            Ok(picked) => picked,
            Err(TryRecvError::Empty) => {
                self.ws.nav.add_repo.picker = Some((target, rx));
                return false;
            }
            Err(TryRecvError::Disconnected) => None,
        };
        if std::mem::take(&mut self.ws.nav.add_repo.pick_for_onboarding) {
            if let Some(path) = picked {
                self.onboarding_folder_picked(&path.to_string_lossy());
            }
            return true;
        }
        if let Some(path) = picked {
            let add = &mut self.ws.nav.add_repo;
            let text = field(&path.to_string_lossy());
            match target {
                AddRepoField::Path => add.path = text,
                AddRepoField::Parent => add.parent = text,
                AddRepoField::Url | AddRepoField::Name => {}
            }
            add.error = None;
            if std::mem::take(&mut add.open_on_pick) {
                self.add_repo_open_folder();
            }
        }
        true
    }

    pub(super) fn poll_add_repo(&mut self) -> bool {
        let landed = self.land_add_repo_picker();
        let Some(run) = self.ws.nav.add_repo.run.take() else {
            return landed;
        };
        match run.job.poll() {
            JobPoll::Pending => {
                self.ws.nav.add_repo.run = Some(run);
                true
            }
            JobPoll::Done(Ok(path)) => {
                if self.ws.nav.overlay == NavOverlay::AddRepo {
                    self.add_repo_finish(&path);
                }
                true
            }
            JobPoll::Done(Err(message)) => {
                self.ws.nav.add_repo.error = Some(lumen_i18n::error_text::localize(&message));
                true
            }
            JobPoll::Lost => {
                self.add_repo_fail("addrepo.err.failed");
                true
            }
        }
    }

    /// View key of the field that takes keys on the current page.
    pub(crate) fn add_repo_focused_key(&self) -> Option<&'static str> {
        let add = &self.ws.nav.add_repo;
        if add.run.is_some() || !add.step.fields().contains(&add.focus) {
            return None;
        }
        Some(match add.focus {
            AddRepoField::Path => "addrepo.path",
            AddRepoField::Url => "addrepo.url",
            AddRepoField::Parent => "addrepo.parent",
            AddRepoField::Name => "addrepo.name",
        })
    }

    pub(super) fn add_repo_pending(&self) -> bool {
        if self.ws.nav.add_repo.picker.is_some() {
            return true;
        }
        self.ws.nav.add_repo.run.is_some()
    }

    /// Keys while the dialog is open; always consumed.
    pub(super) fn add_repo_key(&mut self, key: &KeyInput) {
        if self.ws.nav.add_repo.run.is_some() {
            if matches!(key, KeyInput::Escape) {
                self.add_repo_cancel();
            }
            return;
        }
        let step = self.ws.nav.add_repo.step;
        match key {
            KeyInput::Escape => {
                if self.ws.nav.add_repo.host_open {
                    self.ws.nav.add_repo.host_open = false;
                } else if step == AddRepoStep::Start {
                    self.close_nav_overlay();
                } else {
                    self.add_repo_back();
                }
            }
            KeyInput::Enter => self.add_repo_submit(),
            KeyInput::Tab | KeyInput::BackTab => {
                let fields = step.fields();
                if fields.is_empty() {
                    return;
                }
                let at = fields
                    .iter()
                    .position(|candidate| *candidate == self.ws.nav.add_repo.focus)
                    .unwrap_or(0);
                let next = if matches!(key, KeyInput::Tab) {
                    (at + 1) % fields.len()
                } else {
                    (at + fields.len() - 1) % fields.len()
                };
                self.ws.nav.add_repo.focus = fields[next];
            }
            _ if step == AddRepoStep::Start => match key {
                KeyInput::Up => {
                    let cursor = &mut self.ws.nav.add_repo.cursor;
                    *cursor = cursor.saturating_sub(1);
                }
                KeyInput::Down => {
                    let cursor = &mut self.ws.nav.add_repo.cursor;
                    *cursor = (*cursor + 1).min(ADD_REPO_ACTIONS.len() - 1);
                }
                _ => {}
            },
            _ => {
                let add = &mut self.ws.nav.add_repo;
                let target = match add.focus {
                    AddRepoField::Path => &mut add.path,
                    AddRepoField::Url => &mut add.url,
                    AddRepoField::Parent => &mut add.parent,
                    AddRepoField::Name => &mut add.name,
                };
                if edit_field(target, key) {
                    add.error = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_of_clone_output_waits_for_the_worker_and_ends_when_it_stops_listening() {
        let flood = "remote: noise\n".repeat(PROGRESS_QUEUE * 100);
        let (receiver, reader) = progress_reader(std::io::Cursor::new(flood));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!reader.is_finished(), "the full queue holds the reader");
        drop(receiver);
        reader.join().expect("reader ends");
    }

    #[test]
    fn every_clone_line_arrives_in_order_and_a_runaway_line_is_cut() {
        let count = PROGRESS_QUEUE * 3;
        let mut text: String = (0..count).map(|n| format!("line {n}\r")).collect();
        text.push_str(&"x".repeat(MAX_PROGRESS_LINE * 2));
        let (receiver, reader) = progress_reader(std::io::Cursor::new(text));
        let lines: Vec<String> = receiver.iter().collect();
        reader.join().expect("reader ends");
        assert_eq!(lines.len(), count + 1);
        for (n, line) in lines[..count].iter().enumerate() {
            assert_eq!(line, &format!("line {n}"));
        }
        assert_eq!(lines[count].len(), MAX_PROGRESS_LINE);
    }

    #[test]
    fn folder_names_come_from_the_last_url_segment() {
        for (url, name) in [
            ("https://github.com/acme/widgets.git", "widgets"),
            ("https://github.com/acme/widgets", "widgets"),
            ("https://github.com/acme/widgets/", "widgets"),
            ("git@github.com:acme/widgets.git", "widgets"),
            ("ssh://git@host:2222/srv/repos/tool.git", "tool"),
            ("/srv/repos/local", "local"),
        ] {
            assert_eq!(repo_name_from_url(url).as_deref(), Some(name), "{url}");
        }
        assert_eq!(repo_name_from_url("   "), None);
        assert_eq!(repo_name_from_url("https://host/.."), None);
    }

    #[test]
    fn urls_are_checked_before_git_runs() {
        for ok in [
            "https://github.com/a/b.git",
            "git@github.com:a/b.git",
            "ssh://git@host/a/b",
            "/srv/repos/b",
            "~/code/b",
        ] {
            assert!(looks_like_git_url(ok), "{ok}");
        }
        for bad in [
            "",
            "   ",
            "--upload-pack=evil",
            "not a url",
            "ftp://x/y",
            "justaword",
        ] {
            assert!(!looks_like_git_url(bad), "{bad}");
        }
    }

    #[test]
    fn git_progress_lines_give_a_phase_and_a_percentage() {
        assert_eq!(
            parse_clone_progress("Receiving objects:  45% (45/100), 1.2 MiB | 2.0 MiB/s"),
            Some(("Receiving objects".to_owned(), 45))
        );
        assert_eq!(
            parse_clone_progress("remote: Compressing objects: 100% (12/12), done."),
            Some(("Compressing objects".to_owned(), 100))
        );
        assert_eq!(parse_clone_progress("Cloning into 'widgets'..."), None);
        assert_eq!(parse_clone_progress("fatal: repository not found"), None);
    }

    #[test]
    fn clone_failures_get_a_plain_message() {
        let auth = clone_error(&["fatal: Authentication failed for 'https://x/y.git/'".into()]);
        assert_eq!(auth, lumen_i18n::tr("addrepo.err.auth"));
        let missing = clone_error(&["remote: Repository not found.".into()]);
        assert_eq!(missing, lumen_i18n::tr("addrepo.err.not_found"));
        let other = clone_error(&["fatal: something odd".into()]);
        assert_eq!(other, "something odd");
    }

    #[test]
    fn folder_names_cannot_leave_the_parent() {
        assert!(valid_folder_name("widgets"));
        for bad in ["", "..", ".", "a/b", "a\\b", "-rf"] {
            assert!(!valid_folder_name(bad), "{bad}");
        }
    }
}
