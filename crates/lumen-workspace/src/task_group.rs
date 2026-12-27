//! One task across several repositories: a named group of worktrees that share a task name.
//!
//! The group is saved to `task_groups.json` in the data directory before the first worktree is
//! created and again after each one, so a failure or a crash leaves a record that can be resumed
//! or removed. The desktop app and `lumen worktree group` share this module; each passes its own
//! way of creating one worktree (with setup hooks and scripts) to [`run`].

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};
use serde::{Deserialize, Serialize};

use crate::WorkspaceError;
use crate::placement::Placement;
use crate::worktree_scan::{self, CreateSpec, Evidence};

const FILE_NAME: &str = "task_groups.json";
const LOCK_NAME: &str = "task_groups.lock";
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// Most repositories one task spans.
pub const MAX_MEMBERS: usize = 8;
/// Longest a commit or a push runs: both may run repository hooks or talk to a server.
const WRITE_TIMEOUT: Duration = Duration::from_secs(120);
/// Changed files listed per repository.
const MAX_FILES: usize = 200;

/// How far one repository of a task got.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "reason", rename_all = "lowercase")]
pub enum MemberState {
    /// Recorded, not created yet (creation was interrupted or not reached).
    #[default]
    Pending,
    /// The worktree exists.
    Ready,
    /// Creating it failed; the reason is git's or the validation's own.
    Failed(String),
}

/// One repository of a task.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Member {
    /// Project name shown to the user and to the agent; unique in the group.
    pub label: String,
    /// Main checkout of the repository.
    pub repo: PathBuf,
    /// The task's worktree of it.
    pub path: PathBuf,
    pub branch: String,
    /// Branch or ref the branch starts from; also the target of its pull request.
    pub base: String,
    pub state: MemberState,
    /// Commit the worktree had when it was created; empty until then. A branch still at this
    /// commit holds no work of its own.
    pub start: String,
    /// The worktree location setting the path was derived from, for resuming.
    pub placement_dir: String,
    pub per_project: bool,
    pub fetch: bool,
    pub sparse: Vec<String>,
}

impl Member {
    #[must_use]
    pub fn ready(&self) -> bool {
        self.state == MemberState::Ready
    }

    /// The creation request this member was planned from.
    fn spec(&self, group: &str, home: Option<&Path>) -> CreateSpec {
        CreateSpec {
            name: group.to_owned(),
            branch: self.branch.clone(),
            base: self.base.clone(),
            fetch: self.fetch,
            sparse: self.sparse.clone(),
            include_globs: crate::repo_config::load(&self.repo).include_globs,
            placement: Placement {
                dir: self.placement_dir.clone(),
                per_project: self.per_project,
            },
            home: home.map(Path::to_path_buf),
        }
    }
}

/// One task: the same name in several repositories.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskGroup {
    /// Unique task name; also the worktree folder suffix and the branch stem.
    pub name: String,
    /// Unix seconds.
    pub created: u64,
    pub members: Vec<Member>,
}

impl TaskGroup {
    /// Every repository has its worktree.
    #[must_use]
    pub fn complete(&self) -> bool {
        self.members.iter().all(Member::ready)
    }

    /// The ready member whose worktree holds `folder`.
    #[must_use]
    pub fn member_holding(&self, folder: &Path) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.ready() && folder.starts_with(&member.path))
    }
}

/// The other worktrees of the task `folder` works in: what an agent there may reach besides
/// `folder`. Only worktrees that still exist as worktrees count.
#[must_use]
pub fn sibling_members<'a>(groups: &'a [TaskGroup], folder: &Path) -> Vec<&'a Member> {
    let canonical =
        lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let Some((group, own)) = groups
        .iter()
        .find_map(|group| group.member_holding(&canonical).map(|index| (group, index)))
    else {
        return Vec::new();
    };
    group
        .members
        .iter()
        .enumerate()
        .filter(|(index, member)| *index != own && member.ready() && is_worktree(&member.path))
        .map(|(_, member)| member)
        .collect()
}

