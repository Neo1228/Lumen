//! Listing an ACP agent's options on demand, and renaming a session in it, with a stand-in
//! agent: a shell script that records what it is started with and told.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use lumen_common::testutil::{TestDir, wait_for as wait_until};
use lumen_input::KeyInput;

use super::support::{CEILING, fresh_dir, pid_is_alive, wait_for};
use crate::*;

const ANSWERS: &str = r#"#!/bin/sh
dir=${0%/*}
echo started >> "$dir/log"
echo "in $PWD" >> "$dir/log"
model=$(cat "$dir/model" 2>/dev/null || echo listed-1)
while read -r line; do
  printf '%s\n' "$line" >> "$dir/log"
  case "$line" in
    *'"initialize"'*) echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"options":{},"title":{}}}}}' ;;
    *'"session/options"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"configOptions":[{"id":"m","name":"Model","category":"model","type":"select","currentValue":"'"$model"'","options":[{"value":"'"$model"'","name":"Listed One"}]},{"id":"f","name":"Fast","category":"speed","type":"boolean","currentValue":false}]}}' ;;
    *'"session/set_title"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"title":"Renamed"}}' ;;
  esac
done
"#;

const BREAKS: &str = "#!/bin/sh\necho started >> \"${0%/*}/log\"\n";

/// Starts, says so with its process id, and then neither answers nor ends on its own.
const HANGS: &str = "#!/bin/sh\ntrap '' HUP TERM\necho $$ > \"${0%/*}/pid.new\"\nmv \"${0%/*}/pid.new\" \"${0%/*}/pid\"\nwhile :; do sleep 1; done\n";

const PROVIDER: &str = "acp-stand";

/// A state whose data folder knows the agent `acp-stand`, running `script`.
fn stand_in(tag: &str, script: &str) -> (State, TestDir, PathBuf) {
    let dir = fresh_dir(tag);
    let data = dir.join("data");
    fs::create_dir_all(&data).expect("data");
    let program = dir.join("agent.sh");
    fs::write(&program, script).expect("script");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("mode");
    let agents = serde_json::json!([
        {"id": "other", "command": program},
        {"id": "stand", "command": program}
    ]);
    fs::write(data.join("acp_agents.json"), agents.to_string()).expect("agents");
    let mut state = State::new_with_data_dir(data);
    let workspace = dir.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    state.set_workspace(&workspace);
    // On a machine without a CLI the default would be one of the two stand-ins.
    state.models.provider = "missing-provider".into();
    state.models.model = "missing-model".into();
    let log = dir.join("log");
    (state, dir, log)
}

fn starts(log: &PathBuf) -> usize {
    let text = fs::read_to_string(log).unwrap_or_default();
    text.lines().filter(|line| *line == "started").count()
}

/// The folder the agent was last started in.
fn started_in(log: &PathBuf) -> PathBuf {
    let text = fs::read_to_string(log).expect("log");
    let folder = text.lines().rev().find_map(|line| line.strip_prefix("in "));
    PathBuf::from(folder.expect("folder"))
}

fn canonical(path: &Path) -> PathBuf {
    lumen_common::paths::canonicalize(path).expect("folder")
}

fn listed(state: &State) -> bool {
    state.models.providers.find(PROVIDER, "listed-1").is_some()
}

#[test]
fn an_agent_starts_only_when_the_person_acts_on_it_and_the_answer_is_cached() {
    let (mut state, dir, log) = stand_in("agent-options", ANSWERS);
    for _ in 0..3 {
        state.tick();
    }
    state.set_picker(PickerKind::Models);
    assert!(
        !state.agent_options_pending(),
        "another provider is selected"
    );
    state.set_picker(PickerKind::None);
    assert_eq!(starts(&log), 0, "nothing starts by itself");

    state.select_model(PROVIDER, "default");
    assert!(matches!(
        state.agent_options_line(),
        Some(AgentOptionsLine::Loading(_))
    ));
    wait_for(&mut state, |state| !state.agent_options_pending());
    assert!(listed(&state));
    assert_eq!(state.agent_options_line(), None);
    assert_eq!(starts(&log), 1);
    assert_eq!(started_in(&log), canonical(&dir.join("workspace")));

    state.set_picker(PickerKind::Models);
    state.select_model(PROVIDER, "listed-1");
    assert!(!state.agent_options_pending(), "the cache answers");
    assert_eq!(starts(&log), 1);

    // The switch is this agent's own.
    assert_eq!(state.fast_switch(), Some(false));
    state.set_fast_switch(true);
    assert_eq!(state.fast_switch(), Some(true));
    // Asked before the choice: the listing it starts may answer at any moment.
    assert_eq!(lumen_provider::fast_switch("acp-other"), None);
    state.select_model("acp-other", "default");
    wait_for(&mut state, |state| !state.agent_options_pending());
    assert_eq!(state.fast_switch(), Some(false));
}

#[test]
fn a_listing_that_fails_is_one_line_and_the_models_stay() {
    let (mut state, _dir, _log) = stand_in("agent-options-fail", BREAKS);
    state.select_model(PROVIDER, "default");
    wait_for(&mut state, |state| !state.agent_options_pending());
    assert!(matches!(
        state.agent_options_line(),
        Some(AgentOptionsLine::Failed(_))
    ));
    assert!(state.models.providers.find(PROVIDER, "default").is_some());
}

#[test]
fn renaming_a_session_renames_it_in_the_agent() {
    let (mut state, dir, log) = stand_in("agent-rename", ANSWERS);
    state.new_session();
    let index = state.active_index();
    let session = state.active_session().expect("session").id.clone();
    let data = dir.join("data");
    // The chat ran in another folder than the open one.
    let home = dir.join("elsewhere");
    fs::create_dir_all(&home).expect("home");
    state.note_session_home(&session, &home);
    state
        .chat
        .approval
        .agent_sessions
        .bind(&data, &session, PROVIDER, "sess-9", 0, 0);
    state.open_confirm_rename_session(index);
    for _ in 0..64 {
        state.handle_key(KeyInput::Backspace);
    }
    state.handle_key(KeyInput::Text("Renamed".to_owned()));
    state.handle_key(KeyInput::Enter);
    wait_until("the agent to hear the new title", || {
        fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .any(|line| {
                line.contains(r#""session/set_title""#)
                    && line.contains(r#""sessionId":"sess-9""#)
                    && line.contains(r#""title":"Renamed""#)
            })
    });
    assert_eq!(started_in(&log), canonical(&home));
}

/// The background refresh asks the CLIs it may ask, and no ACP agent.
#[test]
fn the_background_refresh_starts_no_acp_agent() {
    let (state, dir, log) = stand_in("agent-options-refresh", ANSWERS);
    let claude = dir.join("claude.sh");
    fs::write(&claude, "#!/bin/sh\necho asked > \"${0%/*}/claude-log\"\n").expect("script");
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).expect("mode");
    let data = dir.join("data");
    let mut registry = lumen_provider::ProviderRegistry::discover_in(&data);
    registry.ask_only_claude_at(claude);
    assert!(registry.find(PROVIDER, "default").is_some());
    let _ = model_catalog::refreshed(&registry, &data);
    assert!(dir.join("claude-log").exists(), "the refresh did ask");
    assert_eq!(starts(&log), 0);
    assert!(!listed(&state));
}

#[test]
fn a_model_that_is_gone_is_replaced_within_its_provider_and_said() {
    let (mut state, dir, log) = stand_in("agent-options-gone", ANSWERS);
    state.select_model(PROVIDER, "default");
    wait_for(&mut state, |state| !state.agent_options_pending());
    state.select_model(PROVIDER, "listed-1");
    // The day is over, and the agent offers another model by now.
    fs::write(dir.join("model"), "listed-2").expect("model");
    let file = dir.join("data").join("model-catalog.json");
    let text = fs::read_to_string(&file).expect("catalog");
    let mut catalog: serde_json::Value = serde_json::from_str(&text).expect("json");
    catalog["providers"][PROVIDER]["fetched"] = 1.into();
    fs::write(&file, catalog.to_string()).expect("catalog");
    state.set_picker(PickerKind::Models);
    assert!(state.agent_options_pending());
    wait_for(&mut state, |state| !state.agent_options_pending());
    assert_eq!(starts(&log), 2);
    assert!(state.models.providers.find(PROVIDER, "listed-2").is_some());
    let chosen = (&*state.models.provider, &*state.models.model);
    assert_eq!(chosen, (PROVIDER, "default"));
    let said = state.status.text();
    assert!(said.contains("listed-1 is no longer offered"), "{said}");
}

#[test]
fn a_changed_program_is_not_started_for_a_list_or_a_title() {
    let (mut state, dir, log) = stand_in("agent-options-changed", ANSWERS);
    state.select_model(PROVIDER, "default");
    wait_for(&mut state, |state| !state.agent_options_pending());
    assert_eq!(starts(&log), 1);
    let program = dir.join("agent.sh");
    fs::write(&program, format!("{ANSWERS}# another build\n")).expect("script");
    let registry = Arc::clone(&state.models.providers);
    let calls = lumen_provider::AgentCalls::default();
    assert_eq!(
        registry.list_agent_options(PROVIDER, &dir, &calls),
        Some(false)
    );
    assert!(!registry.rename_agent_session(PROVIDER, "sess-9", "Renamed", &dir, &calls));
    assert_eq!(starts(&log), 1, "it waits for the person's approval");
}

#[test]
fn a_plugin_lists_no_agent() {
    let (mut state, _dir, log) = stand_in("agent-options-plugin", ANSWERS);
    state.set_agent_default_surface(AgentSurface::Chat);
    for (method, params) in [
        ("agent.launch", serde_json::json!({"agent": "stand"})),
        ("commands.run", serde_json::json!({"command": "/models"})),
    ] {
        state.perform_plugin_effect(lumen_workspace::plugins::v2::bridge::Effect {
            plugin: "acme.tools".to_owned(),
            method: method.to_owned(),
            params,
        });
        assert_eq!(state.models.provider, PROVIDER, "{method}");
        assert!(!state.agent_options_pending(), "{method}");
    }
    assert_eq!(starts(&log), 0);
    // The person's own act on the same agent does start it.
    state.set_picker(PickerKind::Models);
    assert!(state.agent_options_pending());
    wait_for(&mut state, |state| !state.agent_options_pending());
    assert_eq!(starts(&log), 1);
}

/// Closing the window ends an agent that is being asked, whatever it ignores.
#[test]
fn quitting_ends_an_agent_that_is_listing_or_renaming() {
    for rename in [false, true] {
        let (mut state, dir, _log) = stand_in("agent-options-quit", HANGS);
        if rename {
            state.new_session();
            let session = state.active_session().expect("session").id.clone();
            let sessions = &mut state.chat.approval.agent_sessions;
            sessions.bind(&dir.join("data"), &session, PROVIDER, "sess-9", 0, 0);
            state.rename_in_agents(&session, "Renamed");
        } else {
            state.select_model(PROVIDER, "default");
        }
        wait_until("the agent to start", || dir.join("pid").exists());
        let pid = fs::read_to_string(dir.join("pid")).expect("pid");
        let pid = pid.trim().parse().expect("number");
        assert!(pid_is_alive(pid));
        if !rename {
            // A `State` under test waits for its jobs, which would hide a listing no one ends.
            let calls = state.models.agent_options.calls.clone();
            assert!(calls.end(CEILING));
            assert!(!pid_is_alive(pid), "the listing was not registered");
        }
        drop(state);
        assert!(
            !pid_is_alive(pid),
            "rename {rename}: it outlived the window"
        );
    }
}
