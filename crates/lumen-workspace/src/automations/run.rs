//! Running an automation: bounded shell precheck and run recording.

use super::history::append_run;
use super::schedule::{CatchUp, pending_runs};
use super::store::{find_index, save};
use super::{Automation, AutomationRun, AutomationStore, RunStatus, cursor};
use crate::error::WorkspaceError;
use lumen_core::proc::{self, CaptureLimits, WaitOutcome};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

const RUN_PRECHECK_TIMEOUT_MS: u64 = 5_000;
const RUN_PRECHECK_MAX_OUTPUT_BYTES: usize = 4 * 1024;
const READER_GRACE: Duration = Duration::from_millis(500);
const READER_GRACE_TIMEOUT: Duration = Duration::from_millis(50);

/// Run the automation precheck command, bounded by timeout and output caps.
///
/// An empty precheck succeeds immediately. The command runs via `/bin/sh -lc`
/// on Unix (or `cmd /C` on Windows) with stdin connected to null. Output is
/// read on helper threads so a full pipe cannot deadlock the wait loop.
pub(crate) fn precheck(
    automation: &Automation,
    timeout_ms: u64,
    max_output_bytes: usize,
) -> Result<(), WorkspaceError> {
    let workspace = automation.workspace.trim();
    if !workspace.is_empty() && !Path::new(workspace).is_dir() {
        return Err(format!("automation workspace is not a directory: {workspace}").into());
    }
    let script = automation.precheck.trim();
    if script.is_empty() {
        return Ok(());
    }
    let mut command = proc::shell_command(script);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !workspace.is_empty() {
        command.current_dir(workspace);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("failed to start precheck: {err}"))?;
    let pid = child.id();
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: Duration::from_millis(timeout_ms),
            max_bytes: max_output_bytes,
            grace: READER_GRACE,
            timeout_grace: READER_GRACE_TIMEOUT,
        },
    );
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(pid) {
        proc::kill_groups(&[pgid]);
    }
    #[cfg(not(unix))]
    let _ = pid;
    let status = match captured.outcome {
        WaitOutcome::Exited(status) => status,
        WaitOutcome::TimedOut => {
            return Err(format!("precheck timed out after {timeout_ms}ms").into());
        }
        WaitOutcome::Failed(err) => {
            return Err(format!("failed to wait for precheck: {err}").into());
        }
    };
    if status.success() {
        return Ok(());
    }
    let code_text = match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "terminated by signal".to_string(),
    };
    let stdout_text = String::from_utf8_lossy(&captured.stdout).trim().to_string();
    let stderr_text = String::from_utf8_lossy(&captured.stderr).trim().to_string();
    let output = match (stderr_text.is_empty(), stdout_text.is_empty()) {
        (true, true) => String::new(),
        (false, true) => stderr_text,
        (true, false) => stdout_text,
        (false, false) => format!("{stderr_text}\n{stdout_text}"),
    };
    if output.is_empty() {
        Err(format!("precheck failed ({code_text})").into())
    } else {
        Err(format!("precheck failed ({code_text}): {output}").into())
    }
}

/// Run an automation immediately.
///
/// The precheck uses a 5000 ms timeout and 4 KiB output cap. A failed precheck
/// records a `skipped_precheck` run; success records `ready` with workspace and
/// prompt detail so the caller can launch the prompt. The store is saved and
/// `last_run_unix` updated in both cases.
#[cfg(test)]
pub(crate) fn run_now(
    store: &mut AutomationStore,
    selector: &str,
    data_dir: &Path,
    now_unix: u64,
) -> Result<AutomationRun, String> {
    run_now_with(store, selector, data_dir, now_unix, RUN_PRECHECK_TIMEOUT_MS)
}

/// [`run_now`] with an explicit precheck timeout, so a test can give a slow shell start a wide margin.
#[cfg(test)]
pub(crate) fn run_now_with(
    store: &mut AutomationStore,
    selector: &str,
    data_dir: &Path,
    now_unix: u64,
    timeout_ms: u64,
) -> Result<AutomationRun, String> {
    let automation = begin_run(store, selector)?;
    let outcome =
        precheck(&automation, timeout_ms, RUN_PRECHECK_MAX_OUTPUT_BYTES).map_err(String::from);
    finish_run(store, &automation, outcome, data_dir, now_unix)
}

/// Look up the automation a run will use and take its run lease; the caller then runs `run_precheck`
/// (possibly on a worker thread) and records the result with `finish_run`, which releases the lease.
///
/// Fails when the automation is already running (this process or another window on the same data
/// directory): runs never overlap. A lease left by a crash expires after two minutes.
pub fn begin_run(store: &AutomationStore, selector: &str) -> Result<Automation, String> {
    let index = find_index(store, selector)?;
    let automation = store
        .items
        .get(index)
        .cloned()
        .ok_or_else(|| format!("automation not found: {selector}"))?;
    cursor::take_lease(
        &store.data_dir,
        &automation.id,
        lumen_core::timeutil::now_secs(),
    )?;
    Ok(automation)
}