/// A linked worktree has a `.git` file; a folder that replaced a removed one usually has none.
fn is_worktree(path: &Path) -> bool {
    path.join(".git").is_file()
}

// ---- store -----------------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct StoreFile {
    #[serde(default)]
    groups: Vec<TaskGroup>,
}

/// Every saved task, oldest first. An unreadable file is set aside, not overwritten.
#[must_use]
pub fn load(data_dir: &Path) -> Vec<TaskGroup> {
    let path = data_dir.join(FILE_NAME);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    match serde_json::from_str::<StoreFile>(&text) {
        Ok(file) => file.groups,
        Err(_) => {
            lumen_core::fsutil::preserve_corrupt(&path);
            Vec::new()
        }
    }
}

/// Change the saved tasks while holding the store's lock.
fn update<T>(
    data_dir: &Path,
    change: impl FnOnce(&mut Vec<TaskGroup>) -> T,
) -> Result<T, WorkspaceError> {
    fs::create_dir_all(data_dir).map_err(|err| format!("cannot save the task: {err}"))?;
    let _lock = lumen_core::fsutil::FileLock::acquire(&data_dir.join(LOCK_NAME), LOCK_WAIT)
        .ok_or_else(|| "the task list is locked by another process".to_owned())?;
    let mut groups = load(data_dir);
    let result = change(&mut groups);
    let text = serde_json::to_string_pretty(&StoreFile { groups })
        .map_err(|err| format!("cannot save the task: {err}"))?;
    lumen_core::fsutil::write_atomic(&data_dir.join(FILE_NAME), text)
        .map_err(|err| format!("cannot save the task: {err}"))?;
    Ok(result)
}

/// Write `group` over the saved task of the same name, dropping it when it has no members left.
fn store(data_dir: &Path, group: &TaskGroup) -> Result<(), WorkspaceError> {
    update(data_dir, |groups| {
        let at = groups.iter().position(|known| known.name == group.name);
        match at {
            Some(index) if group.members.is_empty() => {
                groups.remove(index);
            }
            Some(index) => groups[index] = group.clone(),
            None if !group.members.is_empty() => groups.push(group.clone()),
            None => {}
        }
    })
}

/// Forget a task without touching its worktrees.
///
/// # Errors
///
/// Returns why the task list could not be saved.
pub fn forget(data_dir: &Path, name: &str) -> Result<(), WorkspaceError> {
    update(data_dir, |groups| groups.retain(|group| group.name != name))
}

// ---- planning --------------------------------------------------------------------------------

/// What the user chose for one repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// Any folder of the repository.
    pub repo: PathBuf,
    /// Base ref; empty takes the repository's configured or default base.
    pub base: String,
    /// Branch prefix used when the repository sets none of its own.
    pub default_prefix: String,
    /// The whole branch name, when the caller already chose it; empty takes prefix and name.
    pub branch: String,
    pub fetch: bool,
    pub sparse: Vec<String>,
}

/// Why a task cannot be created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// Fewer than two or more than [`MAX_MEMBERS`] repositories.
    Count,
    /// The task name is unusable.
    Name,
    /// A task with this name exists.
    TaskExists,
    /// A folder on another machine.
    Remote,
    NotGit,
    /// The same repository chosen twice.
    Duplicate,
    BranchExists(String),
    /// The worktree folder is already there.
    FolderExists(PathBuf),
    /// Two repositories would get the same worktree folder.
    FolderShared(PathBuf),
    /// Git's or the validator's own reason.
    Invalid(String),
}

/// A [`ProblemKind`] with the project it is about (empty for the whole task).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub label: String,
    pub kind: ProblemKind,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.label.is_empty() {
            write!(f, "{}: ", self.label)?;
        }
        match &self.kind {
            ProblemKind::Count => write!(f, "choose 2 to {MAX_MEMBERS} repositories"),
            ProblemKind::Name => f.write_str(
                "the task name may only contain letters, digits, - _ and . and cannot start with .",
            ),
            ProblemKind::TaskExists => f.write_str("a task with this name already exists"),
            ProblemKind::Remote => f.write_str(
                "remote folders are not supported: a task creates worktrees with git on this computer",
            ),
            ProblemKind::NotGit => f.write_str("not a git repository"),
            ProblemKind::Duplicate => f.write_str("this repository is already in the task"),
            ProblemKind::BranchExists(branch) => write!(f, "branch {branch} already exists"),
            ProblemKind::FolderExists(path) => write!(f, "{} already exists", path.display()),
            ProblemKind::FolderShared(path) => write!(
                f,
                "another repository of the task would also use {}",
                path.display()
            ),
            ProblemKind::Invalid(reason) => f.write_str(reason),
        }
    }
}

