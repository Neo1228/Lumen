//! Listing an ACP agent's options on demand, and renaming a session in it, with a stand-in
//! agent: a shell script that records what it is started with and told.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use lumen_common::testutil::{TestDir, wait_for as wait_until};
use lumen_input::KeyInput;

use super::support::{fresh_dir, wait_for};
use crate::*;

const ANSWERS: &str = r#"#!/bin/sh
dir=${0%/*}
echo started >> "$dir/log"
while read -r line; do
  printf '%s\n' "$line" >> "$dir/log"
  case "$line" in
    *'"initialize"'*) echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"options":{},"title":{}}}}}' ;;
    *'"session/options"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"configOptions":[{"id":"m","name":"Model","category":"model","type":"select","currentValue":"listed-1","options":[{"value":"listed-1","name":"Listed One"}]},{"id":"f","name":"Fast","category":"speed","type":"boolean","currentValue":false}]}}' ;;
    *'"session/set_title"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"title":"Renamed"}}' ;;
  esac
done
"#;

const BREAKS: &str = "#!/bin/sh\necho started >> \"${0%/*}/log\"\n";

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
        {"id": "stand", "command": program},
        {"id": "other", "command": program}
    ]);
    fs::write(data.join("acp_agents.json"), agents.to_string()).expect("agents");
    let state = State::new_with_data_dir(data);
    let log = dir.join("log");
    (state, dir, log)
}

fn starts(log: &PathBuf) -> usize {
    let text = fs::read_to_string(log).unwrap_or_default();
    text.lines().filter(|line| *line == "started").count()
}

fn listed(state: &State) -> bool {
    state.models.providers.find(PROVIDER, "listed-1").is_some()
}

#[test]
fn an_agent_starts_only_when_the_person_acts_on_it_and_the_answer_is_cached() {
    let (mut state, _dir, log) = stand_in("agent-options", ANSWERS);
    state.refresh_model_catalog();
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

    state.set_picker(PickerKind::Models);
    state.select_model(PROVIDER, "listed-1");
    assert!(!state.agent_options_pending(), "the cache answers");
    assert_eq!(starts(&log), 1);

    // The switch is this agent's own.
    assert_eq!(state.fast_switch(), Some(false));
    state.set_fast_switch(true);
    assert_eq!(state.fast_switch(), Some(true));
    state.select_model("acp-other", "default");
    assert_eq!(state.fast_switch(), None);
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
}
