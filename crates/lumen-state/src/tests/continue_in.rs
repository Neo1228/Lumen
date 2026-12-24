//! A chat goes on in an agent terminal and back by the agent's session id, and selections in the
//! editor or a Markdown preview are quoted into the composer.

use std::fs;

use lumen_core::tabs::TabKind;

use super::support::*;
use crate::*;

fn open_in(state: &mut State, path: &str) {
    state.open_file(path);
    let want = path.to_owned();
    wait_for(state, move |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == want)
    });
}

fn menu_labels(state: &State, key: &str) -> Vec<String> {
    state
        .context_menu_entries(key)
        .into_iter()
        .map(|row| row.label)
        .collect()
}

#[cfg(unix)]
#[test]
fn a_chat_continues_in_a_terminal_and_back_by_the_same_session_id() {
    use std::os::unix::fs::PermissionsExt;

    let (mut state, dir) = fresh_state("continue-both");
    let home = dir.join("home");
    let script = dir.join("fake-claude");
    let out = dir.join("resume.log");
    fs::write(
        &script,
        "#!/bin/sh\nfor arg in \"$@\"; do printf '%s\\n' \"$arg\" >> \"$OUT_FILE\"; done\nprintf 'END\\n' >> \"$OUT_FILE\"\nsleep 5\n",
    )
    .expect("fake CLI");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    state.set_agent_sessions_home_for_test(home.clone());
    state.agent_history_test_home(home.clone());
    state.set_agent_cli_status_for_test(
        "claude",
        AgentCliStatus::Installed {
            path: script.to_string_lossy().into_owned(),
            version: Some("2.1.0".to_owned()),
        },
    );
    assert!(state.set_agent_env("claude", &format!("OUT_FILE={}", out.display())));

    state.new_session();
    let index = state.active_index();
    let chat = state.sessions[index].id.clone();
    let key = format!("tab.session.{chat}");
    state.load_agent_sessions();
    assert!(!menu_labels(&state, &key).contains(&"Continue in Terminal".to_owned()));
    state.continue_chat_in_terminal(index);
    assert_eq!(state.center_tab(), CenterTab::Chat, "nothing to resume yet");

    state.bind_chat_to_agent(&chat, "claude-cli", "sess-42", 0);
    assert!(menu_labels(&state, &key).contains(&"Continue in Terminal".to_owned()));
    state.run_menu_action(MenuAction::ContinueInTerminal(index));
    wait_for(&mut state, |_| {
        fs::read_to_string(&out).is_ok_and(|text| text.contains("END"))
    });
    let log = fs::read_to_string(&out).expect("resume log");
    assert_eq!(
        log.lines().take(2).collect::<Vec<_>>(),
        ["--resume", "sess-42"]
    );
    assert_eq!(state.center_tab(), CenterTab::Terminal);

    // The terminal's conversation, as the agent wrote it, opens as a chat bound to the id.
    let workspace = lumen_common::paths::canonicalize(dir.join("workspace")).expect("workspace");
    let project = home
        .join(".claude/projects")
        .join(agent_launch_sessions::claude_project_slug(&workspace));
    fs::create_dir_all(&project).expect("claude project dir");
    fs::write(
        project.join("sess-42.jsonl"),
        "{\"type\":\"user\",\"sessionId\":\"sess-42\",\"message\":{\"role\":\"user\",\"content\":\"hello there\"}}\n",
    )
    .expect("transcript");
    let before = state.sessions.len();
    state.run_terminal_action(TerminalAction::ContinueInChat);
    wait_for(&mut state, |s| s.sessions.len() > before);
    let opened = state.active_session().expect("new chat");
    assert_ne!(opened.id, chat);
    assert_eq!(
        opened.messages.first().map(|m| m.text.as_str()),
        Some("hello there")
    );
    let (id, history) = (opened.id.clone(), opened.messages.len());
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_eq!(state.provider, "claude-cli");
    let slot = state
        .agent_slot(&id, "claude-cli", history, history + 2)
        .expect("an agent slot");
    assert_eq!(
        slot.id().as_deref(),
        Some("sess-42"),
        "the next turn resumes"
    );
}

#[test]
fn the_editor_selection_is_quoted_with_its_place() {
    let (mut state, dir) = fresh_state("add-editor");
    fs::write(dir.join("workspace/a.rs"), "one\ntwo ```\nthree\n").expect("write");
    state.handle_resize(1400.0, 800.0);
    open_in(&mut state, "a.rs");
    state.enter_edit_mode();
    let editor = state.editor.as_mut().expect("editor");
    editor.anchor = Some(0);
    editor.cursor = "one\ntwo ```\n".len();
    state.run_menu_action(MenuAction::AddSelectionToChat { line: None });
    assert_eq!(state.center_tab(), CenterTab::Chat, "the composer is shown");
    assert_eq!(state.draft, "`a.rs:1-2`\n````rs\none\ntwo ```\n````\n\n");

    state.draft.clear();
    state.cursor = 0;
    state.select_tab_kind(TabKind::Editor("a.rs".into()));
    state.exit_edit_mode();
    state.run_menu_action(MenuAction::AddSelectionToChat { line: Some(2) });
    assert!(state.draft.starts_with("`a.rs:3`\n"), "{}", state.draft);
}

#[test]
fn a_markdown_preview_selection_is_quoted_with_its_file() {
    let (mut state, dir) = fresh_state("add-preview");
    fs::write(
        dir.join("workspace/notes.md"),
        "# Title\n\nAlpha beta gamma\n",
    )
    .expect("write");
    state.handle_resize(1400.0, 800.0);
    open_in(&mut state, "notes.md");
    // What the view reports for the second block, one column per char, 10px each.
    let line = SelectableLine {
        msg: 1,
        start: 0,
        len: 16,
        top: 100.0,
        bottom: 120.0,
        edges: (0..=16u8)
            .map(|col| 400.0 + f32::from(col) * 10.0)
            .collect(),
    };
    state.report_preview_lines("notes.md", vec![line]);
    assert!(state.selection_pointer_down(461.0, 110.0));
    assert!(state.selection_pointer_move(501.0, 110.0));
    state.selection_pointer_up();
    assert_eq!(state.chat_selection_text().as_deref(), Some("beta"));
    assert_eq!(state.preview_selection_columns(1, 0, 16), Some((6, 10)));
    assert_eq!(
        state.selection_columns(1, 0, 16),
        None,
        "not the transcript"
    );
    assert_eq!(
        menu_labels(&state, "viewer.page"),
        ["Add selection to chat"]
    );
    state.run_menu_action(MenuAction::QuoteChatSelection);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert!(
        state.draft.starts_with("`notes.md`\n> beta\n\n"),
        "{}",
        state.draft
    );
}