/// Run the precheck with the standard timeout and output caps.
pub fn run_precheck(automation: &Automation) -> Result<(), String> {
    Ok(precheck(
        automation,
        RUN_PRECHECK_TIMEOUT_MS,
        RUN_PRECHECK_MAX_OUTPUT_BYTES,
    )?)
}

/// Record a finished precheck: update `last_run_unix`, advance the dispatch cursor past the slots this
/// run answers (everything up to now for `skip`/`once`; the oldest missed slot for `all`), save the store,
/// append the run and release the lease.
pub fn finish_run(
    store: &mut AutomationStore,
    automation: &Automation,
    outcome: Result<(), String>,
    data_dir: &Path,
    now_unix: u64,
) -> Result<AutomationRun, String> {
    let (status, detail) = match outcome {
        Ok(()) if automation.fresh_worktree => match create_fresh_worktree(automation, now_unix) {
            Ok((path, branch)) => (
                RunStatus::Ready,
                format!(
                    "workspace={} prompt={} worktree={branch}",
                    path.display(),
                    automation.prompt
                ),
            ),
            Err(err) => (RunStatus::Failed, format!("fresh worktree failed: {err}")),
        },
        Ok(()) => (
            RunStatus::Ready,
            format!(
                "workspace={} prompt={}",
                automation.workspace, automation.prompt
            ),
        ),
        Err(detail) => (RunStatus::SkippedPrecheck, detail),
    };
    store.data_dir = data_dir.to_path_buf();
    let result = record_run(store, automation, status, detail, data_dir, now_unix);
    cursor::release_lease(data_dir, &automation.id);
    result
}

/// The workspace a recorded run launches in: the fresh worktree path from the run detail when
/// one was created, otherwise the automation's configured workspace.
pub fn workspace_for_run(automation: &Automation, detail: &str) -> String {
    let rest = detail
        .strip_prefix("workspace=")
        .or_else(|| detail.split_once(" workspace=").map(|(_, rest)| rest));
    if let Some(rest) = rest {
        let end = rest.find(" prompt=").unwrap_or(rest.len());
        let path = rest[..end].trim();
        if !path.is_empty() {
            return path.to_owned();
        }
    }
    automation.workspace.clone()
}

/// Create a new git worktree next to the automation's repository, on a fresh branch, so every run
/// starts from a clean checkout. Returns the worktree path and branch.
pub(crate) fn create_fresh_worktree(
    automation: &Automation,
    now_unix: u64,
) -> Result<(std::path::PathBuf, String), String> {
    let workspace = Path::new(automation.workspace.trim());
    if !workspace.is_dir() {
        return Err(format!(
            "automation workspace is not a directory: {}",
            automation.workspace
        ));
    }
    let root = crate::worktree_scan::main_checkout(workspace)
        .or_else(|_| crate::worktree_scan::repo_root(workspace))
        .map_err(|err| format!("workspace is not a git repository: {err}"))?;
    let base_id: String = automation
        .id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let base_id = base_id.trim_matches('-').to_string();
    let base_id = if base_id.is_empty() {
        "automation".to_owned()
    } else {
        base_id
    };
    let short_id: String = base_id.chars().take(32).collect();
    for attempt in 0..100_u32 {
        let suffix = if attempt == 0 {
            now_unix.to_string()
        } else {
            format!("{now_unix}-{attempt}")
        };
        let name = format!("{short_id}-{suffix}");
        let branch = format!("automation/{name}");
        if crate::worktree::validate_branch_name(&branch).is_err() {
            continue;
        }
        let spec = crate::worktree_scan::CreateSpec {
            name,
            branch: branch.clone(),
            ..Default::default()
        };
        if let Some(dest) = spec.destination(&root)
            && dest.exists()
        {
            continue;
        }
        match crate::worktree_scan::create(&root, &spec) {
            Ok(path) => return Ok((path, branch)),
            Err(err) => {
                let message = err.to_string();
                if message.contains("already exists") && attempt < 99 {
                    continue;
                }
                return Err(message);
            }
        }
    }
    Err("could not choose a unique worktree name".to_owned())
}

/// Record a run that was skipped for a reason other than the precheck (such as the workspace
/// is sleeping or archived). Advances the dispatch cursor exactly like [`finish_run`] and
/// releases the run lease.
///
/// # Errors
///
/// Returns the store or history write error.
pub fn finish_run_skipped(
    store: &mut AutomationStore,
    automation: &Automation,
    status: RunStatus,
    detail: &str,
    data_dir: &Path,
    now_unix: u64,
) -> Result<AutomationRun, String> {
    store.data_dir = data_dir.to_path_buf();
    let result = record_run(
        store,
        automation,
        status,
        detail.to_owned(),
        data_dir,
        now_unix,
    );
    cursor::release_lease(data_dir, &automation.id);
    result
}

