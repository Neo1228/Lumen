//! Argument parsing, queueing and git worktree behaviour of the headless commands.

use std::path::PathBuf;

use serde_json::json;

use lumen_companion::cli_queue::{self, CliRequest};

use super::worktree::{parse_worktree_porcelain, validate_worktree_name};
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Result<Self, String> {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("lumen-cli-{tag}-{}-{counter}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

#[test]
fn help_lists_every_command_without_trailing_periods() {
    let help = help_text();
    for command in [
        "status",
        "sessions",
        "ask",
        "session send",
        "file open",
        "plugin new",
        "plugin validate",
        "plugin install",
        "worktree list",
        "worktree create",
        "remote",
        "companion",
        "version",
        "help",
    ] {
        assert!(help.contains(command), "help is missing `{command}`");
    }
    for line in help.lines().filter(|line| !line.trim().is_empty()) {
        assert!(!line.ends_with('.'), "trailing period: {line}");
    }
    assert!(help.starts_with("Usage: lumen"));
    assert_eq!(run_with_data_dir(&strings(&["help"]), None), Ok(0));
    assert_eq!(run_with_data_dir(&strings(&["--help"]), None), Ok(0));
    for flag in ["version", "--version", "-V"] {
        assert_eq!(run_with_data_dir(&strings(&[flag]), None), Ok(0), "{flag}");
    }
}

#[test]
fn unknown_command_points_to_help() {
    let err = run_with_data_dir(&strings(&["bogus"]), None).unwrap_err();
    assert_eq!(err, "unknown command 'bogus'. Try: lumen help");
}

#[test]
fn argument_errors_are_usage_errors() {
    let data = TempDir::new("arg-errors").expect("temp dir");
    for args in [
        &["status", "--bogus"][..],
        &["sessions", "extra"][..],
        &["worktree"][..],
        &["worktree", "nope"][..],
        &["file"][..],
        &["file", "open"][..],
        &["file", "open", "a", "b"][..],
        &["session"][..],
    ] {
        let err = run_with_data_dir(&strings(args), Some(&data.0)).unwrap_err();
        assert!(
            err.starts_with("error: invalid_argument:") || err.starts_with("unknown"),
            "{args:?} -> {err}"
        );
        assert!(!err.contains("..."), "{err}");
    }
    let err = run_with_data_dir(&[], None).unwrap_err();
    assert!(
        err.starts_with("usage: lumen") && !err.contains("..."),
        "{err}"
    );
    assert_eq!(
        run_with_data_dir(&strings(&["status", "--json"]), Some(&data.0)),
        Ok(0)
    );
}

#[test]
fn ask_rejects_missing_workspace_value() {
    let data = TempDir::new("ask-missing-ws").expect("temp dir");
    let result = run_with_data_dir(&strings(&["ask", "--workspace"]), Some(&data.0));
    assert!(result.is_err(), "missing --workspace value must error");
    let result = run_with_data_dir(
        &strings(&["ask", "--workspace", "--json", "hello"]),
        Some(&data.0),
    );
    match result {
        Ok(_) => {}
        Err(err) => assert!(err.contains("workspace"), "unexpected error: {err}"),
    }
}

#[test]
fn porcelain_parse_handles_branch_detached_and_flags() {
    let output = "worktree /repo\nHEAD 1111\nbranch refs/heads/main\n\nworktree /repo/.worktrees/feat\nHEAD 2222\nbranch refs/heads/feat\nlocked busy\nprunable gone\n\nworktree /repo/bare\nHEAD 3333\ndetached\nbare\n";
    let entries = parse_worktree_porcelain(output);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].path, "/repo");
    assert_eq!(entries[0].head, "1111");
    assert_eq!(entries[0].branch.as_deref(), Some("main"));
    assert!(!entries[0].detached);
    assert_eq!(entries[1].branch.as_deref(), Some("feat"));
    assert!(entries[1].locked);
    assert!(entries[1].prunable);
    assert!(entries[2].detached);
    assert!(entries[2].bare);
    assert_eq!(entries[2].branch, None);
    assert_eq!(entries[2].to_json()["detached"], json!(true));
}

