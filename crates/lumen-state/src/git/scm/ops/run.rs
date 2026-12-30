use super::*;
use crate::git::secrets::{Accepted, Warnings, git_gate};

/// One command of an operation.
#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub(crate) label: &'static str,
    pub(crate) kind: StepKind,
}

#[derive(Clone, Debug)]
pub(crate) enum StepKind {
    /// `git <args>`.
    Git(Vec<String>),
    /// Fast-forward `origin`'s default branch to `upstream`'s.
    ForkSync,
    /// `git <args> -- <paths>`; many paths go through a pathspec file.
    Paths {
        args: Vec<String>,
        paths: Vec<String>,
    },
    /// `git apply <args> <patch file>` with the patch written for it.
    Apply { args: Vec<String>, patch: String },
    /// Fail unless `rev` still names the commit `id` that a confirmation was asked about.
    Expect { rev: String, id: String },
    /// Drop the stash whose commit is `id`, wherever it sits in the list now.
    DropStash { id: String },
    /// `git <args>` whose success output is the result of the operation.
    Read(Vec<String>),
    /// `git <args>`; when git says the first revision does not exist, `git <fallback>` instead.
    GitOrElse {
        args: Vec<String>,
        fallback: Vec<String>,
    },
}

/// What an operation changes in the panel once it ends well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// The commit went in: the message box empties.
    Committed,
    /// The open diff changed under the hunk action: read it again.
    ReloadDiff,
    /// The last commit's message comes back into the box.
    LoadMessage,
    /// An undone commit's message returns to the box (not in amend mode).
    RestoreMessage,
}

/// An operation waiting for its turn (git takes the index lock, so changes run one at a time).
#[derive(Clone, Debug)]
pub(crate) struct ScmOp {
    pub(crate) busy: ScmBusy,
    pub(crate) label: String,
    pub(crate) steps: Vec<Step>,
    pub(crate) timeout: Duration,
    pub(crate) done: String,
    pub(crate) effect: Effect,
    /// Findings the user let through for this operation.
    pub(crate) accepted: Accepted,
}

/// The panel's queue of operations; the head one is running.
#[derive(Debug, Default)]
pub(crate) struct OpQueue {
    pub(crate) waiting: VecDeque<ScmOp>,
    pub(crate) running: bool,
    /// Branch a plain delete is running for (a forced delete may follow).
    pub(crate) last_delete: Option<String>,
}

pub(super) fn git_step(label: &'static str, args: &[&str]) -> Step {
    Step {
        label,
        kind: StepKind::Git(strings(args)),
    }
}

pub(super) fn paths_step(label: &'static str, args: &[&str], paths: Vec<String>) -> Step {
    Step {
        label,
        kind: StepKind::Paths {
            args: strings(args),
            paths,
        },
    }
}