/// `host:path` and `ssh://` forms. A drive letter (`C:\`) is local.
#[must_use]
pub fn is_remote_spec(text: &str) -> bool {
    if let Some((scheme, _)) = text.split_once("://") {
        return scheme != "file";
    }
    text.split_once(':').is_some_and(|(host, _)| {
        host.chars().count() > 1 && !host.contains(['/', '\\']) && !Path::new(text).exists()
    })
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with(['.', '-'])
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The branch prefix of `repo`: its own setting, else `fallback`.
#[must_use]
pub fn branch_prefix(repo: &Path, fallback: &str) -> String {
    let own = crate::repo_config::load(repo).branch_prefix;
    if own.is_empty() {
        fallback.to_owned()
    } else {
        own
    }
}

/// Check every repository before anything is created, and describe the task to create.
///
/// # Errors
///
/// Returns every problem found, so the user can fix them in one go.
pub fn plan(
    data_dir: &Path,
    name: &str,
    choices: &[Choice],
    placement: &Placement,
    home: Option<&Path>,
) -> Result<TaskGroup, Vec<Problem>> {
    let mut problems = Vec::new();
    let whole = |kind| Problem {
        label: String::new(),
        kind,
    };
    if !valid_name(name) {
        problems.push(whole(ProblemKind::Name));
    }
    if !(2..=MAX_MEMBERS).contains(&choices.len()) {
        problems.push(whole(ProblemKind::Count));
    }
    if load(data_dir)
        .iter()
        .any(|group| group.name.eq_ignore_ascii_case(name))
    {
        problems.push(whole(ProblemKind::TaskExists));
    }
    let mut members: Vec<Member> = Vec::new();
    for choice in choices {
        let asked = folder_name(&choice.repo);
        let mut fail = |label: &str, kind| {
            problems.push(Problem {
                label: label.to_owned(),
                kind,
            });
        };
        if is_remote_spec(&choice.repo.to_string_lossy()) {
            fail(&asked, ProblemKind::Remote);
            continue;
        }
        let Ok(repo) = worktree_scan::main_checkout(&choice.repo) else {
            fail(&asked, ProblemKind::NotGit);
            continue;
        };
        if members.iter().any(|member| member.repo == repo) {
            fail(&folder_name(&repo), ProblemKind::Duplicate);
            continue;
        }
        let mut label = folder_name(&repo);
        if members.iter().any(|member| member.label == label) {
            let parent = repo.parent().map(folder_name).unwrap_or_default();
            label = format!("{label} ({parent})");
        }
        let settings = crate::repo_config::load(&repo);
        let base = [choice.base.trim(), settings.default_base.trim()]
            .into_iter()
            .find(|base| !base.is_empty())
            .map_or_else(|| worktree_scan::default_base(&repo), str::to_owned);
        let branch = if choice.branch.is_empty() {
            format!("{}{name}", branch_prefix(&repo, &choice.default_prefix))
        } else {
            choice.branch.clone()
        };
        let mut member = Member {
            label,
            repo,
            path: PathBuf::new(),
            branch,
            base,
            state: MemberState::Pending,
            start: String::new(),
            placement_dir: placement.dir.clone(),
            per_project: placement.per_project,
            fetch: choice.fetch,
            sparse: choice.sparse.clone(),
        };
        let spec = member.spec(name, home);
        let Some(path) = spec.destination(&member.repo) else {
            fail(
                &member.label,
                ProblemKind::Invalid("cannot place a worktree for this repository".to_owned()),
            );
            continue;
        };
        member.path = path;
        let reference = format!("refs/heads/{}", member.branch);
        if path_taken(&member.path) {
            fail(
                &member.label,
                ProblemKind::FolderExists(member.path.clone()),
            );
        } else if valid_name(name)
            && let Some(reason) = worktree_scan::validate_spec(&member.repo, &spec)
        {
            fail(&member.label, ProblemKind::Invalid(reason));
        } else if rev(&member.repo, &reference).is_some() {
            fail(
                &member.label,
                ProblemKind::BranchExists(member.branch.clone()),
            );
        }
        if members.iter().any(|other| other.path == member.path) {
            fail(
                &member.label,
                ProblemKind::FolderShared(member.path.clone()),
            );
        }
        members.push(member);
    }
    if problems.is_empty() {
        Ok(TaskGroup {
            name: name.to_owned(),
            created: lumen_core::timeutil::now_secs(),
            members,
        })
    } else {
        Err(problems)
    }
}

fn path_taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

// ---- creating --------------------------------------------------------------------------------

/// A worktree [`run`]'s callback created.
#[derive(Debug, Default)]
pub struct Made {
    pub path: PathBuf,
    /// Setup problems that leave the worktree usable.
    pub warnings: Vec<String>,
}

/// The task after a [`run`].
#[derive(Debug, Default)]
pub struct Report {
    pub group: TaskGroup,
    /// `(project, message)`.
    pub warnings: Vec<(String, String)>,
}

/// Record a planned task before any worktree exists.
///
/// # Errors
///
/// Returns why it could not be saved, or that the name was taken meanwhile.
pub fn begin(data_dir: &Path, group: &TaskGroup) -> Result<(), WorkspaceError> {
    let added = update(data_dir, |groups| {
        let taken = groups
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(&group.name));
        if !taken {
            groups.push(group.clone());
        }
        !taken
    })?;
    if added {
        Ok(())
    } else {
        Err("a task with this name already exists".into())
    }
}

