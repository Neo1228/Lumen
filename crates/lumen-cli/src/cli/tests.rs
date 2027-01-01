//! Argument parsing, queueing and git worktree behaviour of the headless commands.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use lumen_common::testutil::TestDir;
use lumen_companion::cli_queue::{self, CliRequest};
use serde_json::json;

use super::worktree::{parse_worktree_porcelain, validate_worktree_name};
use super::*;

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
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
    Ok(lumen_common::testutil::git(repo, args))
}

fn init_repo(tag: &str) -> Result<TestDir, String> {
    let repo = TestDir::with_prefix("lumen-cli", tag);
    lumen_common::testutil::init_repo(&repo);
    std::fs::write(repo.join("README.md"), "hi\n").map_err(|e| e.to_string())?;
    git_out(&repo, &["add", "README.md"])?;
    git_out(&repo, &["commit", "-q", "-m", "init"])?;
    Ok(repo)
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
    assert!(help.starts_with("lumen\n\nUsage: lumen <command> [options]"));
    assert_eq!(run_with_data_dir(&strings(&["help"]), None), Ok(0));
    assert_eq!(run_with_data_dir(&strings(&["--help"]), None), Ok(0));
    for flag in ["version", "--version", "-V"] {
        assert_eq!(run_with_data_dir(&strings(&[flag]), None), Ok(0), "{flag}");
    }
    assert_eq!(
        run_with_data_dir(&strings(&["help", "--json"]), None),
        Ok(0)
    );
    assert_eq!(crate::dispatch(&strings(&["--json", "help"])), Some(0));
    let bogus = run_with_data_dir(&strings(&["bogus"]), None).unwrap_err();
    assert_eq!(bogus.code(), "invalid_argument");
    assert_eq!(bogus.message(), "Unknown command: bogus");
    assert!(
        bogus
            .human_text()
            .contains("Next step: Did you mean: lumen ")
    );
    let help = spec::resolve_help(&strings(&["bogus"])).expect("unknown help text");
    assert_eq!(help.1, 1);
    assert!(help.0.starts_with("Unknown command: bogus\nNext step:"));
    assert!(help.0.contains("Usage: lumen <command> [options]"));
}

#[test]
fn argument_errors_are_usage_errors() {
    let data = TestDir::with_prefix("lumen-cli", "arg-errors");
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
        let err = run_with_data_dir(&strings(args), Some(&data)).unwrap_err();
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
        run_with_data_dir(&strings(&["status", "--json"]), Some(&data)),
        Ok(0)
    );
    assert!(run_with_data_dir(&strings(&["ask", "--workspace"]), Some(&data)).is_err());
    for args in [
        &["ask", "--jsno", "hi"][..],
        &["run", "-x", "hi"][..],
        &["send", "hi", "--bogus"][..],
    ] {
        let err = run_with_data_dir(&strings(args), Some(&data)).unwrap_err();
        assert!(
            err.starts_with("error: invalid_argument: Unknown flag"),
            "{args:?} -> {err}"
        );
    }
}

#[test]
fn porcelain_parse_and_worktree_name_validation() {
    let output = "worktree /repo\nHEAD 1111\nbranch refs/heads/main\n\nworktree /repo/.worktrees/feat\nHEAD 2222\nbranch refs/heads/feat\nlocked busy\nprunable gone\n\nworktree /repo/bare\nHEAD 3333\ndetached\nbare\n";
    let entries = parse_worktree_porcelain(output);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].path, "/repo");
    assert_eq!(entries[0].head, "1111");
    assert_eq!(entries[0].branch.as_deref(), Some("main"));
    assert!(!entries[0].detached);
    assert_eq!(entries[1].branch.as_deref(), Some("feat"));
    assert!(entries[1].locked && entries[1].prunable);
    assert!(entries[2].detached && entries[2].bare);
    assert_eq!(entries[2].branch, None);
    assert_eq!(entries[2].to_json()["detached"], json!(true));

    assert!(validate_worktree_name("feat-1").is_ok());
    assert!(validate_worktree_name("a.b_c").is_ok());
    for bad in ["", "..", "a..b", "../x", "a/b", "-bad"] {
        assert!(validate_worktree_name(bad).is_err(), "{bad}");
    }
    assert!(validate_worktree_name(&"a".repeat(65)).is_err());
}