pub(super) fn scratch_path(ext: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "lumen-scm-{}-{}.{ext}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Run `steps` in `root`; the output of the last one, or the first failure. A commit or push
/// step passes the secret gate first.
pub(crate) fn run_steps(
    root: &Path,
    steps: &[Step],
    timeout: Duration,
    accepted: &Accepted,
) -> Result<(String, Warnings), GitError> {
    let mut last = String::new();
    let mut warnings = Warnings::default();
    for (index, step) in steps.iter().enumerate() {
        if let StepKind::Git(args) = &step.kind {
            git_gate(root, args, accepted, &mut warnings).map_err(|mut err| {
                if let GitError::Secrets(blocked) = &mut err {
                    blocked.step = index;
                }
                err
            })?;
        }
        last = run_step(root, step, timeout).map_err(|err| {
            if steps.len() > 1 {
                GitError::Step(step.label, Box::new(err))
            } else {
                err
            }
        })?;
    }
    Ok((last, warnings))
}

pub(super) fn run_step(root: &Path, step: &Step, timeout: Duration) -> Result<String, GitError> {
    match &step.kind {
        StepKind::Git(args) | StepKind::Read(args) => {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            git_text(root, &args, timeout)
        }
        StepKind::GitOrElse { args, fallback } => {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            match git_text(root, &refs, timeout) {
                Err(GitError::Command(said))
                    if said.contains("unknown revision")
                        || said.contains("ambiguous argument")
                        || said.contains("bad revision") =>
                {
                    let refs: Vec<&str> = fallback.iter().map(String::as_str).collect();
                    git_text(root, &refs, timeout)
                }
                other => other,
            }
        }
        StepKind::Expect { rev, id } => {
            let now = git_text(root, &["rev-parse", "--verify", "--quiet", rev], timeout)
                .unwrap_or_default();
            if now.trim().starts_with(id.as_str()) {
                Ok(String::new())
            } else {
                Err(GitError::Local(lumen_i18n::tr(
                    "git.depth.changed_since_confirm",
                )))
            }
        }
        StepKind::DropStash { id } => {
            let list = git_text(root, &["stash", "list", "--format=%gd %H"], timeout)?;
            let name = list
                .lines()
                .filter_map(|line| line.split_once(' '))
                .find(|(_, commit)| commit.trim() == id)
                .map(|(name, _)| name.to_owned());
            match name {
                Some(name) => git_text(root, &["stash", "drop", &name], timeout),
                None => Err(GitError::Local(lumen_i18n::tr(
                    "git.depth.changed_since_confirm",
                ))),
            }
        }
        StepKind::ForkSync => history::fork_sync(root, timeout),
        StepKind::Paths { args, paths } => run_with_paths(root, args, paths, timeout),
        StepKind::Apply { args, patch } => {
            let file = scratch_path("patch");
            std::fs::write(&file, patch).map_err(|e| {
                GitError::Local(lumen_i18n::tr_with(
                    "korean.msg.cannot_write_the_patch",
                    &[("e", &e)],
                ))
            })?;
            let file_arg = file.to_string_lossy().into_owned();
            let mut full = vec!["apply".to_owned()];
            full.extend(args.iter().cloned());
            full.push(file_arg);
            let refs: Vec<&str> = full.iter().map(String::as_str).collect();
            let out = git_text(root, &refs, timeout);
            let _ = std::fs::remove_file(&file);
            out
        }
    }
}

pub(super) fn run_with_paths(
    root: &Path,
    args: &[String],
    paths: &[String],
    timeout: Duration,
) -> Result<String, GitError> {
    let mut full: Vec<String> = args.to_vec();
    let mut file = None;
    if paths.len() <= INLINE_PATHS {
        full.push("--".to_owned());
        full.extend(paths.iter().cloned());
    } else {
        let list = scratch_path("paths");
        let mut bytes = Vec::new();
        for path in paths {
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(0);
        }
        std::fs::write(&list, bytes).map_err(|e| {
            GitError::Local(lumen_i18n::tr_with(
                "korean.msg.cannot_write_the_path_list",
                &[("e", &e)],
            ))
        })?;
        full.push(format!("--pathspec-from-file={}", list.display()));
        full.push("--pathspec-file-nul".to_owned());
        file = Some(list);
    }
    let refs: Vec<&str> = full.iter().map(String::as_str).collect();
    let out = git_text(root, &refs, timeout);
    if let Some(file) = file {
        let _ = std::fs::remove_file(file);
    }
    out
}

/// First line of what git said, for the status line.
pub(super) fn headline(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or(text);
    lumen_core::textutil::head(line.trim(), 160).to_owned()
}

impl ScmState {
    pub(super) fn staged_count(&self) -> usize {
        self.snapshot
            .as_ref()
            .map_or(0, |s| s.count(ScmArea::Staged))
    }

    pub(super) fn stageable(&self) -> usize {
        self.snapshot.as_ref().map_or(0, |s| {
            s.count(ScmArea::Changes) + s.count(ScmArea::Untracked)
        })
    }

    pub(super) fn conflicts(&self) -> usize {
        self.snapshot
            .as_ref()
            .map_or(0, |s| s.count(ScmArea::Conflicts))
    }

    pub(super) fn message_text(&self) -> String {
        self.message.text().trim().to_owned()
    }
}