/// Create every missing worktree of the saved task `name`, one after another, saving after each.
/// A failed repository does not stop the others; calling this again retries what is missing.
/// `make` creates one worktree and runs its setup.
///
/// # Errors
///
/// Returns why the task could not be read or saved. A failed worktree is not an error: it is
/// recorded in the member's state.
pub fn run(
    data_dir: &Path,
    name: &str,
    home: Option<&Path>,
    cancel: &AtomicBool,
    make: &mut dyn FnMut(&Member, &CreateSpec) -> Result<Made, String>,
) -> Result<Report, WorkspaceError> {
    let mut group = load(data_dir)
        .into_iter()
        .find(|group| group.name == name)
        .ok_or_else(|| format!("no task named {name}"))?;
    let mut warnings = Vec::new();
    for index in 0..group.members.len() {
        let member = group.members[index].clone();
        if member.ready() && is_worktree(&member.path) {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let outcome = if registered(&member) {
            // Created, then interrupted before the record was saved.
            warnings.push((
                member.label.clone(),
                "the worktree already existed; its setup was not run again".to_owned(),
            ));
            Ok(Made {
                path: member.path.clone(),
                warnings: Vec::new(),
            })
        } else {
            make_clean(&member, &member.spec(name, home), make)
        };
        let member = &mut group.members[index];
        match outcome {
            Ok(made) => {
                warnings.extend(
                    made.warnings
                        .into_iter()
                        .map(|warning| (member.label.clone(), warning)),
                );
                member.path = made.path;
                if member.start.is_empty() {
                    member.start = rev(&member.path, "HEAD").unwrap_or_default();
                }
                member.state = MemberState::Ready;
            }
            Err(reason) => member.state = MemberState::Failed(reason),
        }
        store(data_dir, &group)?;
    }
    Ok(Report { group, warnings })
}

/// Run `make`; a failure removes whatever it half created (a folder and branch that did not
/// exist before).
fn make_clean(
    member: &Member,
    spec: &CreateSpec,
    make: &mut dyn FnMut(&Member, &CreateSpec) -> Result<Made, String>,
) -> Result<Made, String> {
    let reference = format!("refs/heads/{}", member.branch);
    if path_taken(&member.path) {
        return Err(format!("{} already exists", member.path.display()));
    }
    // A worktree whose folder was deleted by hand is still registered; drop that one entry.
    if registered_at(member) {
        let path = member.path.to_string_lossy().into_owned();
        let _ = git(
            &member.repo,
            &["worktree", "remove", "--force", &path],
            WRITE_TIMEOUT,
        );
    }
    let branch_existed = rev(&member.repo, &reference).is_some();
    if branch_existed && member.start.is_empty() {
        return Err(format!("branch {} already exists", member.branch));
    }
    let outcome = make(member, spec);
    if outcome.is_err() {
        if path_taken(&member.path) {
            let _ =
                worktree_scan::remove_with_branch(&member.repo, &member.path, None, true, false);
        }
        if !branch_existed {
            let _ = git(
                &member.repo,
                &["branch", "-D", &member.branch],
                WRITE_TIMEOUT,
            );
        }
    }
    outcome
}

/// Whether git lists a worktree at the member's path.
fn registered_at(member: &Member) -> bool {
    worktree_scan::list(&member.repo)
        .is_ok_and(|entries| entries.iter().any(|entry| entry.path == member.path))
}

/// Whether git already has this member's worktree on its branch.
fn registered(member: &Member) -> bool {
    let Ok(entries) = worktree_scan::list(&member.repo) else {
        return false;
    };
    let wanted = canonical(&member.path);
    entries.iter().any(|entry| {
        canonical(&entry.path) == wanted
            && entry.branch.as_deref() == Some(member.branch.as_str())
            && is_worktree(&entry.path)
    })
}

fn canonical(path: &Path) -> PathBuf {
    lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// ---- status ----------------------------------------------------------------------------------

/// One changed file: git's two status letters and the path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileState {
    pub code: String,
    pub path: String,
}

/// What a member's worktree holds now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The worktree folder is there.
    pub exists: bool,
    pub evidence: Evidence,
    /// The first changed files.
    pub files: Vec<FileState>,
    /// Commits on the branch since the task created it.
    pub commits: usize,
}

