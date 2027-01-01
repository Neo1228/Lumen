//! The worker thread that creates worktrees.

use super::*;
use crate::inbox::WorktreeNotice;
use lumen_workspace::WorkspaceError;

/// The status line naming a new worktree and its branch.
pub(crate) fn worktree_status(name: &str, branch: &str) -> StatusMessage {
    StatusMessage::info(lumen_i18n::tr_args(
        "state.msg.worktree_name_branch",
        &[
            (
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            ),
            (
                "branch",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&branch)),
            ),
        ],
    ))
}

/// One line of setup output into the dialog log, error output marked.
pub(crate) fn log_output(log: &Mutex<SetupLog>, stream: HookStream, line: &str) {
    if let Ok(mut log) = log.lock() {
        if stream == HookStream::Stderr {
            log.push(&format!("! {line}"));
        } else {
            log.push(line);
        }
    }
}

/// Fetch the base before branching from it. A failed fetch (offline, no access) still creates
/// the worktree, from the local base: the returned warning says so.
pub(crate) fn fetch_first(root: &Path, spec: &mut CreateSpec) -> Option<String> {
    if !std::mem::take(&mut spec.fetch) || !worktree_scan::has_remote(root) {
        return None;
    }
    let wanted = if spec.base.trim().is_empty() {
        worktree_scan::default_base(root)
    } else {
        spec.base.trim().to_owned()
    };
    match worktree_scan::fetch_base(root, &wanted) {
        Ok(fetched) => {
            spec.base = fetched;
            None
        }
        Err(err) => Some(lumen_i18n::tr_with(
            "review_loop.create.fetch_failed",
            &[("base", &wanted), ("err", &err.to_string())],
        )),
    }
}

/// Fetch the base and make the worktree. Cancel ends either, and a worktree that was not
/// finished is removed again; what could not be removed is named.
fn check_out(
    root: &Path,
    spec: &mut CreateSpec,
    cancel: &Arc<AtomicBool>,
) -> Result<(PathBuf, Option<String>), String> {
    let asked = Arc::clone(cancel);
    let (warning, made) = worktree_scan::cancellable(
        move || asked.load(Ordering::SeqCst),
        || {
            let warning = fetch_first(root, spec);
            (warning, worktree_scan::create(root, spec))
        },
    );
    made.map(|path| (path, warning))
        .map_err(|error| match error {
            WorkspaceError::NotRemoved { reason, left } => lumen_i18n::tr_with(
                "newws.not_removed",
                &[("items", &left.join(", ")), ("err", &reason)],
            ),
            _ if cancel.load(Ordering::SeqCst) => lumen_i18n::tr_source("Setup cancelled"),
            other => other.to_string(),
        })
}

/// Worker half: create the worktree, then run the trusted setup hooks and repository setup
/// script inside it, streaming their output into the dialog log.
pub(crate) fn create_worker(
    root: &Path,
    spec: &CreateSpec,
    run_setup: bool,
    data_dir: &Path,
    progress: &Mutex<String>,
    log: &Mutex<SetupLog>,
    cancel: &Arc<AtomicBool>,
) -> Result<Created, String> {
    let cancelled = lumen_i18n::tr_source("Setup cancelled");
    let say = |text: &str| {
        if let Ok(mut slot) = progress.lock() {
            text.clone_into(&mut slot);
        }
    };
    let push = |line: &str| {
        if let Ok(mut log) = log.lock() {
            log.push(line);
        }
    };
    let initial = if spec.fetch {
        lumen_i18n::tr("korean.msg.fetching_the_base_ref_and_creating_the_w")
    } else {
        lumen_i18n::tr("korean.msg.creating_the_worktree")
    };
    say(&initial);
    push(&initial);
    let mut spec = spec.clone();
    let mut warnings = Vec::new();
    let (path, warning) = check_out(root, &mut spec, cancel)?;
    if let Some(warning) = warning {
        push(&warning);
        warnings.push(warning);
    }
    let spec = &spec;
    push(&lumen_i18n::tr("korean.msg.worktree_created"));
    if !run_setup {
        return Ok(Created::one(path, warnings));
    }
    if cancel.load(Ordering::SeqCst) {
        push(&cancelled);
        warnings.push(cancelled);
        return Ok(Created::one(path, warnings));
    }
    let payload = serde_json::json!({
        "event": SETUP_EVENT,
        "workspace": path.to_string_lossy(),
        "repository": root.to_string_lossy(),
        "branch": spec.branch,
    })
    .to_string();
    let env = lumen_workspace::worktree_env::env_for(data_dir, &path);
    let hooks = hooks::event_hooks(data_dir, root, SETUP_EVENT);
    if !hooks.is_empty() {
        say(&lumen_i18n::tr("korean.msg.running_setup_hooks"));
        push(&lumen_i18n::tr_source("Running setup hooks"));
        let mut sink = |stream, line: &str| log_output(log, stream, line);
        for outcome in hooks::run_commands_streaming(
            &path,
            SETUP_EVENT,
            &payload,
            &env,
            &hooks,
            cancel,
            &mut sink,
        ) {
            if !outcome.ok {
                warnings.push(outcome.failure_line());
            }
        }
        if cancel.load(Ordering::SeqCst) {
            push(&cancelled);
            warnings.push(cancelled.clone());
        }
    }
    let settings = repo_config::load(root);
    let script = settings.setup_script.trim().to_owned();
    if !script.is_empty() {
        if cancel.load(Ordering::SeqCst) {
            if !warnings.contains(&cancelled) {
                warnings.push(cancelled);
            }
        } else if let Some(trusted) = repo_config::load_trusted(data_dir, root) {
            let script = trusted.setup_script.trim().to_owned();
            if !script.is_empty() {
                say(&lumen_i18n::tr(
                    "korean.msg.running_the_repository_setup_script",
                ));
                push(&format!("$ {script}"));
                let mut sink = |stream, line: &str| log_output(log, stream, line);
                let outcome = hooks::run_shell_streaming(
                    &hooks::Script {
                        cwd: &path,
                        command: &script,
                        env: &env,
                    },
                    SETUP_EVENT,
                    &payload,
                    trusted.setup_timeout(),
                    cancel,
                    &mut sink,
                );
                if !outcome.ok {
                    warnings.push(outcome.failure_line());
                }
                if cancel.load(Ordering::SeqCst) {
                    push(&cancelled);
                    warnings.push(cancelled);
                }
            }
        } else {
            let line = lumen_i18n::tr("korean.msg.repository_setup_script_skipped_lumen_re");
            push(&line);
            warnings.push(lumen_i18n::tr_with(
                "korean.msg.trust_it_in_settings_repository",
                &[("line", &line)],
            ));
        }
    }
    if warnings.is_empty() {
        push(&lumen_i18n::tr("korean.msg.setup_finished"));
    } else {
        push("Setup finished with warnings");
    }
    Ok(Created::one(path, warnings))
}