#[test]
fn session_send_enqueues_prompt() -> Result<(), String> {
    let workspace = TestDir::with_prefix("lumen-cli", "ws-send");
    let data = TestDir::with_prefix("lumen-cli", "data-send");
    let workspace_string = workspace.to_string_lossy().into_owned();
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
        Some(&data),
    )?;
    assert_eq!(code, 0);
    let taken = cli_queue::take_all(&data);
    assert_eq!(taken.len(), 1);
    match &taken[0] {
        CliRequest::SendPrompt {
            text,
            workspace,
            session: _,
        } => {
            assert_eq!(text, "hello desktop");
            assert!(workspace.is_some());
        }
        other => return Err(format!("unexpected request: {other:?}")),
    }
    Ok(())
}

#[test]
fn file_open_reads_inside_workspace_and_rejects_outside() -> Result<(), String> {
    let workspace = TestDir::with_prefix("lumen-cli", "ws-file");
    let data = TestDir::with_prefix("lumen-cli", "data-file");
    let outside = TestDir::with_prefix("lumen-cli", "ws-outside");
    std::fs::write(workspace.join("a.txt"), "one\ntwo\n").map_err(|e| e.to_string())?;
    std::fs::write(outside.join("secret.txt"), "nope").map_err(|e| e.to_string())?;
    let workspace_string = workspace.to_string_lossy().into_owned();
    let code = run_with_data_dir(
        &strings(&[
            "file",
            "open",
            "a.txt",
            "--workspace",
            &workspace_string,
            "--json",
        ]),
        Some(&data),
    )?;
    assert_eq!(code, 0);
    assert_eq!(cli_queue::take_all(&data).len(), 1);
    let outside_string = outside.join("secret.txt").to_string_lossy().into_owned();
    assert!(
        run_with_data_dir(
            &strings(&[
                "file",
                "open",
                &outside_string,
                "--workspace",
                &workspace_string,
            ]),
            Some(&data),
        )
        .is_err()
    );
    std::fs::write(workspace.join("bad.bin"), [0xff, 0xfe, 0xfd]).map_err(|e| e.to_string())?;
    assert!(
        run_with_data_dir(
            &strings(&["file", "open", "bad.bin", "--workspace", &workspace_string]),
            Some(&data),
        )
        .is_err()
    );
    // A queue failure still returns the content.
    std::fs::write(workspace.join("a.txt"), "hello").map_err(|e| e.to_string())?;
    let blocked = data.join("blocked");
    std::fs::write(&blocked, "file").map_err(|e| e.to_string())?;
    assert_eq!(
        run_with_data_dir(
            &strings(&["file", "open", "a.txt", "--workspace", &workspace_string]),
            Some(&blocked),
        )?,
        0
    );
    Ok(())
}

