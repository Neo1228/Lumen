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
            .any(|text| text == "curl -fsSL https://claude.ai/install.sh | bash")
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

/// A TUI that turns on bracketed paste, reads one line and records it.
#[cfg(unix)]
const PASTE_CLI: &str =
    "#!/bin/sh\nprintf '\\033[?2004h'\nIFS= read -r line\nprintf '%s' \"$line\" > \"$OUT_FILE\"\n";

#[cfg(unix)]
#[test]
fn a_stdin_agent_gets_its_prompt_pasted_once_the_composer_is_quiet() {
    let (mut state, dir) = fresh_state("agent-paste");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-aider", PASTE_CLI);
    let out = dir.join("pasted.txt");
    state.set_agent_cli_status_for_test("aider", installed(&script, "0.86.0"));
    assert!(state.set_agent_env("aider", &format!("OUT_FILE={}", out.display())));
    assert!(state.launch_agent_cli_with("aider", None, Some("fix the build\n- [ ] then test")));
    // Nothing is typed on argv: the prompt arrives through the terminal.
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("fix the build"))
    });
    // The fake reads one line: the bracketed-paste start and the first line of the prompt,
    // submitted by the Enter that follows the paste.
    let text = fs::read_to_string(&out).expect("pasted line");
    assert_eq!(text, "\u{1b}[200~fix the build");
}

#[cfg(unix)]
#[test]
fn folder_trust_is_written_only_when_the_user_opted_in() {
    let (mut state, dir) = fresh_state("agent-trust");
    let bin = dir.join("bin");
    let home = dir.join("home");
    fs::create_dir_all(&bin).expect("bin");
    fs::create_dir_all(&home).expect("home");
    let script = fake_cli(&bin, "fake-claude", "#!/bin/sh\nexit 0\n");
    state.set_agent_sessions_home_for_test(home.clone());
    state.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(state.launch_agent_cli("claude"));
    assert!(!home.join(".claude.json").exists(), "off by default");
    state.set_trust_folders(true);
    assert!(state.launch_agent_cli("claude"));
    let text = fs::read_to_string(home.join(".claude.json")).expect("trust file");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    let key = fs::canonicalize(dir.join("workspace")).expect("workspace");
    assert_eq!(
        value["projects"][key.to_string_lossy().as_ref()]["hasTrustDialogAccepted"],
        true
    );
    // An agent without a trust prompt writes nothing.
    state.set_agent_cli_status_for_test("aider", installed(&script, "1.0.0"));
    assert!(state.launch_agent_cli("aider"));
}

#[cfg(unix)]
#[test]
fn failure_cards_are_classified_with_follow_up_actions() {
    use lumen_agents::failure::{FailureAction, FailureKind};
    let (mut state, dir) = fresh_state("agent-classify");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let auth = fake_cli(
        &bin,
        "fake-codex",
        "#!/bin/sh\necho 'Error: Not logged in. Run codex login.' >&2\nexit 1\n",
    );
    state.set_agent_cli_status_for_test("codex", installed(&auth, "0.130.0"));
    assert!(state.launch_agent_cli("codex"));
    wait_for(&mut state, |s| s.agent_failure().is_some());
    let failure = state.agent_failure().cloned().expect("failure card");
    assert_eq!(failure.kind, FailureKind::Auth);
    assert!(failure.actions.contains(&FailureAction::SignIn(vec![
        "codex".to_owned(),
        "login".to_owned()
    ])));
    assert!(failure.full_output.contains("Not logged in"));
    state.dismiss_agent_failure();

    let missing = fake_cli(&bin, "fake-droid", "#!/bin/sh\nexit 127\n");
    state.set_agent_cli_status_for_test("droid", installed(&missing, "1.0.0"));
    assert!(state.launch_agent_cli("droid"));
    wait_for(&mut state, |s| s.agent_failure().is_some());
    let failure = state.agent_failure().cloned().expect("failure card");
    assert_eq!(failure.kind, FailureKind::CommandNotFound);
    assert!(matches!(
        failure.actions.first(),
        Some(FailureAction::Install(_))
    ));
}