#[test]
fn worktree_name_validation_rejects_traversal() {
    assert!(validate_worktree_name("feat-1").is_ok());
    assert!(validate_worktree_name("a.b_c").is_ok());
    assert!(validate_worktree_name("").is_err());
    assert!(validate_worktree_name("..").is_err());
    assert!(validate_worktree_name("a..b").is_err());
    assert!(validate_worktree_name("../x").is_err());
    assert!(validate_worktree_name("a/b").is_err());
    assert!(validate_worktree_name("-bad").is_err());
    assert!(validate_worktree_name(&"a".repeat(65)).is_err());
}

#[test]
fn session_send_enqueues_prompt() -> Result<(), String> {
    let workspace = TempDir::new("ws-send")?;
    let data = TempDir::new("data-send")?;
    let workspace_string = workspace.0.to_string_lossy().into_owned();
    let code = run_with_data_dir(
        &strings(&[
            "session",
            "send",
            "hello",
            "desktop",
            "--workspace",
            &workspace_string,
            "--json",
        ]),
        Some(&data.0),
    )?;
    if code != 0 {
        return Err(format!("unexpected exit code {code}"));
    }
    let taken = cli_queue::take_all(&data.0);
    if taken.len() != 1 {
        return Err(format!("expected 1 queued request, got {}", taken.len()));
    }
    match &taken[0] {
        CliRequest::SendPrompt {
            text,
            workspace,
            session: _,
        } => {
            if text != "hello desktop" {
                return Err(format!("prompt mismatch: {text}"));
            }
            if workspace.is_none() {
                return Err("workspace missing".into());
            }
        }
        other => return Err(format!("unexpected request: {other:?}")),
    }
    Ok(())
}

#[test]
fn file_open_reads_inside_workspace_and_rejects_outside() -> Result<(), String> {
    let workspace = TempDir::new("ws-file")?;
    let data = TempDir::new("data-file")?;
    let outside = TempDir::new("ws-outside")?;
    std::fs::write(workspace.0.join("a.txt"), "one\ntwo\n").map_err(|e| e.to_string())?;
    std::fs::write(outside.0.join("secret.txt"), "nope").map_err(|e| e.to_string())?;
    let workspace_string = workspace.0.to_string_lossy().into_owned();
    let code = run_with_data_dir(
        &strings(&[
            "file",
            "open",
            "a.txt",
            "--workspace",
            &workspace_string,
            "--json",
        ]),
        Some(&data.0),
    )?;
    if code != 0 {
        return Err(format!("unexpected exit code {code}"));
    }
    let taken = cli_queue::take_all(&data.0);
    if taken.len() != 1 {
        return Err("open file not queued".into());
    }
    let outside_file = outside.0.join("secret.txt");
    let outside_string = outside_file.to_string_lossy().into_owned();
    let result = run_with_data_dir(
        &strings(&[
            "file",
            "open",
            &outside_string,
            "--workspace",
            &workspace_string,
        ]),
        Some(&data.0),
    );
    if result.is_ok() {
        return Err("outside workspace should be rejected".into());
    }
    std::fs::write(workspace.0.join("bad.bin"), [0xff, 0xfe, 0xfd]).map_err(|e| e.to_string())?;
    let result = run_with_data_dir(
        &strings(&["file", "open", "bad.bin", "--workspace", &workspace_string]),
        Some(&data.0),
    );
    if result.is_ok() {
        return Err("non-utf8 should be rejected".into());
    }
    Ok(())
}