fn record_run(
    store: &mut AutomationStore,
    automation: &Automation,
    status: RunStatus,
    detail: String,
    data_dir: &Path,
    now_unix: u64,
) -> Result<AutomationRun, String> {
    if let Some(item) = store.items.iter_mut().find(|item| item.id == automation.id) {
        let persisted = cursor::cursor(data_dir, &item.id);
        let answered = pending_runs(item, persisted, 0, now_unix).and_then(|pending| {
            let slot = match pending.catch_up {
                CatchUp::All => pending.minutes.first().copied(),
                CatchUp::Skip | CatchUp::Once => Some((now_unix / 60) as i64),
            };
            slot.map(|minute| minute as u64 * 60)
        });
        if let Some(unix) = answered {
            cursor::set_cursor(data_dir, &item.id, unix, true)?;
        }
        item.last_run_unix = Some(now_unix);
    }
    save(store)?;
    let run = AutomationRun {
        automation_id: automation.id.clone(),
        started_unix: now_unix,
        status,
        detail,
    };
    append_run(data_dir, &run)?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::history::history;
    use crate::automations::store::{self, find, load};
    use crate::automations::test_support::{dummy, must_add, temp_dir};
    use std::fs;
    /// Ceiling for a precheck that must succeed: a busy machine can take seconds to start `sh`.
    const PATIENT_MS: u64 = 60_000;

    #[test]
    fn precheck_empty_is_ok() {
        let auto = dummy();
        assert!(precheck(&auto, 1000, 1024).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn precheck_handles_success_failure_output_cap_cwd_and_timeout() {
        let dir = temp_dir("precheck");
        let mut auto = dummy();
        auto.workspace = dir.display().to_string();

        auto.precheck = "exit 0".to_string();
        assert!(precheck(&auto, PATIENT_MS, 1024).is_ok());

        auto.precheck = "printf 'boom-line' >&2; exit 7".to_string();
        let failed = precheck(&auto, PATIENT_MS, 1024);
        assert!(failed.is_err(), "failing precheck should error");
        if let Err(err) = failed {
            let err = err.to_string();
            assert!(err.contains('7'), "missing exit code: {err}");
            assert!(err.contains("boom-line"), "missing stderr: {err}");
        }

        auto.precheck = "printf '0123456789abcdef'; exit 2".to_string();
        let capped = precheck(&auto, PATIENT_MS, 4);
        assert!(capped.is_err(), "failing precheck should error");
        if let Err(err) = capped {
            let err = err.to_string();
            assert!(err.contains("0123"), "missing capped output: {err}");
            assert!(!err.contains("4567"), "output should be capped: {err}");
        }

        assert!(fs::write(dir.join("marker"), "ok").is_ok());
        auto.precheck = "test -f marker".to_string();
        assert!(precheck(&auto, PATIENT_MS, 1024).is_ok());

        // Ten minutes of sleep against a 120 ms timeout: returning at all proves the timeout fires.
        auto.precheck = "sleep 600".to_string();
        let result = precheck(&auto, 120, 1024);
        assert!(result.is_err(), "timeout should error");
        if let Err(err) = result {
            let err = err.to_string();
            assert!(err.contains("timed out"), "unexpected error: {err}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn precheck_rejects_missing_workspace_even_when_script_empty() {
        let mut auto = dummy();
        auto.workspace = "/definitely/missing/automation-workspace".to_string();
        auto.precheck = String::new();
        assert!(precheck(&auto, 100, 1024).is_err());
    }

    #[test]
    fn run_now_skips_precheck_and_appends_history() {
        let dir = temp_dir("run-skip");
        let mut store = load(&dir);
        let auto = must_add(&mut store, "Skip Me", "@daily", "/tmp", "do work", "exit 3");

        let result = run_now_with(&mut store, &auto.id, &dir, 1_700_000_000, PATIENT_MS);
        assert!(result.is_ok(), "run_now should succeed: {result:?}");
        let Ok(run) = result else {
            return;
        };
        assert_eq!(run.automation_id, auto.id);
        assert_eq!(run.started_unix, 1_700_000_000);
        assert_eq!(run.status, RunStatus::SkippedPrecheck);
        assert!(run.detail.contains("exit code 3"));
        assert_eq!(
            find(&store, &auto.id).and_then(|item| item.last_run_unix),
            Some(1_700_000_000)
        );
        let reloaded = load(&dir);
        assert_eq!(
            find(&reloaded, &auto.id).and_then(|item| item.last_run_unix),
            Some(1_700_000_000)
        );

        let runs = history(&dir, 10);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs.first(), Some(&run));

        assert!(run_now_with(&mut store, "missing", &dir, 1_700_000_060, PATIENT_MS).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_now_ready_records_prompt_detail() {
        let dir = temp_dir("run-ready");
        let mut store = load(&dir);
        let workspace = dir.display().to_string();
        let _auto = must_add(
            &mut store,
            "Ready Task",
            "@daily",
            &workspace,
            "ship it",
            "",
        );

        let result = run_now(&mut store, "ready task", &dir, 1_700_000_100);
        assert!(result.is_ok(), "run_now should succeed: {result:?}");
        let Ok(run) = result else {
            return;
        };
        assert_eq!(run.status, RunStatus::Ready);
        assert!(run.detail.contains("ship it"));
        assert!(run.detail.contains(&workspace));
        assert_eq!(run.started_unix, 1_700_000_100);
        assert_eq!(
            load(&dir).items.first().and_then(|item| item.last_run_unix),
            Some(1_700_000_100)
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_returns_parsed_tail() {
        let dir = temp_dir("history");
        let mut store = load(&dir);
        let auto = must_add(&mut store, "History Task", "* * * * *", "/tmp", "p", "");
        for offset in 0..5_u64 {
            let result = run_now(&mut store, &auto.id, &dir, 1_000 + offset * 60);
            assert!(result.is_ok(), "run should succeed");
        }
        let path = dir.join("automations.runs.jsonl");
        let mut content = fs::read_to_string(&path).unwrap_or_default();
        content.push_str("not-json-line\n");
        content.push_str("{\"automation_id\":\"x\"}\n");
        assert!(fs::write(&path, content).is_ok());

        let all = history(&dir, 100);
        assert_eq!(all.len(), 5);
        assert_eq!(all.first().map(|run| run.started_unix), Some(1_000));
        assert_eq!(all.last().map(|run| run.started_unix), Some(1_240));

        let tail = history(&dir, 2);
        assert_eq!(tail.len(), 2);
        assert_eq!(tail.first().map(|run| run.started_unix), Some(1_180));
        assert_eq!(tail.last().map(|run| run.started_unix), Some(1_240));

        assert!(history(&dir, 0).is_empty());
        assert!(history(&dir.join("missing"), 5).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_worktree_option_creates_a_clean_checkout_per_run() {
        let dir = temp_dir("fresh-worktree");
        let repo = dir.join("repo");
        assert!(fs::create_dir_all(&repo).is_ok());
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
                .output()
        };
        let Ok(init) = git(&["init", "-q", "-b", "main"]) else {
            return;
        };
        if !init.status.success() {
            return;
        }
        let _ = fs::write(repo.join("README.md"), "hello\n");
        let _ = git(&["add", "README.md"]);
        let _ = git(&["commit", "-q", "-m", "initial"]);
        let mut store = load(&dir.join("data"));
        let _ = fs::create_dir_all(dir.join("data"));
        let auto = store::add_with_options(
            &mut store,
            "Fresh Task",
            "@daily",
            repo.to_string_lossy().as_ref(),
            "ship it",
            "",
            true,
        );
        assert!(auto.is_ok(), "{auto:?}");
        let Ok(auto) = auto else { return };
        assert!(auto.fresh_worktree);
        let first = run_now(&mut store, &auto.id, &dir.join("data"), 1_700_000_000);
        assert!(first.is_ok(), "{first:?}");
        let Ok(first) = first else { return };
        assert_eq!(first.status, RunStatus::Ready, "{}", first.detail);
        let first_path = workspace_for_run(&auto, &first.detail);
        assert!(
            Path::new(&first_path).join("README.md").is_file(),
            "{first_path}"
        );
        assert!(
            first.detail.contains("worktree=automation/"),
            "{}",
            first.detail
        );
        let second = run_now(&mut store, &auto.id, &dir.join("data"), 1_700_000_060);
        let Ok(second) = second else {
            return;
        };
        let second_path = workspace_for_run(&auto, &second.detail);
        assert_ne!(first_path, second_path);
        assert!(Path::new(&second_path).join("README.md").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_worktree_failure_is_recorded_as_failed() {
        let dir = temp_dir("fresh-fail");
        let mut store = load(&dir);
        let mut auto = must_add(&mut store, "Plain", "@daily", "/tmp", "p", "");
        store.items[0].fresh_worktree = true;
        auto.fresh_worktree = true;
        let run = finish_run(&mut store, &auto, Ok(()), &dir, 1_700_000_000);
        assert!(run.is_ok(), "{run:?}");
        let Ok(run) = run else { return };
        assert_eq!(run.status, RunStatus::Failed);
        assert!(
            run.detail.contains("fresh worktree failed"),
            "{}",
            run.detail
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