#[test]
fn every_catalog_agent_has_a_row_and_old_ids_still_resolve() {
    let (state, _dir) = fresh_state("agent-rows");
    assert_eq!(state.agent_clis().len(), 47);
    assert_eq!(
        state.agent_cli("cursor-agent").map(|c| c.id),
        Some("cursor")
    );
    assert!(
        state
            .agent_clis()
            .iter()
            .all(|c| !c.install_hint.is_empty())
    );
}

#[cfg(unix)]
const SLEEPY_CLI: &str = "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$OUT_FILE\"\nprintf 'END\\n' >> \"$OUT_FILE\"\nsleep 300\n";

#[cfg(unix)]
#[test]
fn an_idle_background_agent_tab_sleeps_and_wakes_with_the_same_conversation() {
    let (mut state, dir) = fresh_state("agent-hibernate");
    let bin = dir.join("bin");
    let home = dir.join("home");
    fs::create_dir_all(&bin).expect("bin");
    fs::create_dir_all(&home).expect("home");
    let script = fake_cli(&bin, "fake-claude", SLEEPY_CLI);
    let out = dir.join("wake.log");
    state.set_agent_sessions_home_for_test(home.clone());
    state.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(state.set_agent_env("claude", &format!("OUT_FILE={}", out.display())));
    assert!(state.set_agent_args("claude", "--verbose"));
    assert!(state.launch_agent_cli("claude"));
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("END"))
    });
    // The conversation the agent "wrote": found from its own session files.
    let workspace = fs::canonicalize(dir.join("workspace")).expect("workspace");
    let slug_dir = home
        .join(".claude/projects")
        .join(agent_launch_sessions::claude_project_slug(&workspace));
    fs::create_dir_all(&slug_dir).expect("claude project dir");
    fs::write(
        slug_dir.join("sess-h1.jsonl"),
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n",
    )
    .expect("write session");
    // Another terminal tab takes the foreground; the agent tab is now in the background.
    assert!(state.terminal_new_tab());
    // Off by default: nothing sleeps however long it has been idle.
    state.skew_hibernation_clock_for_test(Duration::from_secs(7_200));
    for _ in 0..20 {
        state.tick();
    }
    assert_eq!(state.sleeping_agent_tabs(), 0);
    state.set_hibernate_agents(true);
    state.skew_hibernation_clock_for_test(Duration::from_secs(7_200));
    wait_for(&mut state, |s| s.sleeping_agent_tabs() == 1);
    assert!(
        state
            .terminal_tab_info()
            .iter()
            .any(|t| t.title.contains("asleep"))
    );
    // Showing it again resumes the same conversation with the same launch choices.
    state.terminal_select_tab(0);
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.matches("END").count() == 2)
    });
    let log = fs::read_to_string(&out).expect("wake log");
    let second: Vec<&str> = log.lines().skip_while(|l| *l != "END").skip(1).collect();
    assert_eq!(second, ["--resume", "sess-h1", "--verbose", "END"]);
    assert_eq!(state.sleeping_agent_tabs(), 0);
}

