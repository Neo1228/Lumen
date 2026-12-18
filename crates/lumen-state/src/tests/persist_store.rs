//! State tests: on-disk store, log recovery, delta saves and external-write merging.

use std::fs;
use std::time::Instant;

use super::support::*;
use crate::approvals::*;
use crate::model::*;
use crate::persist::*;
use crate::types::*;
use crate::*;
use lumen_core::dock::{PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::TabKind;
#[cfg(unix)]
use lumen_input::KeyInput;
use lumen_integrations::keepawake::KeepAwakeMode;

#[test]
fn duplicate_session_ids_are_repaired_on_restart() {
    let dir = fresh_dir("dup-ids");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let duplicate = state.sessions[0].clone();
    state.sessions.push(duplicate);
    state.save();
    let reloaded = State::new_with_data_dir(dir.to_path_buf());
    let mut ids: Vec<&str> = reloaded.sessions.iter().map(|s| s.id.as_str()).collect();
    ids.sort();
    let unique = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), unique, "ids={ids:?}");
    assert!(reloaded.sessions.iter().all(|s| !s.id.is_empty()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_store_recovers_from_rotated_log() {
    let dir = fresh_dir("rotated-log");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let title = state
        .active_session()
        .map(|session| session.title.clone())
        .unwrap_or_default();
    state.save();
    let log = dir.join("sessions.log.jsonl");
    let rotated = dir.join("sessions.log.jsonl.1");
    if log.exists() {
        let _ = fs::rename(&log, &rotated);
    }
    let _ = fs::write(dir.join("sessions.json"), "{broken");
    let recovered = State::new_with_data_dir(dir.to_path_buf());
    assert!(recovered.sessions.iter().any(|s| s.title == title));
    assert!(
        recovered.status.contains("Recovered"),
        "status={}",
        recovered.status
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn session_restore_persists_ui_state_and_viewer() {
    let dir = fresh_dir("restore-ui");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "line 1\nline 2\nline 3\n");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    assert!(state.viewer.is_some());
    state.viewer_scroll = 42.0;
    state.sidebar_open = false;
    state.inspector_open = true;
    state.inspector_wide = true;
    state.set_approval_mode(ApprovalMode::Ask);
    state.draft = "unsent draft".into();
    state.cursor = 6;
    state.handle_command("/checkpoint --comment \"restoring\" --workspace-status in-progress");
    state.mark_dirty();
    state.save();

    let loaded = State::new_with_data_dir(data.clone());
    assert_eq!(loaded.draft, "unsent draft");
    assert_eq!(loaded.cursor, 6);
    assert!(!loaded.sidebar_open);
    assert!(loaded.inspector_open);
    assert!(loaded.inspector_wide);
    assert_eq!(loaded.approval_mode, ApprovalMode::Ask);
    let meta = loaded.active_workspace_meta().cloned().unwrap_or_default();
    assert_eq!(meta.status, "in-progress");
    assert_eq!(meta.comment, "restoring");
    assert!(
        loaded
            .recent_files
            .iter()
            .any(|path| path.contains("note.txt"))
    );
    let mut loaded = loaded;
    wait_for(&mut loaded, |s| s.viewer.is_some());
    let viewer = loaded.viewer.as_ref();
    assert!(viewer.is_some(), "restored viewer missing");
    if let Some(viewer) = viewer {
        assert!(viewer.path.contains("note.txt"));
    }
    assert!((loaded.viewer_scroll - 42.0).abs() < 0.01);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn store_with_missing_fields_still_loads() {
    let dir = fresh_dir("missing-fields");
    let data = dir.join("data");
    let _ = fs::create_dir_all(&data);
    let minimal = r#"{"sessions":[{"title":"Kept","messages":[{"role":"User","text":"hello"}]}]}"#;
    let _ = fs::write(data.join("sessions.json"), minimal);
    let state = State::new_with_data_dir(data.clone());
    assert_eq!(state.sessions.len(), 1, "status={}", state.status);
    assert_eq!(state.sessions[0].title, "Kept");
    assert_eq!(state.sessions[0].messages.len(), 1);
    assert_eq!(state.sessions[0].messages[0].text, "hello");
    assert!(!state.sessions[0].id.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn future_version_store_is_backed_up_before_overwrite() {
    let dir = fresh_dir("future-version");
    let data = dir.join("data");
    let _ = fs::create_dir_all(&data);
    let future =
        r#"{"version":99,"sessions":[{"title":"Future","messages":[]}],"shiny_new_field":{"x":1}}"#;
    let _ = fs::write(data.join("sessions.json"), future);
    let mut state = State::new_with_data_dir(data.clone());
    state.new_session();
    let backups: Vec<String> = fs::read_dir(&data)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let backup = backups.iter().find(|name| name.contains("v99"));
    let kept = backup
        .and_then(|name| fs::read_to_string(data.join(name)).ok())
        .unwrap_or_default();
    assert!(kept.contains("shiny_new_field"), "backups={backups:?}");
    let _ = fs::remove_dir_all(&dir);
}

/// Typing and idle saves must not re-serialize or rewrite the transcript.
#[test]
fn save_reuses_transcript_and_draft_edits_skip_main_file() {
    let (mut state, dir) = big_state("save-probe", 30, 200, 1500);
    let total: usize = state
        .sessions
        .iter()
        .map(|s| s.messages.iter().map(|m| m.text.len()).sum::<usize>())
        .sum();
    let started = Instant::now();
    state.save();
    let first = started.elapsed();
    let stats = &state.store.save_stats;
    let (ser0, main0) = (stats.session_serializations.get(), stats.main_writes.get());
    let started = Instant::now();
    for _ in 0..5 {
        state.save();
    }
    let unchanged = started.elapsed() / 5;
    let started = Instant::now();
    for index in 0..5 {
        state.draft = format!("typing {index}");
        state.save();
    }
    let draft_edit = started.elapsed() / 5;
    println!(
        "transcript={}KB first_save={first:?} unchanged_save={unchanged:?} draft_save={draft_edit:?}",
        total / 1024
    );
    let stats = &state.store.save_stats;
    assert_eq!(
        stats.session_serializations.get(),
        ser0,
        "transcript re-serialized"
    );
    assert_eq!(
        stats.main_writes.get(),
        main0,
        "main store rewritten for idle/draft saves"
    );
    assert!(stats.draft_writes.get() >= 5);
    assert!(
        unchanged < first / 4,
        "unchanged save should be cheap: {unchanged:?} vs {first:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn draft_survives_restart_via_sidecar_and_ignores_corruption() {
    let dir = fresh_dir("draft-sidecar");
    let data = dir.join("data");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.draft = "unsent thought".into();
        state.cursor = 6;
        state.save();
    }
    let state = State::new_with_data_dir(data.clone());
    assert_eq!(state.draft, "unsent thought");
    assert_eq!(state.cursor, 6);
    let _ = fs::write(data.join(DRAFT_FILE), "{broken");
    let state = State::new_with_data_dir(data.clone());
    assert!(state.draft.is_empty() || state.draft == "unsent thought");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn transcript_change_is_saved_even_when_ui_state_is_unchanged() {
    let (mut state, dir) = fresh_state("transcript-change");
    state.save();
    let before = state.store.save_stats.main_writes.get();
    state.sessions[0].messages.push(Msg::user("hello"));
    state.save();
    assert_eq!(state.store.save_stats.main_writes.get(), before + 1);
    if let Some(msg) = state.sessions[0].messages.last_mut() {
        msg.text.push_str(" world");
    }
    state.save();
    assert_eq!(state.store.save_stats.main_writes.get(), before + 2);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn exited_terminal_stops_fast_polling_and_enter_restarts_it() {
    let (mut state, dir) = fresh_state("terminal-exit");
    match exited_terminal(&mut state) {
        None => return,
        Some(seen) => assert!(seen, "shell exit never detected"),
    }
    assert!(
        !state.terminal_visible_live(),
        "dead shell must not keep 40ms polling"
    );
    state.handle_key(KeyInput::Text("ls".into()));
    assert!(
        state.status.contains("Terminal exited"),
        "status={}",
        state.status
    );
    assert!(
        state
            .term
            .session
            .as_ref()
            .is_some_and(|terminal| terminal.exited)
    );
    state.handle_key(KeyInput::Enter);
    assert!(
        state
            .term
            .session
            .as_ref()
            .is_some_and(|terminal| !terminal.exited)
    );
    assert!(state.terminal_visible_live());
    if let Some(terminal) = state.term.session.as_mut() {
        terminal.kill();
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closing_last_dock_tab_removes_the_group_and_restores_focus() {
    let (mut state, dir) = fresh_state("dock-last-tab");
    state.open_tab_in_split(TabKind::Settings, SplitAxis::Vertical);
    let group = state
        .dock()
        .leaf_groups()
        .into_iter()
        .find(|group| *group != PRIMARY_GROUP);
    let Some(group) = group else {
        panic!("opening a tab in a split must create a second group");
    };
    state.set_focused_group(group);
    state.close_group_tab(group, &TabKind::Settings);
    assert!(state.dock().group(group).is_none());
    assert_eq!(state.focused_group(), PRIMARY_GROUP);
    assert!(!state.dock().is_split());
    assert!(
        state
            .dock()
            .leaf_groups()
            .iter()
            .all(|g| *g == PRIMARY_GROUP)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn settings_toggles_persist_across_restart() {
    let dir = fresh_dir("toggles");
    let data = dir.join("data");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.set_vim_mode(true);
        state.set_format_on_save(true);
        state.set_notifications(true);
        state.set_keepawake_mode(KeepAwakeMode::Always);
        state.set_approval_mode(ApprovalMode::Ask);
        state.set_theme(false);
        // Slash forms must persist too.
        state.handle_command("/vim off");
        state.handle_command("/vim on");
    }
    let state = State::new_with_data_dir(data.clone());
    assert!(state.vim_mode, "vim mode lost on restart");
    assert!(state.format_on_save, "format on save lost on restart");
    assert!(state.notifications);
    assert_eq!(state.keepawake_mode, KeepAwakeMode::Always);
    assert_eq!(state.approval_mode, ApprovalMode::Ask);
    assert!(!state.theme_dark);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn desktop_save_keeps_sessions_appended_by_ask() {
    let (mut desktop, mut ask, dir) = open_pair("ask-vs-desktop");
    let ask_id = push_session_with(&mut ask, "from ask");
    ask.save();
    let desktop_id = push_session_with(&mut desktop, "from desktop");
    desktop.save();
    let ids = disk_ids(&dir.join("data"));
    assert!(ids.contains(&ask_id), "ask session was clobbered: {ids:?}");
    assert!(ids.contains(&desktop_id));
    assert!(desktop.sessions.iter().any(|s| s.id == ask_id));
    assert_eq!(
        desktop.sessions[desktop.active_index()].id,
        desktop_id,
        "active session must survive the merge"
    );
}

#[test]
fn ask_save_keeps_sessions_created_by_desktop() {
    let (mut desktop, mut ask, dir) = open_pair("desktop-vs-ask");
    let desktop_id = push_session_with(&mut desktop, "from desktop");
    desktop.save();
    let ask_id = push_session_with(&mut ask, "from ask");
    ask.save();
    let ids = disk_ids(&dir.join("data"));
    assert!(
        ids.contains(&desktop_id) && ids.contains(&ask_id),
        "{ids:?}"
    );
}

#[test]
fn ask_save_does_not_overwrite_desktop_settings() {
    let (mut desktop, mut ask, dir) = open_pair("ask-settings");
    desktop.sidebar_width = 333.0;
    desktop.theme_dark = !desktop.theme_dark;
    desktop.save();
    push_session_with(&mut ask, "from ask");
    ask.save();
    let reloaded = State::new_with_data_dir(dir.join("data"));
    assert!((reloaded.sidebar_width - 333.0).abs() < f32::EPSILON);
    assert_eq!(reloaded.theme_dark, desktop.theme_dark);
    assert!(reloaded.sessions.iter().any(|s| s.title == "from ask"));
}

#[test]
fn external_edit_of_untouched_session_replaces_ours() {
    let (mut desktop, mut ask, _dir) = open_pair("external-edit");
    let id = push_session_with(&mut desktop, "shared");
    desktop.save();
    assert!(ask.ingest_external_sessions());
    if let Some(session) = ask.sessions.iter_mut().find(|s| s.id == id) {
        session.messages.push(Msg::user("appended by ask"));
    }
    ask.save();
    assert!(desktop.ingest_external_sessions());
    let merged = desktop.sessions.iter().find(|s| s.id == id);
    assert_eq!(merged.map(|s| s.messages.len()), Some(2));
}

#[test]
fn session_new_rename_fork_delete_flow_survives_restart() {
    let dir = fresh_dir("flow-sessions");
    let data = dir.join("data");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.handle_command("/new");
        state.handle_command("/rename Alpha");
        state.handle_command("/fork Beta");
        assert_eq!(state.sessions[0].title, "Beta");
        assert_eq!(
            state.sessions[0].parent_id,
            Some(state.sessions[1].id.clone())
        );
        state.handle_command("/new");
        state.handle_command("/rename Gamma");
        let before = state.sessions.len();
        state.handle_command("/delete");
        assert_eq!(state.sessions.len(), before - 1);
        assert!(!titles(&state).contains(&"Gamma".to_owned()));
        assert_eq!(state.status, "Session deleted");
        // The deleted session's tab is gone and the active session is a real one.
        let active = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        assert!(state.tabs().tabs.contains(&TabKind::Session(active)));
    }
    let state = State::new_with_data_dir(data);
    let names = titles(&state);
    assert!(names.contains(&"Alpha".to_owned()) && names.contains(&"Beta".to_owned()));
    assert!(
        !names.contains(&"Gamma".to_owned()),
        "deleted session came back: {names:?}"
    );
}

#[test]
fn tab_close_reorder_and_restore_flow() {
    let dir = fresh_dir("flow-tabs");
    let data = dir.join("data");
    let ids: Vec<String>;
    {
        let mut state = State::new_with_data_dir(data.clone());
        for name in ["One", "Two", "Three"] {
            state.handle_command("/new");
            state.handle_command(&format!("/rename {name}"));
        }
        ids = state
            .sessions
            .iter()
            .filter(|s| ["One", "Two", "Three"].contains(&s.title.as_str()))
            .map(|s| s.id.clone())
            .collect();
        assert_eq!(ids.len(), 3);
        let strip_len = state.tabs().tabs.len();
        state.bench.reorder(PRIMARY_GROUP, 0, strip_len - 1);
        // Dragging a tab selects it; go back to the session that is showing.
        state.select_tab_kind(TabKind::Session(ids[0].clone()));
        let order_after_move = state.tabs().tabs.clone();
        // Close one tab: the session stays, the tab goes.
        state.close_tab(&ids[0]);
        assert!(
            !state
                .tabs()
                .tabs
                .contains(&TabKind::Session(ids[0].clone()))
        );
        assert!(
            state.sessions.iter().any(|s| s.id == ids[0]),
            "closing a tab keeps the session"
        );
        assert!(state.tabs().tabs.len() < order_after_move.len());
        state.save();
    }
    let state = State::new_with_data_dir(data);
    assert!(
        !state
            .tabs()
            .tabs
            .contains(&TabKind::Session(ids[0].clone())),
        "closed tab restored"
    );
    assert!(state.sessions.iter().any(|s| s.id == ids[0]));
    let active = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(state.tabs().tabs.contains(&TabKind::Session(active)));
}

#[test]
fn terminal_create_restart_and_close_flow() {
    let (mut state, _dir) = fresh_state("flow-terminal");
    state.handle_command("/terminal");
    assert!(
        state.term.session.is_some(),
        "no pty available (is /dev/ptmx accessible?): {:?}",
        state.terminal_error
    );
    assert!(state.tabs().tabs.contains(&TabKind::Terminal));
    assert_eq!(state.center_tab(), CenterTab::Terminal);
    state.handle_command("/terminal restart");
    assert_eq!(state.status, "Terminal restarted");
    assert!(state.term.session.is_some());
    state.handle_command("/terminal close");
    assert!(
        !state.tabs().tabs.contains(&TabKind::Terminal),
        "/terminal close must remove the terminal tab"
    );
    assert_eq!(state.center_tab(), CenterTab::Chat);
    if let Some(mut terminal) = state.term.session.take() {
        terminal.kill();
    }
}

#[test]
fn rewind_truncates_before_user_message_and_restores() {
    let (mut state, dir) = fresh_state("rewind");
    if let Some(session) = state.active_session_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("one"));
        session.messages.push(Msg::assistant("a1"));
        session.messages.push(Msg::user("two"));
        session.messages.push(Msg::assistant("a2"));
    }
    assert!(
        !state.rewind_to_message(1),
        "assistant rows cannot be targets"
    );
    state.handle_command("/rewind");
    assert_eq!(state.active_session().map(|s| s.messages.len()), Some(2));
    assert_eq!(state.draft, "two");
    state.handle_command("/rewind restore");
    assert_eq!(state.active_session().map(|s| s.messages.len()), Some(4));
    state.handle_command("/rewind 2");
    assert_eq!(state.active_session().map(|s| s.messages.len()), Some(0));
    assert_eq!(state.draft, "one");
    state.handle_command("/rewind restore");
    assert_eq!(state.active_session().map(|s| s.messages.len()), Some(4));
    state.handle_command("/rewind 5");
    assert_eq!(state.status, "Nothing to rewind");
    state.handle_command("/rewind x");
    assert!(state.status.starts_with("Usage: /rewind"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn session_id_repair_never_steals_a_later_existing_id() {
    let dir = fresh_dir("session-id-collision");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let mut blank = state.sessions[0].clone();
    blank.id.clear();
    blank.updated = 100;
    let mut existing = blank.clone();
    existing.id = "s1-100".into();
    existing.title = "Existing".into();
    state.sessions = vec![blank, existing];
    state.counter = 0;
    state.ensure_session_ids();
    assert_eq!(state.sessions[1].id, "s1-100");
    assert_ne!(state.sessions[0].id, "s1-100");
    assert_ne!(state.sessions[0].id, state.sessions[1].id);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn polling_for_another_process_never_reads_the_store_on_the_ui_thread() {
    let (mut desktop, mut ask, _dir) = open_pair("poll-async");
    let id = push_session_with(&mut ask, "from the other process");
    ask.save();
    desktop.store.session_sync.reader = gated_store_read;
    assert!(
        !desktop.poll_external_sessions(),
        "the read is gated: nothing can have merged yet"
    );
    assert!(desktop.store.session_sync.read.is_some());
    assert!(desktop.has_pending_io());
    assert!(!desktop.sessions.iter().any(|s| s.id == id));
    release(desktop.store.path.parent().expect("store dir"));
    wait_for(&mut desktop, |s| s.sessions.iter().any(|s| s.id == id));
    assert!(desktop.store.session_sync.read.is_none());
    // The tree's git status read may still be in flight: it is real pending work, so wait for it.
    wait_for(&mut desktop, |s| !s.has_pending_io());
}

#[test]
fn a_save_before_the_poll_lands_merges_first_and_drops_the_stale_read() {
    let (mut desktop, mut ask, _dir) = open_pair("poll-vs-save");
    let id = push_session_with(&mut ask, "from the other process");
    ask.save();
    desktop.store.session_sync.reader = gated_store_read;
    desktop.poll_external_sessions();
    // The desktop writes before the poll's read returned: the save merges the other process's
    // session itself (it must not overwrite it), and the late read changes nothing.
    desktop.new_session();
    desktop.save();
    assert!(desktop.sessions.iter().any(|s| s.id == id));
    release(desktop.store.path.parent().expect("store dir"));
    let count = desktop.sessions.len();
    wait_for(&mut desktop, |s| s.store.session_sync.read.is_none());
    assert_eq!(desktop.sessions.len(), count);
    let reloaded =
        State::new_with_data_dir(desktop.store.path.parent().expect("dir").to_path_buf());
    assert!(reloaded.sessions.iter().any(|s| s.id == id));
}