#[test]
fn worktree_create_uses_settings_include_globs_and_trust() -> Result<(), String> {
    let probe = lumen_common::proc::command("git").arg("--version").output();
    assert!(probe.is_ok(), "git must be installed to run this test");
    let repo = init_repo("wt-settings")?;
    let data = TestDir::with_prefix("lumen-cli", "wt-settings-data");
    std::fs::create_dir_all(repo.join("docs")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(repo.join("src")).map_err(|e| e.to_string())?;
    std::fs::write(repo.join("docs/guide.md"), "guide\n").map_err(|e| e.to_string())?;
    std::fs::write(repo.join("src/lib.rs"), "pub fn x() {}\n").map_err(|e| e.to_string())?;
    std::fs::write(repo.join(".env.local"), "A=1\n").map_err(|e| e.to_string())?;
    git_out(&repo, &["add", "."])?;
    git_out(&repo, &["commit", "-q", "-m", "dirs"])?;
    std::fs::create_dir_all(repo.join(".lumen")).map_err(|e| e.to_string())?;
    let config = r#"{"defaultBase":"main","setupScript":"echo done>setup-marker","setupTimeoutSeconds":30,"includeGlobs":[".env*"],"sparsePresets":[{"name":"Docs","paths":["docs"]}]}"#;
    std::fs::write(repo.join(".lumen/repo.json"), config).map_err(|e| e.to_string())?;
    let pending =
        lumen_workspace::repo_config::pending_trust(&data, &repo).ok_or("settings not pending")?;
    lumen_workspace::repo_config::trust(&data, &pending)?;
    let repo_string = repo.to_string_lossy().into_owned();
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
        Some(&data),
    )?;
    let created = sibling(&repo, "settings-one");
    let _cleanup = RemoveOnDrop(created.clone());
    assert!(created.join("docs/guide.md").exists());
    assert!(!created.join("src/lib.rs").exists());
    assert_eq!(
        std::fs::read_to_string(created.join(".env.local"))
            .ok()
            .as_deref(),
        Some("A=1\n")
    );
    // `echo` exists in both shells; only the line ending differs.
    assert_eq!(
        std::fs::read_to_string(created.join("setup-marker"))
            .ok()
            .as_deref()
            .map(str::trim_end),
        Some("done")
    );
    // Bad branch names use the shared branch rules and create nothing.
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
            Some(&data),
        )
        .unwrap_err();
        assert!(err.starts_with("error: invalid_argument:"), "{bad}: {err}");
    }
    assert!(!sibling(&repo, "ok").exists());
    // sleep/archive/wake marks
    run_with_data_dir(
        &strings(&[
            "worktree",
            "sleep",
            "--repo",
            &repo_string,
            "--name",
            "settings-one",
        ]),
        Some(&data),
    )?;
    assert_eq!(
        lumen_state::hidden_kind_for(&data, &created),
        Some(lumen_state::HiddenKind::Sleeping)
    );
    run_with_data_dir(
        &strings(&[
            "worktree",
            "archive",
            "--repo",
            &repo_string,
            "--name",
            "settings-one",
        ]),
        Some(&data),
    )?;
    assert_eq!(
        lumen_state::hidden_kind_for(&data, &created),
        Some(lumen_state::HiddenKind::Archived)
    );
    run_with_data_dir(
        &strings(&[
            "worktree",
            "sleep",
            "--repo",
            &repo_string,
            "--name",
            "settings-one",
            "--wake",
        ]),
        Some(&data),
    )?;
    assert!(lumen_state::hidden_kind_for(&data, &created).is_none());
    // settings + trust round trip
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
        Some(&data),
    )?;
    let settings = lumen_workspace::repo_config::load(&repo);
    assert_eq!(settings.default_base, "develop");
    assert_eq!(settings.setup_script, "printf x");
    assert_eq!(settings.setup_timeout_seconds, 120);
    assert_eq!(settings.include_globs, ["*.env", "config/{a,b}.toml"]);
    run_with_data_dir(
        &strings(&["worktree", "trust", "--repo", &repo_string, "--json"]),
        Some(&data),
    )?;
    assert!(lumen_workspace::repo_config::load_trusted(&data, &repo).is_some());
    run_with_data_dir(
        &strings(&["worktree", "trust", "--repo", &repo_string, "--untrust"]),
        Some(&data),
    )?;
    assert!(lumen_workspace::repo_config::load_trusted(&data, &repo).is_none());
    Ok(())
}

// --- command table: help, parser and completions share one source ---