#[cfg(unix)]
#[test]
fn an_agent_without_session_files_sleeps_once_the_status_feed_reports_its_conversation() {
    use crate::agent_status::HookIngress;
    let (mut state, dir) = fresh_state("agent-hibernate-feed");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-gemini", SLEEPY_CLI);
    let out = dir.join("wake.log");
    state.set_agent_sessions_home_for_test(dir.join("home"));
    state.set_agent_cli_status_for_test("gemini", installed(&script, "0.30.0"));
    assert!(state.set_agent_env("gemini", &format!("OUT_FILE={}", out.display())));
    assert!(state.launch_agent_cli("gemini"));
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("END"))
    });
    let key = state
        .term
        .agent
        .as_ref()
        .map(|agent| agent.pane_key.clone())
        .expect("agent tab");
    assert_eq!(state.terminal_pane_key(), key, "the shown tab owns the key");
    assert!(state.terminal_new_tab());
    assert_ne!(state.terminal_pane_key(), key);
    state.set_hibernate_agents(true);
    state.skew_hibernation_clock_for_test(Duration::from_secs(7_200));
    for _ in 0..20 {
        state.tick();
    }
    assert_eq!(
        state.sleeping_agent_tabs(),
        0,
        "no conversation is known yet"
    );
    // The hook reports the finished turn and the provider's session id.
    let now = agent_status::real_now_ms();
    let ingress = HookIngress {
        source: "gemini".to_owned(),
        pane_key: key.clone(),
        body: serde_json::json!({"hook_event_name": "AfterAgent", "session_id": "g-77"}),
    };
    assert!(state.agent_status_apply_ingress(ingress, now));
    state.skew_hibernation_clock_for_test(Duration::from_secs(7_200));
    wait_for(&mut state, |s| s.sleeping_agent_tabs() == 1);
    assert!(state.agent_status.store.row(&key).is_none(), "row cleared");
    state.terminal_select_tab(0);
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.matches("END").count() == 2)
    });
    let log = fs::read_to_string(&out).expect("wake log");
    let second: Vec<&str> = log.lines().skip_while(|l| *l != "END").skip(1).collect();
    assert_eq!(second, ["--resume", "g-77", "END"]);
    assert_eq!(state.terminal_pane_key(), key, "the same key after waking");
}

#[cfg(unix)]
#[test]
fn a_busy_feed_state_keeps_the_agent_awake() {
    use crate::agent_status::HookIngress;
    let (mut state, dir) = fresh_state("agent-hibernate-busy");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-gemini", SLEEPY_CLI);
    let out = dir.join("wake.log");
    state.set_agent_cli_status_for_test("gemini", installed(&script, "0.30.0"));
    assert!(state.set_agent_env("gemini", &format!("OUT_FILE={}", out.display())));
    assert!(state.launch_agent_cli("gemini"));
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("END"))
    });
    let key = state.terminal_pane_key();
    assert!(state.terminal_new_tab());
    state.set_hibernate_agents(true);
    let ingress = HookIngress {
        source: "gemini".to_owned(),
        pane_key: key,
        body: serde_json::json!({"hook_event_name": "BeforeAgent", "session_id": "g-1"}),
    };
    assert!(state.agent_status_apply_ingress(ingress, agent_status::real_now_ms()));
    state.skew_hibernation_clock_for_test(Duration::from_secs(7_200));
    for _ in 0..30 {
        state.tick();
    }
    assert_eq!(state.sleeping_agent_tabs(), 0);
}

#[cfg(unix)]
#[test]
fn shift_enter_in_an_agent_tab_inserts_a_newline_chord_and_a_shell_keeps_its_own_bytes() {
    use lumen_input::{Chord, ChordKey, ChordMods, RawChord};
    let (mut state, dir) = fresh_state("agent-keys");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let out = dir.join("keys.bin");
    // Raw mode, so the pseudo terminal does not rewrite the bytes the test sends.
    let script = fake_cli(
        &bin,
        "fake-claude",
        "#!/bin/sh\nstty raw -echo\nprintf READY > \"$OUT_FILE.ready\"\ndd bs=1 count=13 of=\"$OUT_FILE\" 2>/dev/null\n",
    );
    state.set_agent_cli_status_for_test("claude", installed(&script, "2.1.0"));
    assert!(state.set_agent_env("claude", &format!("OUT_FILE={}", out.display())));
    assert!(state.launch_agent_cli("claude"));
    wait_for(&mut state, |_| dir.join("keys.bin.ready").exists());
    let keys = state.active_agent_keys();
    assert!(keys.agent && keys.ctrl_enter_csi_u && keys.ctrl_delete_esc_d);
    let none = ChordMods::default();
    let shift = ChordMods {
        shift: true,
        ..none
    };
    assert!(state.handle_chord(Chord {
        key: ChordKey::Enter,
        mods: shift
    }));
    assert!(state.handle_raw_chord(RawChord {
        key: ChordKey::Enter,
        mods: none,
        ctrl: true
    }));
    assert!(state.handle_raw_chord(RawChord {
        key: ChordKey::Delete,
        mods: none,
        ctrl: true
    }));
    // ESC CR (2) + CSI 13;5u (7) + ESC d (2) + ESC CR (2) = 13 bytes end the reader.
    assert!(state.handle_chord(Chord {
        key: ChordKey::Enter,
        mods: shift
    }));
    wait_for(&mut state, |_| {
        fs::read(&out).is_ok_and(|bytes| bytes.len() >= 13)
    });
    assert_eq!(
        fs::read(&out).expect("keys"),
        b"\x1b\r\x1b[13;5u\x1bd\x1b\r"
    );
    // A plain shell tab has no quirks.
    assert!(state.terminal_new_tab());
    assert!(!state.active_agent_keys().agent);
}