/// Read a member's worktree (blocking git calls).
#[must_use]
pub fn inspect(member: &Member) -> Status {
    if !member.ready() || !is_worktree(&member.path) {
        return Status::default();
    }
    let files = git(
        &member.path,
        &[
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain",
            "-uall",
        ],
        WRITE_TIMEOUT,
    )
    .map(|out| {
        out.lines()
            .filter_map(|line| {
                Some(FileState {
                    code: line.get(..2)?.trim().to_owned(),
                    path: line.get(3..)?.to_owned(),
                })
            })
            .take(MAX_FILES)
            .collect()
    })
    .unwrap_or_default();
    let commits = (!member.start.is_empty())
        .then(|| {
            let range = format!("{}..HEAD", member.start);
            git(
                &member.path,
                &["rev-list", "--count", &range],
                WRITE_TIMEOUT,
            )
            .ok()?
            .trim()
            .parse()
            .ok()
        })
        .flatten()
        .unwrap_or_default();
    Status {
        exists: true,
        evidence: worktree_scan::evidence(&member.path, &member.base),
        files,
        commits,
    }
}

// ---- commit and push -------------------------------------------------------------------------

/// Stage everything and commit it; `false` when there is nothing to commit.
///
/// # Errors
///
/// Returns git's reason (a failing hook, a conflict, a missing identity).
pub fn commit_all(member: &Member, message: &str) -> Result<bool, String> {
    if !is_worktree(&member.path) {
        return Err("the worktree is missing".to_owned());
    }
    if message.trim().is_empty() {
        return Err("enter a commit message".to_owned());
    }
    if git(&member.path, &["status", "--porcelain"], WRITE_TIMEOUT)?
        .trim()
        .is_empty()
    {
        return Ok(false);
    }
    git(&member.path, &["add", "-A"], WRITE_TIMEOUT)?;
    git(&member.path, &["commit", "-m", message], WRITE_TIMEOUT)?;
    Ok(true)
}