#[test]
fn every_flag_in_the_table_is_accepted_by_the_real_parser_and_shown_in_help() {
    let help = help_text();
    for command in spec::COMMANDS.iter() {
        assert!(
            help.contains(&command.name()),
            "help is missing `{}`",
            command.name()
        );
        let command_help = spec::command_help(command);
        for flag in command.flags {
            assert!(
                command_help.contains(flag.long),
                "command help is missing {} of `{}`",
                flag.long,
                command.name()
            );
            for name in std::iter::once(Some(flag.long))
                .chain(flag.short.map(Some))
                .flatten()
            {
                let mut args = vec![name.to_owned()];
                if flag.value.is_some() {
                    args.push("v".to_owned());
                }
                assert!(
                    spec::parse(command, &args).is_ok(),
                    "{name} of `{}`",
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
fn ask_never_inherits_approvals_and_rejects_a_mode_it_cannot_honour() {
    let data = TestDir::with_prefix("lumen-cli", "ask-approvals");
    for bad in ["ask", "yolo"] {
        let err = run_with_data_dir(&strings(&["ask", "--approvals", bad, "hi"]), Some(&data))
            .unwrap_err();
        assert!(
            err.starts_with("error: invalid_argument:") && err.contains("--approvals"),
            "{bad}: {err}"
        );
    }
    let missing = run_with_data_dir(&strings(&["ask", "--approvals"]), Some(&data)).unwrap_err();
    assert!(
        missing.contains("Flag --approvals requires a value."),
        "{missing}"
    );
}

/// `shell` from `PATH`, leaving out `System32`: its `bash.exe` starts WSL, and Windows would pick
/// it over Git's for a bare program name.
fn installed_shell(shell: &str) -> Option<PathBuf> {
    let path = lumen_common::proc::login_env::var_os("PATH")?;
    let dirs = std::env::split_paths(&path).filter(|dir| {
        !dir.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("System32"))
    });
    lumen_core::proc::find_on_path(shell, &std::env::join_paths(dirs).ok()?)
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
        for command in spec::COMMANDS.iter() {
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
    for (shell, flag) in [("bash", "-n"), ("zsh", "-n")] {
        let script = spec::completions(shell).expect(shell);
        // A shell that is not installed is skipped.
        let Some(program) = installed_shell(shell) else {
            continue;
        };
        // Through stdin, so no file path needs translating for an MSYS shell.
        let mut child = lumen_common::proc::command(program)
            .arg(flag)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("start shell");
        child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(script.as_bytes())
            .expect("send script");
        let output = child.wait_with_output().expect("shell exit");
        assert!(
            output.status.success(),
            "{shell} -n rejected the script: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(
        run_with_data_dir(&strings(&["completions", "bash"]), None),
        Ok(0)
    );
    assert!(run_with_data_dir(&strings(&["completions"]), None).is_err());
    assert!(run_with_data_dir(&strings(&["completions", "tcsh"]), None).is_err());
}

#[test]
fn parser_rejects_unknown_flags_and_worktree_remove_guards_checkouts() -> Result<(), String> {
    let (ask, _) = spec::find(&strings(&["ask"])).expect("ask is in the table");
    let err = spec::parse(ask, &strings(&["--nope", "x"])).unwrap_err();
    assert!(
        err.starts_with("error: invalid_argument: Unknown flag --nope for command: ask"),
        "{err}"
    );
    let ok = spec::parse(ask, &strings(&["--json", "--", "--not-a-flag", "text"])).unwrap();
    assert!(ok.has("--json"));
    assert_eq!(ok.positionals, strings(&["--not-a-flag", "text"]));
    assert!(spec::parse(ask, &strings(&["--json=1"])).is_err());

    let repo = init_repo("wt-remove-guard")?;
    let data = TestDir::with_prefix("lumen-cli", "wt-remove-guard-data");
    let repo_string = repo.to_string_lossy().into_owned();
    let main_string = lumen_core::paths::canonicalize(&repo)
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned();
    let err = run_with_data_dir(
        &strings(&[
            "worktree",
            "remove",
            "--repo",
            &repo_string,
            "--path",
            &main_string,
        ]),
        Some(&data),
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
        Some(&data),
    )
    .unwrap_err();
    assert!(err.starts_with("error: not_found:"), "{err}");
    run_with_data_dir(
        &strings(&[
            "worktree",
            "create",
            "--repo",
            &repo_string,
            "--name",
            "dirty",
        ]),
        Some(&data),
    )?;
    let dirty = sibling(&repo, "dirty");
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
        Some(&data),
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
        Some(&data),
    )?;
    assert!(!dirty.exists());
    Ok(())
}

#[test]
fn worktree_set_queues_the_comment_for_the_app() -> Result<(), String> {
    let repo = init_repo("wt-set")?;
    let data = TestDir::with_prefix("lumen-cli", "wt-set-data");
    std::fs::create_dir_all(repo.join("sub")).map_err(|e| e.to_string())?;
    let inside = repo.join("sub").to_string_lossy().into_owned();
    run_with_data_dir(
        &strings(&[
            "worktree",
            "set",
            "--path",
            &inside,
            "--comment",
            "fixing the redirect",
            "--status",
            "in-review",
        ]),
        Some(&data),
    )?;
    let root = lumen_core::paths::canonicalize(&repo).map_err(|e| e.to_string())?;
    assert_eq!(
        cli_queue::take_all(&data),
        vec![CliRequest::SetCheckpoint {
            workspace: root.to_string_lossy().into_owned(),
            comment: Some("fixing the redirect".to_owned()),
            status: Some("in-review".to_owned()),
        }]
    );
    for bad in [&["--status", "no spaces"][..], &[]] {
        let mut args = vec!["worktree", "set", "--path", &inside];
        args.extend_from_slice(bad);
        let err = run_with_data_dir(&strings(&args), Some(&data)).unwrap_err();
        assert!(err.starts_with("error: invalid_argument:"), "{err}");
    }
    assert!(cli_queue::take_all(&data).is_empty());
    Ok(())
}

#[test]
fn policy_command_reports_the_injected_policy() {
    use lumen_common::admin_policy::{AdminPolicy, scoped};
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        run_with_data_dir(&args, None).map_err(|err| err.to_string())
    };
    assert_eq!(run(&["policy"]), Ok(0));
    assert_eq!(run(&["policy", "--json"]), Ok(0));
    assert!(run(&["policy", "edit"]).is_err());
    let path = Path::new("/policy.json");
    let _policy = scoped(AdminPolicy::parse(
        path,
        r#"{"version":1,"companion":false}"#,
    ));
    assert_eq!(run(&["policy"]), Ok(0));
    let _broken = scoped(AdminPolicy::parse(path, "{"));
    assert_eq!(run(&["policy"]), Ok(1));
}

/// A hook file that is gone keeps refusing calls, and the command its message names ends that.
#[test]
fn a_removed_hook_file_can_be_cleared_from_the_command_line() {
    use lumen_workspace::hook_gate::HookGate;
    let dir = TestDir::new("hooks-removed").canonical();
    let (data, repo) = (dir.join("data"), dir.join("repo"));
    std::fs::create_dir_all(repo.join(".lumen")).expect("repo");
    lumen_common::testutil::init_repo(&repo);
    let file = repo.join(".lumen/hooks.json");
    std::fs::write(&file, r#"{"on_pre_tool_use":["exit 2"]}"#).expect("hooks");
    let pending = lumen_workspace::hooks::pending_trust(&data, &repo).expect("pending");
    lumen_workspace::hooks::trust(&data, &pending).expect("trust");
    std::fs::remove_file(&file).expect("remove");
    let gate = HookGate::load(&data, &repo);
    let said = format!("{gate:?}");
    let command = format!(
        "lumen worktree trust --repo {} --hooks --untrust",
        repo.display()
    );
    // The debug form escapes the separators of a Windows path.
    assert!(said.contains(&command.replace('\\', "\\\\")), "{said}");
    let args: Vec<String> = command.split(' ').skip(1).map(str::to_owned).collect();
    assert_eq!(run_with_data_dir(&args, Some(&data)).expect("untrust"), 0);
    assert!(!HookGate::load(&data, &repo).is_active());
}