#[test]
fn file_open_queue_failure_still_returns_content() -> Result<(), String> {
    let workspace = TempDir::new("ws-queue-fail")?;
    std::fs::write(workspace.0.join("a.txt"), "hello").map_err(|e| e.to_string())?;
    let data = TempDir::new("data-queue-fail")?;
    // Make the data dir path a regular file so enqueue must fail.
    let blocked = data.0.join("blocked");
    std::fs::write(&blocked, "file").map_err(|e| e.to_string())?;
    let workspace_string = workspace.0.to_string_lossy().into_owned();
    let code = run_with_data_dir(
        &strings(&["file", "open", "a.txt", "--workspace", &workspace_string]),
        Some(&blocked),
    )?;
    if code != 0 {
        return Err(format!("unexpected exit code {code}"));
    }
    Ok(())
}

#[test]
fn worktree_create_and_list_with_git() -> Result<(), String> {
    let probe = std::process::Command::new("git").arg("--version").output();
    assert!(probe.is_ok(), "git must be installed to run this test");
    let repo = TempDir::new("wt-repo")?;
    let data = TempDir::new("wt-data")?;
    std::fs::write(repo.0.join("README.md"), "hi\n").map_err(|e| e.to_string())?;
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "test@host.invalid"],
        vec!["config", "user.name", "Test"],
        vec!["add", "README.md"],
        vec!["commit", "-q", "-m", "init"],
    ] {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo.0)
            .args(&args)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("git {args:?} failed"));
        }
    }
    let repo_string = repo.0.to_string_lossy().into_owned();
    let code = run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "feat-one",
            "--branch",
            "feat-one",
            "--json",
        ]),
        Some(&data.0),
    )?;
    if code != 0 {
        return Err(format!("unexpected exit code {code}"));
    }
    let code = run_with_data_dir(
        &strings(&["worktree", "list", "--repo", &repo_string, "--json"]),
        Some(&data.0),
    )?;
    if code != 0 {
        return Err(format!("unexpected exit code {code}"));
    }
    let created = sibling(&repo.0, "feat-one");
    let _cleanup = RemoveOnDrop(created.clone());
    if !created.is_dir() {
        return Err(format!("worktree not created at {}", created.display()));
    }
    if !repo.0.join(".worktrees").exists() {
        let status = git_out(&repo.0, &["status", "--porcelain"])?;
        if !status.trim().is_empty() {
            return Err(format!(
                "the repository is not clean after create:\n{status}"
            ));
        }
    } else {
        return Err("the worktree must not live inside the repository".into());
    }
    let bad = run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "../escape",
        ]),
        Some(&data.0),
    );
    if bad.is_ok() {
        return Err("traversal name should fail".into());
    }
    let not_git = TempDir::new("wt-notgit")?;
    let not_git_string = not_git.0.to_string_lossy().into_owned();
    let list = run_with_data_dir(
        &strings(&["worktree", "list", "--repo", &not_git_string]),
        Some(&data.0),
    );
    if list.is_ok() {
        return Err("non-git repo should fail".into());
    }
    Ok(())
}

#[test]
fn ask_rejects_unknown_flags_instead_of_sending_them_as_prompt_text() {
    let data = TempDir::new("ask-unknown-flag").expect("temp dir");
    for args in [
        &["ask", "--jsno", "hi"][..],
        &["run", "-x", "hi"][..],
        &["send", "hi", "--bogus"][..],
    ] {
        let err = run_with_data_dir(&strings(args), Some(&data.0)).unwrap_err();
        assert!(
            err.starts_with("error: invalid_argument: unknown flag"),
            "{args:?} -> {err}"
        );
    }
}

/// `<repo>-<name>` next to `repo`, where the app's `/worktree new` puts a worktree too.
fn sibling(repo: &Path, name: &str) -> PathBuf {
    let repo_name = repo.file_name().and_then(|n| n.to_str()).unwrap_or("repo");
    repo.with_file_name(format!("{repo_name}-{name}"))
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git_out(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn init_repo(tag: &str) -> Result<TempDir, String> {
    let repo = TempDir::new(tag)?;
    std::fs::write(repo.0.join("README.md"), "hi\n").map_err(|e| e.to_string())?;
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "test@host.invalid"],
        &["config", "user.name", "Test"],
        &["add", "README.md"],
        &["commit", "-q", "-m", "init"],
    ] {
        git_out(&repo.0, args)?;
    }
    Ok(repo)
}