#[test]
fn hibernation_settings_step_and_persist() {
    let (mut state, dir) = fresh_state("agent-hibernate-prefs");
    assert!(!state.pane_prefs().hibernate_agents);
    assert_eq!(state.pane_prefs().hibernate_idle_minutes, 30);
    state.set_hibernate_agents(true);
    state.step_hibernate_idle(true);
    assert_eq!(state.pane_prefs().hibernate_idle_minutes, 60);
    state.step_hibernate_idle(false);
    state.step_hibernate_idle(false);
    assert_eq!(state.pane_prefs().hibernate_idle_minutes, 15);
    for _ in 0..20 {
        state.step_hibernate_idle(false);
    }
    assert_eq!(state.pane_prefs().hibernate_idle_minutes, 1);
    drop(state);
    let reopened = State::new_with_data_dir(dir.join("data"));
    assert!(reopened.pane_prefs().hibernate_agents);
    assert_eq!(reopened.pane_prefs().hibernate_idle_minutes, 1);
}

#[test]
fn ids_saved_by_an_earlier_version_migrate() {
    let dir = lumen_core::testutil::temp_dir("agent-legacy-ids");
    let data = dir.join("data");
    fs::create_dir_all(&data).expect("data");
    fs::write(
        data.join(AGENT_CATALOG_FILE),
        r#"{"agents":{"cursor-agent":{"args":"--x","env":"","prompt":"","model":"auto"}}}"#,
    )
    .expect("catalog");
    fs::write(
        data.join("pane_prefs.json"),
        r#"{"default_agent":"cursor-agent","disabled_agents":["cursor-agent"],"permission_overrides":{"cursor-agent":"full"}}"#,
    )
    .expect("prefs");
    let state = State::new_with_data_dir(data);
    let row = state.agent_cli("cursor").expect("row");
    assert_eq!(row.args, "--x");
    assert_eq!(row.model, "auto");
    assert_eq!(state.pane_prefs().default_agent, "cursor");
    assert!(!state.pane_prefs().agent_enabled("cursor"));
    assert!(!state.pane_prefs().agent_enabled("cursor-agent"));
    assert_eq!(
        state.pane_prefs().permission_for("cursor-agent"),
        AgentPermission::Full
    );
}

#[cfg(unix)]
#[test]
fn a_command_override_replaces_the_detected_program_and_keeps_its_arguments_first() {
    let (mut state, dir) = fresh_state("agent-command");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "wrapped-codex", LOG_ARGS);
    let out = dir.join("command.log");
    // Not detected at all: the override alone makes it launchable.
    state.set_agent_cli_status_for_test("codex", AgentCliStatus::Missing);
    assert!(state.set_agent_env("codex", &format!("OUT_FILE={}", out.display())));
    assert!(state.set_agent_args("codex", "--verbose"));
    assert!(!state.set_agent_command("codex", "a\nb"));
    assert!(state.set_agent_command("codex", &format!("{} wrapper-flag", script.display())));
    assert!(state.launch_agent_cli_with("codex", None, Some("hi")));
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("ENV:"))
    });
    let log = fs::read_to_string(&out).expect("launch log");
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["wrapper-flag", "--verbose", "--", "hi", "ENV:"]
    );
    // Clearing it goes back to detection.
    assert!(state.set_agent_command("codex", ""));
    assert!(!state.launch_agent_cli("codex"));
    assert!(state.status.contains("isn't installed"));
}
