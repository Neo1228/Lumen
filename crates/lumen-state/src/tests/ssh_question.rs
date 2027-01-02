//! The SSH question is painted over the remote panel, so it takes Escape first.

use crate::State;
use crate::remote_hosts::{AskpassPrompt, RemoteTab};
use lumen_input::KeyInput;

#[test]
fn one_escape_declines_the_question_and_keeps_the_panel_search() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-state", "ssh-question");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.scene_remote_panel(RemoteTab::Text);
    state.remote_panel_set_query("needle");
    let (reply, _answer) = std::sync::mpsc::channel();
    state.app.settings_ui.remote.question = Some(AskpassPrompt::seeded("Password: ", reply));

    state.handle_key(KeyInput::Escape);

    assert!(state.askpass_prompt().is_none());
    assert_eq!(
        state.remote_panel().map(|panel| panel.query.as_str()),
        Some("needle")
    );
}