#[test]
fn worktree_create_uses_repo_settings_sparse_setup_and_globs() -> Result<(), String> {
    let repo = init_repo("wt-settings")?;
    let data = TempDir::new("wt-settings-data")?;
    std::fs::create_dir_all(repo.0.join("docs")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(repo.0.join("src")).map_err(|e| e.to_string())?;
    std::fs::write(repo.0.join("docs/guide.md"), "guide\n").map_err(|e| e.to_string())?;
    std::fs::write(repo.0.join("src/lib.rs"), "pub fn x() {}\n").map_err(|e| e.to_string())?;
    git_out(&repo.0, &["add", "."])?;
    git_out(&repo.0, &["commit", "-q", "-m", "dirs"])?;
    std::fs::write(repo.0.join(".env.local"), "A=1\n").map_err(|e| e.to_string())?;
    std::fs::create_dir_all(repo.0.join(".lumen")).map_err(|e| e.to_string())?;
    let config = r#"{"defaultBase":"main","setupScript":"printf done > setup-marker","setupTimeoutSeconds":30,"includeGlobs":[".env*"],"sparsePresets":[{"name":"Docs","paths":["docs"]}]}"#;
    std::fs::write(repo.0.join(".lumen/repo.json"), config).map_err(|e| e.to_string())?;
    let pending = lumen_workspace::repo_config::pending_trust(&data.0, &repo.0)
        .ok_or("settings not pending")?;
    lumen_workspace::repo_config::trust(&data.0, &pending).map_err(|e| e.to_string())?;
    let repo_string = repo.0.to_string_lossy().into_owned();
    run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "settings-one",
            "--sparse",
            "Docs",
            "--json",
        ]),
        Some(&data.0),
    )?;
    let created = sibling(&repo.0, "settings-one");
    let _cleanup = RemoveOnDrop(created.clone());
    if !created.join("docs/guide.md").exists() {
        return Err("sparse preset did not check out docs".into());
    }
    if created.join("src/lib.rs").exists() {
        return Err("sparse preset checked out src".into());
    }
    if std::fs::read_to_string(created.join(".env.local"))
        .ok()
        .as_deref()
        != Some("A=1\n")
    {
        return Err("include glob did not copy .env.local".into());
    }
    if std::fs::read_to_string(created.join("setup-marker"))
        .ok()
        .as_deref()
        != Some("done")
    {
        return Err("trusted setup script did not run".into());
    }
    Ok(())
}

#[test]
fn worktree_sleep_archive_settings_and_trust_round_trip() -> Result<(), String> {
    let repo = init_repo("wt-state")?;
    let data = TempDir::new("wt-state-data")?;
    let repo_string = repo.0.to_string_lossy().into_owned();
    run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "rest-one",
            "--json",
        ]),
        Some(&data.0),
    )?;
    let created = sibling(&repo.0, "rest-one");
    let _cleanup = RemoveOnDrop(created.clone());
    run_with_data_dir(
        &strings(&[
            "worktree",
            "sleep",
            "--repo",
            &repo_string,
            "--name",
            "rest-one",
            "--json",
        ]),
        Some(&data.0),
    )?;
    if lumen_state::hidden_kind_for(&data.0, &created) != Some(lumen_state::HiddenKind::Sleeping) {
        return Err("sleep did not record the workspace".into());
    }
    run_with_data_dir(
        &strings(&[
            "worktree",
            "archive",
            "--repo",
            &repo_string,
            "--name",
            "rest-one",
        ]),
        Some(&data.0),
    )?;
    if lumen_state::hidden_kind_for(&data.0, &created) != Some(lumen_state::HiddenKind::Archived) {
        return Err("archive did not record the workspace".into());
    }
    run_with_data_dir(
        &strings(&[
            "worktree",
            "sleep",
            "--repo",
            &repo_string,
            "--name",
            "rest-one",
            "--wake",
        ]),
        Some(&data.0),
    )?;
    if lumen_state::hidden_kind_for(&data.0, &created).is_some() {
        return Err("wake did not clear the mark".into());
    }
    run_with_data_dir(
        &strings(&[
            "worktree",
            "settings",
            "--repo",
            &repo_string,
            "--base",
            "develop",
            "--setup-script",
            "printf x",
            "--setup-timeout",
            "120",
            "--include-globs",
            "*.env, config/{a,b}.toml",
            "--json",
        ]),
        Some(&data.0),
    )?;
    let settings = lumen_workspace::repo_config::load(&repo.0);
    if settings.default_base != "develop"
        || settings.setup_script != "printf x"
        || settings.setup_timeout_seconds != 120
        || settings.include_globs != ["*.env", "config/{a,b}.toml"]
    {
        return Err(format!("settings mismatch: {settings:?}"));
    }
    run_with_data_dir(
        &strings(&["worktree", "trust", "--repo", &repo_string, "--json"]),
        Some(&data.0),
    )?;
    if lumen_workspace::repo_config::load_trusted(&data.0, &repo.0).is_none() {
        return Err("trust did not grant the settings file".into());
    }
    run_with_data_dir(
        &strings(&[
            "worktree",
            "trust",
            "--repo",
            &repo_string,
            "--untrust",
            "--json",
        ]),
        Some(&data.0),
    )?;
    if lumen_workspace::repo_config::load_trusted(&data.0, &repo.0).is_some() {
        return Err("untrust did not withdraw the grant".into());
    }
    Ok(())
}

