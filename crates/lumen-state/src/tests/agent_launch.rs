//! External agent catalog: detection wiring, launch settings, command building, failure cards,
//! session resume and catalog keyboard handling.

use std::fs;
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::time::Duration;

use super::support::*;
use crate::*;

#[cfg(unix)]
fn installed(path: &Path, version: &str) -> AgentCliStatus {
    AgentCliStatus::Installed {
        path: path.to_string_lossy().into_owned(),
        version: Some(version.to_owned()),
    }
}

#[cfg(unix)]
fn fake_cli(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, body).expect("write fake CLI");
    let mut perms = fs::metadata(&path)
        .expect("fake CLI metadata")
        .permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod fake CLI");
    path
}

#[cfg(unix)]
const LOG_ARGS: &str = "#!/bin/sh\n: > \"$OUT_FILE\"\nfor arg in \"$@\"; do printf '%s\\n' \"$arg\" >> \"$OUT_FILE\"; done\nprintf 'ENV:%s\\n' \"$AGENT_TEST_FLAG\" >> \"$OUT_FILE\"\n";

#[cfg(unix)]
const FAIL_CLI: &str = "#!/bin/sh\necho boom >&2\nexit 3\n";

#[test]
fn catalog_opens_from_palette_command_and_escape_closes() {
    let (mut state, dir) = fresh_state("agent-catalog-open");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    state.set_agent_sessions_home_for_test(home);
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: "/usr/local/bin/claude".into(),
            version: Some("2.1.0".into()),
        },
    );
    let ids: Vec<&str> = state
        .filtered_palette_commands()
        .into_iter()
        .map(|command| command.id)
        .collect();
    assert!(ids.contains(&"agents"), "palette lists the agent launcher");
    state.execute_palette_command("agents");
    assert!(state.agent_catalog_open());
    assert_eq!(state.picker().kind, PickerKind::None);
    state.handle_key(lumen_input::KeyInput::Escape);
    assert!(!state.agent_catalog_open());

    // Wheel events over the catalog scroll its list instead of the page behind it.
    state.open_agent_catalog();
    let before = state.agent_catalog_scroll();
    state.handle_scroll_at(700.0, 400.0, -120.0);
    assert!(state.agent_catalog_scroll() > before);
    state.close_agent_catalog();
    let frozen = state.agent_catalog_scroll();
    state.handle_scroll_at(700.0, 400.0, -120.0);
    assert_eq!(state.agent_catalog_scroll(), frozen);
}

#[test]
fn per_agent_settings_validate_and_persist_in_the_data_dir() {
    let (mut state, dir) = fresh_state("agent-settings");
    let data_dir = dir.join("data");
    assert!(state.set_agent_args("claude", "  --verbose --mode plan  "));
    assert!(state.set_agent_env("claude", " ANTHROPIC_API_KEY=sk-test \n\nMODE=plan "));
    assert!(state.set_agent_prompt("claude", "  Fix the failing test  "));
    assert!(state.set_agent_model("claude", "sonnet"));
    assert_eq!(
        state.agent_cli("claude").map(|cli| cli.args.as_str()),
        Some("--verbose --mode plan")
    );
    // A malformed env line is refused without changing the saved value.
    assert!(!state.set_agent_env("claude", "NO_EQUALS"));
    assert_eq!(
        state.agent_cli("claude").map(|cli| cli.env.as_str()),
        Some("ANTHROPIC_API_KEY=sk-test\nMODE=plan")
    );
    assert!(state.status.contains("expected KEY=VALUE"));
    assert!(
        state
            .agent_cli("claude")
            .is_some_and(|cli| cli.prompt == "Fix the failing test")
    );
    assert!(
        state
            .agent_cli("claude")
            .is_some_and(|cli| cli.model == "sonnet")
    );
    // Unknown agents are refused.
    assert!(!state.set_agent_args("no-such-agent", "--x"));
    drop(state);
    let saved = fs::read_to_string(data_dir.join(AGENT_CATALOG_FILE)).expect("catalog file");
    assert!(saved.contains("--verbose --mode plan"));
    let reloaded = State::new_with_data_dir(data_dir);
    let claude = reloaded.agent_cli("claude").expect("claude row");
    assert_eq!(claude.args, "--verbose --mode plan");
    assert_eq!(claude.env, "ANTHROPIC_API_KEY=sk-test\nMODE=plan");
    assert_eq!(claude.prompt, "Fix the failing test");
    assert_eq!(claude.model, "sonnet");
    assert!(
        reloaded
            .agent_cli("codex")
            .is_some_and(|cli| cli.args.is_empty())
    );
}

