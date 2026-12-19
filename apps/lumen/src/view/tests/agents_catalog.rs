//! Agent catalog overlay: installed and missing agents, install hints, per-agent settings,
//! workspace session rows, the launcher button and the quick-failure card.

use std::collections::HashSet;
use std::fs;
#[cfg(unix)]
use std::path::Path;
use std::time::{Duration, Instant};

use super::*;
use crate::state::{AGENT_CLIS, AgentCliStatus};

fn missing_all(state: &mut State) {
    for spec in AGENT_CLIS {
        state.set_agent_cli_status_for_test(spec.id, AgentCliStatus::Missing);
    }
}

fn installed(path: &str, version: &str) -> AgentCliStatus {
    AgentCliStatus::Installed {
        path: path.to_owned(),
        version: Some(version.to_owned()),
    }
}

fn settle_sessions(state: &mut State) {
    let end = Instant::now() + Duration::from_secs(10);
    while state.agent_sessions_loading() {
        assert!(Instant::now() < end, "session scan did not settle");
        state.tick();
        std::thread::yield_now();
    }
}

fn assert_tree_keys_unique(runtime: &Runtime<State>) {
    let text = runtime.tree_text().to_owned();
    let mut seen = HashSet::new();
    for token in text.split_whitespace() {
        if let Some(key) = token.strip_prefix("key=") {
            assert!(seen.insert(key.to_owned()), "duplicate key {key}");
        }
    }
}

fn catalog_state(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let workspace = dir.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let workspace = fs::canonicalize(&workspace).unwrap_or(workspace);
    let home = dir.join("home");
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
    .expect("write session");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.set_agent_sessions_home_for_test(home);
    missing_all(&mut state);
    state.set_agent_cli_status_for_test("claude", installed("/usr/local/bin/claude", "2.1.0"));
    state.open_agent_catalog();
    settle_sessions(&mut state);
    (dir, state)
}

#[test]
fn catalog_lists_installed_agents_install_hints_and_workspace_sessions() {
    let (_dir, state) = catalog_state("agents_catalog_rows");
    let runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert_tree_keys_unique(&runtime);
    assert!(text.contains("key=agents.dialog"), "{text}");
    assert!(text.contains("key=agents.scrim"));
    assert!(text.contains("key=agents.launch.claude"));
    assert!(text.contains("key=agents.settings.claude"));
    assert!(text.contains("key=agents.install.codex"));
    assert!(text.contains("key=agents.install.copy.codex"));
    assert!(text.contains("key=agents.install.home.codex"));
    assert!(text.contains("key=agents.session.claude.sess-1"));
    assert!(text.contains("key=agents.resume.claude.sess-1"));
    assert!(text.contains("Fix the build"), "{text}");
    assert!(text.contains("15 tokens"));
    assert!(text.contains("v2.1.0"));
    assert!(text.contains("chatgpt.com/codex/install.sh"), "{text}");
    assert!(is_pressable(&runtime, "agents.launch.claude"));
    assert!(is_pressable(&runtime, "agents.resume.claude.sess-1"));
}

#[test]
fn expanded_settings_edit_fields_and_pick_models() {
    let (_dir, state) = catalog_state("agents_catalog_settings");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "agents.settings.claude");
    assert_eq!(runtime.state().agent_expanded(), Some("claude"));
    let text = runtime.tree_text().to_owned();
    assert_tree_keys_unique(&runtime);
    for key in [
        "agents.claude.field.args",
        "agents.claude.field.env",
        "agents.claude.field.prompt",
        "agents.claude.model.default",
        "agents.claude.model.sonnet",
    ] {
        assert!(text.contains(&format!("key={key} ")), "missing {key}");
    }
    click(&mut runtime, "agents.claude.field.args");
    assert!(runtime.state().agent_editing().is_some());
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("--verbose".into()));
    runtime.frame(0.0);
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Enter);
    runtime.frame(0.0);
    assert_eq!(
        runtime
            .state()
            .agent_cli("claude")
            .map(|cli| cli.args.as_str()),
        Some("--verbose")
    );
    click(&mut runtime, "agents.claude.model.sonnet");
    assert_eq!(
        runtime
            .state()
            .agent_cli("claude")
            .map(|cli| cli.model.as_str()),
        Some("sonnet")
    );
    click(&mut runtime, "agents.settings.claude");
    assert_eq!(runtime.state().agent_expanded(), None);
}

