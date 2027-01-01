use super::*;
use crate::git::secrets::{Accepted, Warnings, git_gate};
use lumen_git::scm::operation::{self, Operation};
use lumen_git::scm::{git_text_cancellable, rewrites_work};
use std::sync::atomic::AtomicBool;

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
    Apply {
        args: Vec<String>,
        patch: String,
        /// The file, when one side of the patch is the working tree: it is refused if the
        /// repository has a filter for it that did not run.
        on_disk: Option<String>,
    },
    /// Fail unless `rev` still names the commit `id` that a confirmation was asked about.
    Expect { rev: String, id: String },
    /// Drop the stash whose commit is `id`, wherever it sits in the list now.
    DropStash { id: String },
    /// The person says that they started this unfinished operation.
    OwnOperation(Box<Operation>),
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

impl ScmOp {
    /// Whether a step runs with no deadline, so that the person can cancel it.
    pub(crate) fn can_cancel(&self) -> bool {
        self.steps.iter().any(|step| rewrites(&step.kind))
    }
}

fn rewrites(kind: &StepKind) -> bool {
    match kind {
        StepKind::Git(args) | StepKind::Paths { args, .. } => {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            rewrites_work(&args)
        }
        StepKind::DropStash { .. } => true,
        _ => false,
    }
}