#[test]
fn editing_fields_through_keys_commits_and_cancels() {
    let (mut state, dir) = fresh_state("agent-edit-keys");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    state.set_agent_sessions_home_for_test(home);
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: "/usr/local/bin/claude".into(),
            version: Some("2.1.0".into()),
        },
    );
    state.open_agent_catalog();
    state.begin_agent_edit("claude", AgentField::Args);
    assert!(state.agent_editing_active());
    for chunk in ["--verbose", " --mode", " plan"] {
        state.handle_key(lumen_input::KeyInput::Text(chunk.into()));
    }
    state.handle_key(lumen_input::KeyInput::Preedit("pre".into()));
    assert_eq!(state.agent_edit_preedit(), "pre");
    state.handle_key(lumen_input::KeyInput::Backspace);
    assert!(state.agent_edit_preedit().is_empty());
    state.handle_key(lumen_input::KeyInput::Enter);
    assert!(!state.agent_editing_active());
    assert_eq!(
        state.agent_cli("claude").map(|cli| cli.args.as_str()),
        Some("--verbose --mode plan")
    );

    // Invalid env keeps the editor open until Escape discards it.
    state.begin_agent_edit("claude", AgentField::Env);
    state.handle_key(lumen_input::KeyInput::Text("BAD".into()));
    state.handle_key(lumen_input::KeyInput::Enter);
    assert!(state.agent_editing_active());
    state.handle_key(lumen_input::KeyInput::Escape);
    assert!(!state.agent_editing_active());
    assert!(
        state
            .agent_cli("claude")
            .is_some_and(|cli| cli.env.is_empty())
    );
}

#[test]
fn settings_panel_expands_and_collapses() {
    let (mut state, dir) = fresh_state("agent-expand");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    state.set_agent_sessions_home_for_test(home);
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: "/usr/local/bin/claude".into(),
            version: Some("2.1.0".into()),
        },
    );
    state.open_agent_catalog();
    assert_eq!(state.agent_expanded(), None);
    state.toggle_agent_expanded("claude");
    assert_eq!(state.agent_expanded(), Some("claude"));
    state.begin_agent_edit("claude", AgentField::Prompt);
    state.toggle_agent_expanded("claude");
    assert_eq!(state.agent_expanded(), None);
    assert!(!state.agent_editing_active());
}

#[test]
fn install_hint_copies_and_missing_launch_is_refused() {
    let double = install_clipboard_double();
    let (mut state, dir) = fresh_state("agent-install");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    state.set_agent_sessions_home_for_test(home);
    state.set_agent_cli_status_for_test("claude", AgentCliStatus::Missing);
    assert!(!state.launch_agent_cli("claude"));
    assert!(state.status.contains("isn't installed"));
    state.copy_agent_install_hint("claude");
    assert!(
        double
            .copied()
            .iter()
            .any(|text| text == "npm install -g @anthropic-ai/claude-code")
    );
    assert!(state.status.contains("Copied Claude install command"));
}

#[cfg(unix)]
#[test]
fn launch_passes_saved_args_env_model_and_prompt_to_the_cli() {
    let (mut state, dir) = fresh_state("agent-launch");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-claude", LOG_ARGS);
    let out = dir.join("launch.log");
    state.backdate_agent_launch_for_test(Duration::from_secs(0)); // no-op before a launch
    state.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(state.set_agent_args("claude", "--verbose --mode plan"));
    assert!(state.set_agent_env(
        "claude",
        &format!("AGENT_TEST_FLAG=on\nOUT_FILE={}", out.display())
    ));
    assert!(state.set_agent_model("claude", "sonnet"));
    assert!(state.set_agent_prompt("claude", "fix it"));
    state.open_agent_catalog();
    assert!(state.launch_agent_cli("claude"));
    assert!(!state.agent_catalog_open());
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("ENV:on"))
    });
    let log = fs::read_to_string(&out).expect("launch log");
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(
        lines,
        [
            "--verbose",
            "--mode",
            "plan",
            "--model",
            "sonnet",
            "--",
            "fix it",
            "ENV:on",
        ]
    );
    wait_for(&mut state, |s| s.terminal_exit_info().is_some());
    state.tick();
    assert!(state.agent_failure().is_none(), "exit 0 is not a failure");
}