#[test]
fn rail_button_opens_catalog_and_scrim_closes_it() {
    let dir = temp_dir("agents_catalog_rail");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_agent_sessions_home_for_test(home);
    missing_all(&mut state);
    state.set_agent_cli_status_for_test("claude", installed("/usr/local/bin/claude", "2.1.0"));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "sidebar.agents.launch");
    assert!(runtime.state().agent_catalog_open());
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=agents.dialog"));
    runtime.pointer_move(12.0, 12.0);
    runtime.pointer_down(12.0, 12.0);
    runtime.pointer_up(12.0, 12.0);
    runtime.frame(0.0);
    assert!(!runtime.state().agent_catalog_open());
    assert!(!runtime.tree_text().contains("key=agents.dialog"));
}

#[test]
fn catalog_scrolls_inside_the_dialog() {
    let (_dir, state) = catalog_state("agents_catalog_scroll");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    runtime.state_mut().handle_scroll_at(756.0, 400.0, -600.0);
    runtime.frame(0.0);
    assert!(runtime.state().agent_catalog_scroll() > 0.0);
    runtime.state_mut().handle_scroll_at(756.0, 400.0, 10_000.0);
    runtime.frame(0.0);
    assert_eq!(runtime.state().agent_catalog_scroll(), 0.0);
}

#[cfg(unix)]
fn fake_failing_cli(dir: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("fake-claude");
    fs::write(&path, "#!/bin/sh\necho boom >&2\nexit 3\n").expect("write script");
    let mut perms = fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod");
    path.to_string_lossy().into_owned()
}

#[cfg(unix)]
#[test]
fn quick_failure_card_shows_command_and_retry_dismiss() {
    let dir = temp_dir("agents_catalog_failure");
    let workspace = dir.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let workspace = fs::canonicalize(&workspace).unwrap_or(workspace);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    missing_all(&mut state);
    state.set_agent_cli_status_for_test("claude", installed(&fake_failing_cli(&dir), "2.1.0"));
    assert!(state.launch_agent_cli("claude"));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        state.tick();
        if state.agent_failure().is_some() {
            break;
        }
        assert!(Instant::now() < end, "failure card did not appear");
        std::thread::yield_now();
    }
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert_tree_keys_unique(&runtime);
    assert!(text.contains("key=agent.failure"), "{text}");
    assert!(text.contains("Claude failed"));
    assert!(text.contains("exited with code 3"));
    assert!(text.contains("key=agent.failure.retry"));
    assert!(text.contains("key=agent.failure.dismiss"));
    click(&mut runtime, "agent.failure.retry");
    assert!(runtime.state().agent_failure().is_none());
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        runtime.state_mut().tick();
        if runtime.state().agent_failure().is_some() {
            break;
        }
        assert!(Instant::now() < end, "retry did not run the CLI again");
        std::thread::yield_now();
    }
    runtime.frame(0.0);
    click(&mut runtime, "agent.failure.dismiss");
    assert!(runtime.state().agent_failure().is_none());
    assert!(!runtime.tree_text().contains("key=agent.failure "));
}

#[cfg(unix)]
fn fake_unauthenticated_cli(dir: &std::path::Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("fake-codex");
    fs::write(
        &path,
        "#!/bin/sh\necho 'Error: Not logged in. Run codex login.' >&2\nexit 1\n",
    )
    .expect("write script");
    let mut perms = fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod");
    path.to_string_lossy().into_owned()
}

#[cfg(unix)]
#[test]
fn a_sign_in_failure_names_its_kind_and_offers_the_sign_in_command() {
    let dir = temp_dir("agents_catalog_auth_failure");
    let workspace = dir.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    missing_all(&mut state);
    state.set_agent_cli_status_for_test(
        "codex",
        installed(&fake_unauthenticated_cli(&dir), "0.130.0"),
    );
    assert!(state.launch_agent_cli("codex"));
    let end = Instant::now() + Duration::from_secs(10);
    while state.agent_failure().is_none() {
        state.tick();
        assert!(Instant::now() < end, "failure card did not appear");
        std::thread::yield_now();
    }
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert_tree_keys_unique(&runtime);
    assert!(text.contains("Not signed in"), "{text}");
    assert!(text.contains("key=agent.failure.action.0"), "{text}");
    assert!(text.contains("key=agent.failure.retry"));
    click(&mut runtime, "agent.failure.action.0");
    // The sign-in command runs in a terminal tab and the card is gone.
    assert!(runtime.state().agent_failure().is_none());
    assert!(runtime.state().terminal_screen().is_some());
}