#[test]
fn worktree_create_copies_worktreeinclude_files() -> Result<(), String> {
    let repo = init_repo("wt-include")?;
    let data = TempDir::new("wt-include-data")?;
    std::fs::write(repo.0.join(".env"), "KEY=1\n").map_err(|e| e.to_string())?;
    std::fs::create_dir_all(repo.0.join("cfg")).map_err(|e| e.to_string())?;
    std::fs::write(repo.0.join("cfg/local.toml"), "x = 1\n").map_err(|e| e.to_string())?;
    std::fs::write(repo.0.join(".worktreeinclude"), ".env\ncfg\n").map_err(|e| e.to_string())?;
    let repo_string = repo.0.to_string_lossy().into_owned();
    run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "inc",
        ]),
        Some(&data.0),
    )?;
    let created = sibling(&repo.0, "inc");
    let _cleanup = RemoveOnDrop(created.clone());
    assert_eq!(
        std::fs::read_to_string(created.join(".env"))
            .ok()
            .as_deref(),
        Some("KEY=1\n")
    );
    assert_eq!(
        std::fs::read_to_string(created.join("cfg/local.toml"))
            .ok()
            .as_deref(),
        Some("x = 1\n")
    );
    Ok(())
}

#[test]
fn worktree_create_uses_the_shared_branch_rules() -> Result<(), String> {
    let repo = init_repo("wt-branch")?;
    let data = TempDir::new("wt-branch-data")?;
    let repo_string = repo.0.to_string_lossy().into_owned();
    for bad in ["a.lock", "a~1", "x/.y", "a:b", "trail."] {
        let err = run_with_data_dir(
            &strings(&[
                "worktree",
                "create",
                "--repo",
                &repo_string,
                "--name",
                "ok",
                "--branch",
                bad,
            ]),
            Some(&data.0),
        )
        .unwrap_err();
        assert!(err.starts_with("error: invalid_argument:"), "{bad}: {err}");
    }
    assert!(!sibling(&repo.0, "ok").exists());
    Ok(())
}