/// The remote a member publishes to, when its repository has one.
#[must_use]
pub fn push_remote(member: &Member) -> Option<String> {
    let remotes = git(&member.path, &["remote"], WRITE_TIMEOUT).ok()?;
    let mut names = remotes
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let first = names.next()?.to_owned();
    Some(if remotes.lines().any(|name| name.trim() == "origin") {
        "origin".to_owned()
    } else {
        first
    })
}

/// Push the member's branch, setting its upstream on the first push.
///
/// # Errors
///
/// Returns git's reason, or that there is no remote.
pub fn push(member: &Member) -> Result<(), String> {
    if !is_worktree(&member.path) {
        return Err("the worktree is missing".to_owned());
    }
    let upstream = git(
        &member.path,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
        WRITE_TIMEOUT,
    );
    let remote = push_remote(member).ok_or_else(|| "this repository has no remote".to_owned())?;
    let tracks_own =
        upstream.is_ok_and(|name| name.trim() == format!("{remote}/{}", member.branch));
    let args: Vec<&str> = if tracks_own {
        vec!["push"]
    } else {
        vec!["push", "--set-upstream", &remote, "HEAD"]
    };
    git(&member.path, &args, WRITE_TIMEOUT).map(|_| ())
}

// ---- removing --------------------------------------------------------------------------------

/// Work in one worktree that removing it would destroy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub label: String,
    /// Uncommitted and untracked files.
    pub changes: usize,
    /// Git-ignored files found nowhere else.
    pub ignored: Vec<String>,
    /// The files could not be listed, so there may be some.
    pub unknown: bool,
}

/// The members whose worktrees hold work that only exists there.
#[must_use]
pub fn unsaved_work(group: &TaskGroup) -> Vec<Unsaved> {
    group
        .members
        .iter()
        .filter(|member| is_worktree(&member.path) && member_owns_folder(member))
        .filter_map(|member| {
            let status = git(
                &member.path,
                &["status", "--porcelain", "-uall"],
                WRITE_TIMEOUT,
            );
            let ignored = worktree_scan::ignored_losses(&member.path);
            let unknown = status.is_err() || ignored.is_err();
            let changes = status.map_or(0, |out| out.lines().count());
            let ignored = ignored.unwrap_or_default();
            (changes > 0 || !ignored.is_empty() || unknown).then(|| Unsaved {
                label: member.label.clone(),
                changes,
                ignored,
                unknown,
            })
        })
        .collect()
}

/// Whether git lists the member's folder as a worktree of its repository.
fn member_owns_folder(member: &Member) -> bool {
    let wanted = canonical(&member.path);
    worktree_scan::list(&member.repo)
        .is_ok_and(|entries| entries.iter().any(|entry| canonical(&entry.path) == wanted))
}

/// Why nothing was removed.
#[derive(Debug)]
pub enum RemoveError {
    /// Removing would destroy work; ask the user, then call again with `force`.
    Unsaved(Vec<Unsaved>),
    Failed(WorkspaceError),
}

impl std::fmt::Display for RemoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsaved(work) => {
                f.write_str("removing the task would delete work that only exists in it:")?;
                for item in work {
                    write!(f, " {} ({} changed", item.label, item.changes)?;
                    if !item.ignored.is_empty() {
                        write!(f, "; ignored: {}", item.ignored.join(", "))?;
                    }
                    if item.unknown {
                        f.write_str("; files could not be listed")?;
                    }
                    f.write_str(")")?;
                }
                Ok(())
            }
            Self::Failed(error) => error.fmt(f),
        }
    }
}

/// What [`remove`] did.
#[derive(Debug, Default)]
pub struct Removal {
    /// Projects whose worktrees are gone.
    pub removed: Vec<String>,
    /// `(project, branch)` kept because the branch holds commits that are not merged.
    pub kept_branches: Vec<(String, String)>,
    /// `(project, reason)` still in the task.
    pub failed: Vec<(String, String)>,
}