/// The workspace to open after creating a task: its first ready repository. A task where nothing
/// could be created is forgotten, so the dialog can simply be corrected and submitted again.
pub(crate) fn task_result(data_dir: &Path, report: task_group::Report) -> Result<Created, String> {
    let mut warnings: Vec<String> = report
        .warnings
        .iter()
        .map(|(label, warning)| format!("{label}: {warning}"))
        .collect();
    let mut failures = Vec::new();
    for member in &report.group.members {
        if let task_group::MemberState::Failed(reason) = &member.state {
            failures.push(format!("{}: {reason}", member.label));
        }
    }
    let Some(path) = report
        .group
        .members
        .iter()
        .find(|member| member.ready())
        .map(|member| member.path.clone())
    else {
        task_group::forget(data_dir, &report.group.name).map_err(|err| err.to_string())?;
        return Err(if failures.is_empty() {
            lumen_i18n::tr_source("Setup cancelled")
        } else {
            failures.join(" · ")
        });
    };
    warnings.extend(failures);
    Ok(Created {
        path,
        warnings,
        incomplete: (!report.group.complete()).then_some(report.group.name),
    })
}

/// Create the worktrees a task still misses, with the same setup as at first.
pub(crate) fn resume_task(
    data_dir: &Path,
    name: &str,
    notice: &WorktreeNotice,
) -> Result<(TaskGroup, Vec<(String, String)>), String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = Mutex::new(String::new());
    let log = Mutex::new(SetupLog::default());
    let report = task_group::run(
        data_dir,
        name,
        lumen_common::host::home_dir().as_deref(),
        &cancel,
        &mut |member, spec| {
            create_worker(&member.repo, spec, true, data_dir, &progress, &log, &cancel).map(
                |created| {
                    notice.created(&member.repo, &created.path, &spec.branch);
                    Made {
                        path: created.path,
                        warnings: created.warnings,
                    }
                },
            )
        },
    )
    .map_err(|err| err.to_string())?;
    Ok((report.group, report.warnings))
}

/// A planning problem in the user's language.
pub(crate) fn problem_text(problem: &Problem) -> String {
    use lumen_i18n::{Arg, tr, tr_args};
    let text = match &problem.kind {
        ProblemKind::Count => tr("task.problem.count"),
        ProblemKind::Name => tr("task.problem.name"),
        ProblemKind::TaskExists => tr("task.problem.exists"),
        ProblemKind::Remote => tr("task.problem.remote"),
        ProblemKind::NotGit => tr("task.dialog.not_git"),
        ProblemKind::Duplicate => tr("task.problem.duplicate"),
        ProblemKind::BranchExists(branch) => tr_args(
            "task.problem.branch_exists",
            &[("branch", Arg::Str(branch))],
        ),
        ProblemKind::FolderExists(path) => tr_args(
            "task.problem.folder_exists",
            &[("path", Arg::Str(&path.display().to_string()))],
        ),
        ProblemKind::FolderShared(path) => tr_args(
            "task.problem.folder_shared",
            &[("path", Arg::Str(&path.display().to_string()))],
        ),
        ProblemKind::Invalid(reason) => lumen_i18n::error_text::localize(reason),
    };
    if problem.label.is_empty() {
        text
    } else {
        format!("{}: {text}", problem.label)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use lumen_common::testutil::{TestDir, git, init_repo};

    use super::*;

    #[test]
    fn cancel_ends_the_checkout_and_removes_what_it_made() {
        let dir = TestDir::new("create-cancel");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        std::fs::write(repo.join("a.txt"), "a").expect("file");
        std::fs::write(repo.join(".gitattributes"), "*.txt filter=slow").expect("attributes");
        init_repo(&repo);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        git(&repo, &["config", "filter.slow.smudge", "sleep 5; cat"]);
        let mut spec = CreateSpec {
            name: "slow".to_owned(),
            branch: "slow".to_owned(),
            ..CreateSpec::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let later = Arc::clone(&cancel);
        let timer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            later.store(true, Ordering::SeqCst);
        });
        let made = check_out(&repo, &mut spec, &cancel);
        timer.join().expect("timer");
        assert_eq!(
            made.expect_err("cancelled"),
            lumen_i18n::tr_source("Setup cancelled")
        );
        assert!(!spec.destination(&repo).expect("destination").exists());
        assert_eq!(worktree_scan::list(&repo).expect("list").len(), 1);
    }
}