#[test]
fn worktree_remove_deletes_the_checkout_and_optionally_the_branch() -> Result<(), String> {
    let repo = init_repo("wt-remove")?;
    let data = TempDir::new("wt-remove-data")?;
    let repo_string = repo.0.to_string_lossy().into_owned();
    for name in ["gone", "keepbranch"] {
        run_with_data_dir(
            &strings(&["worktree", "create", "--repo", &repo_string, "--name", name]),
            Some(&data.0),
        )?;
    }
    let (gone, kept) = (sibling(&repo.0, "gone"), sibling(&repo.0, "keepbranch"));
    let _cleanup = (RemoveOnDrop(gone.clone()), RemoveOnDrop(kept.clone()));
    assert!(gone.is_dir() && kept.is_dir());

    let code = run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--name",
            "gone",
            "--delete-branch",
        ]),
        Some(&data.0),
    )?;
    assert_eq!(code, 0);
    assert!(!gone.exists(), "checkout must be removed");
    let branches = git_out(&repo.0, &["branch", "--list"])?;
    assert!(
        !branches.contains("gone"),
        "branch must be deleted: {branches}"
    );

    run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--name",
            "keepbranch",
        ]),
        Some(&data.0),
    )?;
    assert!(!kept.exists());
    assert!(git_out(&repo.0, &["branch", "--list"])?.contains("keepbranch"));
    let listed = git_out(&repo.0, &["worktree", "list", "--porcelain"])?;
    assert_eq!(listed.matches("worktree ").count(), 1, "{listed}");
    Ok(())
}

#[test]
fn worktree_remove_refuses_the_main_checkout_unknown_names_and_dirty_trees() -> Result<(), String> {
    let repo = init_repo("wt-remove-guard")?;
    let data = TempDir::new("wt-remove-guard-data")?;
    let repo_string = repo.0.to_string_lossy().into_owned();
    let main_path = std::fs::canonicalize(&repo.0).map_err(|e| e.to_string())?;
    let main_string = main_path.to_string_lossy().into_owned();
    let err = run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--path",
            &main_string,
        ]),
        Some(&data.0),
    )
    .unwrap_err();
    assert!(err.contains("main working tree"), "{err}");
    let err = run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--name",
            "nope",
        ]),
        Some(&data.0),
    )
    .unwrap_err();
    assert!(err.starts_with("error: not_found:"), "{err}");
    let err = run_with_data_dir(
        &strings(&["worktree", "remove", "--repo", &repo_string]),
        Some(&data.0),
    )
    .unwrap_err();
    assert!(err.starts_with("error: invalid_argument:"), "{err}");

    run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "dirty",
        ]),
        Some(&data.0),
    )?;
    let dirty = sibling(&repo.0, "dirty");
    let _cleanup = RemoveOnDrop(dirty.clone());
    std::fs::write(dirty.join("scratch.txt"), "x").map_err(|e| e.to_string())?;
    let err = run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--name",
            "dirty",
        ]),
        Some(&data.0),
    )
    .unwrap_err();
    assert!(err.starts_with("error: git_failed:"), "{err}");
    assert!(dirty.exists());
    run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--name",
            "dirty",
            "--force",
        ]),
        Some(&data.0),
    )?;
    assert!(!dirty.exists());
    Ok(())
}

// --- command table: help, parser and completions share one source ---

#[test]
fn every_flag_in_the_table_is_accepted_by_the_real_parser_and_shown_in_help() {
    let help = help_text();
    for command in spec::COMMANDS {
        assert!(
            help.contains(&command.name()),
            "help is missing `{}`",
            command.name()
        );
        for flag in command.flags {
            assert!(
                help.contains(flag.long),
                "help is missing {} of `{}`",
                flag.long,
                command.name()
            );
            let mut args = vec![flag.long.to_owned()];
            if flag.value.is_some() {
                args.push("v".to_owned());
            }
            let parsed = spec::parse(command, &args);
            assert!(
                parsed.is_ok(),
                "`{}` rejects its own flag {}: {parsed:?}",
                command.name(),
                flag.long
            );
            if let Some(short) = flag.short {
                let mut args = vec![short.to_owned()];
                if flag.value.is_some() {
                    args.push("v".to_owned());
                }
                assert!(
                    spec::parse(command, &args).is_ok(),
                    "{short} of `{}`",
                    command.name()
                );
            }
            if flag.value.is_some() {
                let inline = spec::parse(command, &[format!("{}=v", flag.long)]);
                assert_eq!(
                    inline.map(|p| p.value(flag.long).map(str::to_owned)),
                    Ok(Some("v".to_owned())),
                    "{}",
                    flag.long
                );
                assert!(
                    spec::parse(command, &[flag.long.to_owned()]).is_err(),
                    "{} without a value",
                    flag.long
                );
            }
        }
    }
}