/// Remove every worktree of the task, then the task. Without `force` nothing is removed while any
/// worktree holds uncommitted or ignored work. A branch with commits of its own that are not
/// merged is kept. Folders git does not know as this task's worktrees are never deleted. This also
/// rolls back a partly created task.
///
/// # Errors
///
/// [`RemoveError::Unsaved`] before anything is touched; [`RemoveError::Failed`] when the task
/// list cannot be read or saved.
pub fn remove(data_dir: &Path, name: &str, force: bool) -> Result<Removal, RemoveError> {
    let mut group = load(data_dir)
        .into_iter()
        .find(|group| group.name == name)
        .ok_or_else(|| RemoveError::Failed(format!("no task named {name}").into()))?;
    if !force {
        let work = unsaved_work(&group);
        if !work.is_empty() {
            return Err(RemoveError::Unsaved(work));
        }
    }
    let mut removal = Removal::default();
    let mut left = Vec::new();
    for member in std::mem::take(&mut group.members) {
        match remove_member(data_dir, &member, force) {
            Ok(kept) => {
                removal.removed.push(member.label.clone());
                if kept {
                    removal
                        .kept_branches
                        .push((member.label.clone(), member.branch.clone()));
                }
            }
            Err(reason) => {
                removal.failed.push((member.label.clone(), reason));
                left.push(member);
            }
        }
    }
    group.members = left;
    store(data_dir, &group).map_err(RemoveError::Failed)?;
    Ok(removal)
}

/// Remove one worktree; `true` when its branch was kept.
fn remove_member(data_dir: &Path, member: &Member, force: bool) -> Result<bool, String> {
    // Never created: its folder and branch are not the task's.
    if member.start.is_empty() && !registered(member) {
        return Ok(false);
    }
    if !member.repo.is_dir() {
        return if path_taken(&member.path) {
            Err("the repository is missing".to_owned())
        } else {
            Ok(false)
        };
    }
    if path_taken(&member.path) {
        if !member_owns_folder(member) {
            return Err(format!(
                "{} is not a worktree of this repository; it was left alone",
                member.path.display()
            ));
        }
        if !force {
            crate::repo_config::run_archive(data_dir, &member.repo, &member.path)?;
        }
    }
    worktree_scan::remove_with_branch(&member.repo, &member.path, None, force, false)
        .map_err(|err| err.to_string())?;
    let reference = format!("refs/heads/{}", member.branch);
    let Some(tip) = rev(&member.repo, &reference) else {
        return Ok(false);
    };
    // A branch still where it started has nothing to lose; any other must be merged.
    let flag = if tip == member.start { "-D" } else { "-d" };
    let _ = git(
        &member.repo,
        &["branch", flag, &member.branch],
        WRITE_TIMEOUT,
    );
    Ok(rev(&member.repo, &reference).is_some())
}

// ---- git -------------------------------------------------------------------------------------

fn rev(path: &Path, reference: &str) -> Option<String> {
    git(
        path,
        &["rev-parse", "--verify", "--quiet", reference],
        WRITE_TIMEOUT,
    )
    .ok()
    .map(|out| out.trim().to_owned())
    .filter(|out| !out.is_empty())
}

/// One bounded git child; stdout on success, else git's reason.
fn git(path: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(lumen_common::paths::simplified(path))
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        proc::spawn_group(&mut command).map_err(|error| format!("could not run git: {error}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: 512 * 1024,
            grace: Duration::from_millis(500),
            timeout_grace: Duration::from_millis(500),
        },
    );
    let stdout = String::from_utf8_lossy(&captured.stdout).into_owned();
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => Ok(stdout),
        WaitOutcome::Exited(_) => {
            let stderr = String::from_utf8_lossy(&captured.stderr);
            let reason = stderr
                .lines()
                .map(str::trim)
                .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
                .or_else(|| stderr.lines().map(str::trim).find(|line| !line.is_empty()))
                .or_else(|| stdout.lines().map(str::trim).find(|line| !line.is_empty()))
                .unwrap_or("git failed");
            Err(reason.to_owned())
        }
        _ => Err("git did not finish in time".to_owned()),
    }
}

#[cfg(test)]
mod tests;