/// The newest stash, as commit and subject.
fn newest_stash(root: &Path, timeout: Duration) -> Option<String> {
    let args = ["stash", "list", "-1", "--format=%H %gs"];
    git_text(root, &args, timeout)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// `err`, naming a stash that appeared while the command ran and how to get it back: a hook
/// that was cut off may hold the person's edits there.
fn naming_new_stash(err: GitError, before: Option<&str>, now: Option<&str>) -> GitError {
    match now.filter(|now| Some(*now) != before) {
        Some(stash) => {
            let (id, subject) = stash.split_once(' ').unwrap_or((stash, ""));
            let note = lumen_i18n::tr_with(
                "git.cancel.stash_left",
                &[
                    ("subject", &subject),
                    ("id", &lumen_core::textutil::head(id, 12)),
                ],
            );
            GitError::Local(format!("{err}\n{note}"))
        }
        None => err,
    }
}

/// The panel's queue of operations; the head one is running.
#[derive(Debug, Default)]
pub(crate) struct OpQueue {
    pub(crate) waiting: VecDeque<ScmOp>,
    pub(crate) running: bool,
    /// Set to stop the running operation, when it can be stopped.
    pub(crate) cancel: Option<std::sync::Arc<AtomicBool>>,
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
/// step passes the secret gate first, and one that goes on with an unfinished operation the check
/// of who started it.
pub(crate) fn run_steps(
    root: &Path,
    steps: &[Step],
    timeout: Duration,
    accepted: &Accepted,
    cancel: &AtomicBool,
    data_dir: &Path,
) -> Result<(String, Warnings), GitError> {
    let stash_before = steps
        .iter()
        .any(|step| rewrites(&step.kind))
        .then(|| newest_stash(root, timeout));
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
        let ran = match &step.kind {
            StepKind::Git(args) => {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                let started = operation::before(root, &args, data_dir)?;
                let ran = if rewrites(&step.kind) {
                    git_text_cancellable(root, &args, cancel)
                } else {
                    git_text(root, &args, timeout)
                };
                operation::after(root, &args, data_dir, &started);
                ran
            }
            StepKind::OwnOperation(shown) => {
                operation::confirm(root, shown, data_dir).map(|()| String::new())
            }
            _ => run_step(root, step, timeout),
        };
        last = ran.map_err(|err| {
            let err = if cancel.load(Ordering::SeqCst) {
                GitError::Local(lumen_i18n::tr("git.cancel.stopped"))
            } else {
                err
            };
            let err = match &stash_before {
                Some(before) => naming_new_stash(
                    err,
                    before.as_deref(),
                    newest_stash(root, timeout).as_deref(),
                ),
                None => err,
            };
            if steps.len() > 1 {
                GitError::Step(step.label, Box::new(err))
            } else {
                err
            }
        })?;
        if cancel.load(Ordering::SeqCst) {
            break;
        }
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
        // Needs the data folder: [`run_steps`] does it.
        StepKind::OwnOperation(_) => Ok(String::new()),
        StepKind::Paths { args, paths } => run_with_paths(root, args, paths, timeout),
        StepKind::Apply {
            args,
            patch,
            on_disk,
        } => {
            // The attributes may have changed since the diff was read.
            if on_disk
                .as_deref()
                .is_some_and(|path| lumen_common::proc::is_read_unfiltered(root, path))
            {
                return Err(GitError::Local(lumen_i18n::tr("git.filter.whole_file")));
            }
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

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, reason = "a failed expect is a failed test")]
mod tests {
    use super::*;
    use lumen_common::testutil::{TestDir, git, init_repo};
    use std::os::unix::fs::PermissionsExt as _;

    fn repo_with_hook(name: &str, hook: &str) -> (TestDir, PathBuf) {
        let dir = TestDir::with_prefix("lumen-scm-hook", name);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).expect("folder");
        std::fs::write(repo.join("a.txt"), "a\n").expect("file");
        init_repo(&repo);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "init"]);
        let path = repo.join(".git/hooks/pre-commit");
        std::fs::create_dir_all(repo.join(".git/hooks")).expect("hooks");
        std::fs::write(&path, format!("#!/bin/sh\n{hook}\n")).expect("hook");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
        std::fs::write(repo.join("a.txt"), "staged\n").expect("edit");
        git(&repo, &["add", "a.txt"]);
        (dir, repo)
    }

    fn commit() -> [Step; 1] {
        [git_step("Commit", &["commit", "-m", "x"])]
    }

    #[test]
    fn a_hook_longer_than_the_read_deadline_still_commits() {
        let (_dir, repo) = repo_with_hook("slow", "sleep 2");
        let cancel = AtomicBool::new(false);
        let ran = run_steps(
            &repo,
            &commit(),
            Duration::from_secs(1),
            &Accepted::default(),
            &cancel,
            &repo.join("data"),
        );
        assert!(ran.is_ok(), "{:?}", ran.err().map(|e| e.to_string()));
    }

    #[test]
    fn cancel_lets_the_hook_clean_up_and_names_the_stash_it_left() {
        let hook = "trap 'touch trapped; exit 1' TERM\n\
                    echo unstaged >> a.txt\n\
                    git stash push -q --keep-index -m hook-backup\n\
                    touch ready\n\
                    sleep 30 & wait";
        let (_dir, repo) = repo_with_hook("cancel", hook);
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let (flag, ready) = (std::sync::Arc::clone(&cancel), repo.join("ready"));
        let presser = std::thread::spawn(move || {
            for _ in 0..600 {
                if ready.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            flag.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        let said = run_steps(
            &repo,
            &commit(),
            Duration::from_secs(30),
            &Accepted::default(),
            &cancel,
            &repo.join("data"),
        )
        .err()
        .map(|err| err.to_string())
        .expect("cancelled");
        presser.join().expect("presser");
        assert!(started.elapsed() < Duration::from_secs(20), "{said}");
        assert!(repo.join("trapped").exists(), "no SIGTERM reached the hook");
        assert!(
            said.contains("hook-backup") && said.contains("git stash apply"),
            "{said}"
        );
    }

    #[test]
    fn reads_keep_their_deadline_and_writes_do_not() {
        for args in [
            &["commit", "-m", "x"][..],
            &["-c", "core.editor=true", "rebase", "--continue"],
            &["stash", "push"],
            &["cherry-pick", "abc"],
        ] {
            assert!(rewrites_work(args), "{args:?}");
        }
        for args in [
            &["status"][..],
            &["stash", "list"],
            &["log", "--grep", "merge"],
        ] {
            assert!(!rewrites_work(args), "{args:?}");
        }
    }
}
