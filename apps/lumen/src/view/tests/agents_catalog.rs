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
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    // Claude names its project folder after the directory it runs in, never after the verbatim
    // `\\?\` spelling that Windows canonicalisation returns.
    let cwd = state.raw().cwd.to_string_lossy().into_owned();
    assert!(!cwd.starts_with(r"\\?\"), "{cwd}");
    let home = dir.join("home");
    let slug = cwd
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
    // Codex ships a PowerShell installer for Windows and a shell one elsewhere.
    let installer = if cfg!(windows) {
        "chatgpt.com/codex/install.ps1"
    } else {
        "chatgpt.com/codex/install.sh"
    };
    assert!(text.contains(installer), "{text}");
    assert!(is_pressable(&runtime, "agents.launch.claude"));
    assert!(is_pressable(&runtime, "agents.resume.claude.sess-1"));
}

#[cfg(unix)]
fn fake_failing_cli(dir: &Path) -> String {
    let path = dir.join("fake-claude");
    lumen_common::testutil::write_script(&path, "#!/bin/sh\necho boom >&2\nexit 3\n");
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
fn fake_unauthenticated_cli(dir: &Path) -> String {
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

/// The `agents-registry` picture lists only the installed agent, so the fit of the registry rows
/// and of the install cards with long commands is audited here, over the whole scrolled list.
#[test]
fn long_registry_entries_and_install_cards_fit() {
    use super::fit_audit::audit_runtime;

    let package =
        "@a-rather-long-organisation-name/an-agent-with-a-very-long-package-name@12.34.567";
    let argument = format!(
        "--config=/opt/shared/agents/{}settings.json",
        "nested-".repeat(8)
    );
    let link = format!("https://agents.invalid/{}", "download-".repeat(10));
    let long = "An agent whose description runs far past the width of one catalog row ".repeat(3);
    let document = format!(
        r#"{{"version":"1.0.0","agents":[
        {{"id":"long-npx","name":"A registry agent with a name that does not fit in one row",
         "version":"12.34.567","license":"Apache-2.0 WITH LLVM-exception","description":"{long}",
         "distribution":{{"npx":{{"package":"{package}","args":["--acp","{argument}"]}}}}}},
        {{"id":"long-uvx","name":"Python agent","version":"0.3.1","license":"MIT",
         "description":"{long}","distribution":{{"uvx":{{"package":"python-agent==0.3.1"}}}}}},
        {{"id":"long-native","name":"Native agent","version":"2.0.0","license":"MIT",
         "description":"{long}","website":"{link}",
         "distribution":{{"binary":{{
             "darwin-aarch64":{{"cmd":"./native-agent"}},
             "linux-x86_64":{{"cmd":"./native-agent"}},
             "windows-x86_64":{{"cmd":"native-agent.exe"}}}}}}}}
    ]}}"#
    );
    let (_dir, mut state) = fresh("agent-registry-fit");
    missing_all(&mut state);
    state.open_agent_registry_for_test(&document);
    let command = state.agent_registry_rows()[0].command.clone();
    let installs = state.agent_clis().len();
    assert!(command.len() > 150, "{command}");

    let squeeze = |text: &str| text.split_whitespace().collect::<String>();
    let mut findings = Vec::new();
    let mut runtime = Runtime::new(state, view, (700.0, 948.0), Env::default());
    for language in [crate::state::Lang::En, crate::state::Lang::Ko] {
        for width in [700.0, 1512.0] {
            runtime.state_mut().set_language(language);
            runtime.state_mut().handle_resize(width, 948.0);
            runtime.resize(width, 948.0);
            let (mut shown, mut cards) = (String::new(), HashSet::new());
            let mut offset = 0.0;
            while offset < 9000.0 {
                runtime
                    .state_mut()
                    .set_agent_catalog_scroll_for_test(offset);
                runtime.mark_dirty();
                runtime.frame(0.0);
                let context = format!("{language:?} {width} @{offset}");
                audit_runtime(&runtime, "agents-registry-long", &context, &mut findings);
                for text in &runtime.scene().texts {
                    shown.push_str(&squeeze(&text.content));
                }
                for hit in &runtime.scene().hits {
                    if let Some(key) = hit.key.as_deref()
                        && key.starts_with("agents.install.copy.")
                    {
                        cards.insert(key.to_owned());
                    }
                }
                offset += 300.0;
            }
            assert!(shown.contains(&squeeze(&command)), "{width}: command cut");
            assert_eq!(
                cards.len(),
                installs,
                "{width}: install cards not all drawn"
            );
        }
    }
    let text: Vec<String> = findings
        .iter()
        .filter(|finding| finding.key.contains("agents.") && finding.category.starts_with("text"))
        .map(|finding| format!("{} {}", finding.identity(), finding.detail))
        .collect();
    assert!(text.is_empty(), "{}", text.join("\n"));
}
