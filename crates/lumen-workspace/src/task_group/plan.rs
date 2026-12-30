//! Checking every repository before anything is created.

use std::path::{Path, PathBuf};

use super::git::rev;
use super::{MAX_MEMBERS, Member, MemberState, TaskGroup, load, path_taken};
use crate::placement::Placement;
use crate::worktree_scan;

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