#[cfg(unix)]
#[test]
fn launch_adds_the_permission_flag_and_honours_turned_off_agents() {
    let (mut state, dir) = fresh_state("agent-permission");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-claude", LOG_ARGS);
    let out = dir.join("launch.log");
    state.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(state.set_agent_env("claude", &format!("OUT_FILE={}", out.display())));
    assert!(state.set_agent_args("claude", "--verbose"));
    state.set_agent_permission_default(AgentPermission::Full);
    assert!(state.launch_agent_cli("claude"));
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("ENV:"))
    });
    let log = fs::read_to_string(&out).expect("launch log");
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines[..2], ["--verbose", "--dangerously-skip-permissions"]);
    // An override back to Ask drops the flag; the default stays Full for the others.
    state.set_agent_permission_override("claude", AgentPermission::Ask);
    assert_eq!(
        state.pane_prefs().permission_for("claude"),
        AgentPermission::Ask
    );
    assert_eq!(
        state.pane_prefs().permission_for("codex"),
        AgentPermission::Full
    );
    // Choosing the all-agents value clears exceptions.
    state.set_agent_permission_default(AgentPermission::Auto);
    assert!(state.pane_prefs().permission_overrides.is_empty());
    // A turned-off agent does not launch.
    state.set_agent_enabled("claude", false);
    assert!(!state.launch_agent_cli("claude"));
    assert!(state.status.contains("turned off"));
    // Saved across a restart.
    drop(state);
    let reopened = State::new_with_data_dir(dir.join("data"));
    assert_eq!(reopened.pane_prefs().permission, AgentPermission::Auto);
    assert!(!reopened.pane_prefs().agent_enabled("claude"));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn quick_nonzero_exit_raises_failure_card_and_retry_runs_again() {
    let (mut state, dir) = fresh_state("agent-failure");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-claude", FAIL_CLI);
    state.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(state.launch_agent_cli("claude"));
    wait_for(&mut state, |s| s.agent_failure().is_some());
    let failure = state.agent_failure().cloned().expect("failure card");
    assert_eq!(failure.agent_id, "claude");
    assert_eq!(failure.name, "Claude");
    assert!(
        failure.summary.contains("exited with code 3"),
        "{}",
        failure.summary
    );
    assert!(failure.command.starts_with("claude"), "{}", failure.command);
    assert!(state.status.contains("Claude failed"));
    assert!(state.retry_agent_launch());
    assert!(state.agent_failure().is_none());
    wait_for(&mut state, |s| s.agent_failure().is_some());
    state.dismiss_agent_failure();
    assert!(state.agent_failure().is_none());

    // A failure after the quick window clears tracking without raising a card.
    let mut slow = State::new_with_data_dir(dir.join("slow-data"));
    slow.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(slow.launch_agent_cli("claude"));
    slow.backdate_agent_launch_for_test(QUICK_FAILURE_WINDOW + Duration::from_secs(1));
    wait_for(&mut slow, |s| s.terminal_exit_info().is_some());
    slow.tick();
    assert!(slow.agent_failure().is_none());
}

#[cfg(unix)]
#[test]
fn resume_session_runs_claude_and_codex_resume_commands() {
    let (mut state, dir) = fresh_state("agent-resume");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let claude = fake_cli(&bin, "fake-claude", LOG_ARGS);
    let codex = fake_cli(&bin, "fake-codex", LOG_ARGS);
    let claude_out = dir.join("claude.log");
    let codex_out = dir.join("codex.log");
    assert!(state.set_agent_env(
        "claude",
        &format!("AGENT_TEST_FLAG=on\nOUT_FILE={}", claude_out.display())
    ));
    assert!(state.set_agent_env(
        "codex",
        &format!("AGENT_TEST_FLAG=on\nOUT_FILE={}", codex_out.display())
    ));
    state.set_agent_cli_status_for_test("claude", installed(&claude, "2.1.0"));
    state.set_agent_cli_status_for_test("codex", installed(&codex, "0.50.0"));
    assert!(state.resume_agent_session("claude", "sess-claude-1"));
    wait_for(&mut state, |_| {
        fs::read_to_string(&claude_out).is_ok_and(|text| text.contains("ENV:on"))
    });
    let log = fs::read_to_string(&claude_out).expect("claude log");
    assert_eq!(
        log.lines().take(2).collect::<Vec<_>>(),
        ["--resume", "sess-claude-1"]
    );
    assert!(state.resume_agent_session("codex", "sess-codex-2"));
    wait_for(&mut state, |_| {
        fs::read_to_string(&codex_out).is_ok_and(|text| text.contains("ENV:on"))
    });
    let log = fs::read_to_string(&codex_out).expect("codex log");
    assert_eq!(
        log.lines().take(2).collect::<Vec<_>>(),
        ["resume", "sess-codex-2"]
    );
    assert!(!state.resume_agent_session("no-such-agent", "x"));
}

#[test]
fn opening_catalog_refreshes_workspace_sessions_with_the_test_home() {
    let (mut state, dir) = fresh_state("agent-sessions");
    let home = dir.join("home");
    let workspace =
        fs::canonicalize(dir.join("workspace")).unwrap_or_else(|_| dir.join("workspace"));
    let slug = workspace
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>();
    let claude_dir = home.join(".claude/projects").join(slug);
    fs::create_dir_all(&claude_dir).expect("claude projects");
    fs::write(
        claude_dir.join("sess-1.jsonl"),
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Fix the build\"}}\n{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-sonnet-4\",\"content\":\"done\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n",
    )
    .expect("session file");
    state.set_agent_sessions_home_for_test(home);
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: "/usr/local/bin/claude".into(),
            version: Some("2.1.0".into()),
        },
    );
    state.open_agent_catalog();
    wait_for(&mut state, |s| !s.agent_sessions_loading());
    let sessions = state.agent_sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].agent, "claude");
    assert_eq!(sessions[0].id, "sess-1");
    assert_eq!(sessions[0].title, "Fix the build");
    assert_eq!(sessions[0].tokens, 15);
    assert_eq!(sessions[0].resume_args(), ["--resume", "sess-1"]);
}