#[test]
fn the_parser_rejects_unknown_flags_and_honours_double_dash() {
    let (ask, _) = spec::find(&strings(&["ask"])).expect("ask is in the table");
    let err = spec::parse(ask, &strings(&["--nope", "x"])).unwrap_err();
    assert!(
        err.starts_with("error: invalid_argument: unknown flag '--nope' for ask"),
        "{err}"
    );
    let ok = spec::parse(ask, &strings(&["--json", "--", "--not-a-flag", "text"])).unwrap();
    assert!(ok.has("--json"));
    assert_eq!(ok.positionals, strings(&["--not-a-flag", "text"]));
    assert!(
        spec::parse(ask, &strings(&["--json=1"])).is_err(),
        "a switch takes no value"
    );
    // Aliases resolve to the same command.
    for alias in ["run", "send"] {
        assert_eq!(
            spec::find(&strings(&[alias])).map(|(c, _)| c.name()),
            Some("ask".to_owned())
        );
    }
    assert_eq!(
        spec::find(&strings(&["worktree", "create"])).map(|(c, n)| (c.name(), n)),
        Some(("worktree create".to_owned(), 2))
    );
}

#[test]
fn ask_never_inherits_approvals_and_rejects_a_mode_it_cannot_honour() {
    let data = TempDir::new("ask-approvals").expect("temp dir");
    for bad in ["ask", "yolo"] {
        let err = run_with_data_dir(&strings(&["ask", "--approvals", bad, "hi"]), Some(&data.0))
            .unwrap_err();
        assert!(
            err.starts_with("error: invalid_argument:") && err.contains("--approvals"),
            "{bad}: {err}"
        );
    }
    let missing = run_with_data_dir(&strings(&["ask", "--approvals"]), Some(&data.0)).unwrap_err();
    assert!(
        missing.contains("--approvals requires auto|deny"),
        "{missing}"
    );
}

#[test]
fn completion_scripts_cover_every_command_and_flag_and_parse_in_their_shell() {
    for shell in ["bash", "zsh", "fish"] {
        let script = spec::completions(shell).expect(shell);
        for command in spec::COMMANDS.iter().filter(|c| c.path.len() == 1) {
            assert!(
                script.contains(command.path[0]),
                "{shell} misses {}",
                command.path[0]
            );
        }
        for command in spec::COMMANDS {
            for flag in command.flags {
                let needle = if shell == "fish" {
                    flag.long.trim_start_matches("--")
                } else {
                    flag.long
                };
                assert!(
                    script.contains(needle),
                    "{shell} misses {} of {}",
                    flag.long,
                    command.name()
                );
            }
        }
    }
    assert!(
        spec::completions("powershell")
            .unwrap_err()
            .contains("unknown shell")
    );
    // The scripts must be valid in the real shells.
    for (shell, flag) in [("bash", "-n"), ("zsh", "-n")] {
        let script = spec::completions(shell).expect(shell);
        let file =
            std::env::temp_dir().join(format!("lumen-completion-{shell}-{}", std::process::id()));
        std::fs::write(&file, script).expect("write script");
        if let Ok(output) = std::process::Command::new(shell)
            .arg(flag)
            .arg(&file)
            .output()
        {
            assert!(
                output.status.success(),
                "{shell} -n rejected the script: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let _ = std::fs::remove_file(&file);
    }
    assert_eq!(
        run_with_data_dir(&strings(&["completions", "bash"]), None),
        Ok(0)
    );
    assert!(run_with_data_dir(&strings(&["completions"]), None).is_err());
    assert!(run_with_data_dir(&strings(&["completions", "tcsh"]), None).is_err());
}
