//! State tests: terminal panes and their lifecycle.

use std::fs;

use super::support::*;
use crate::approvals::*;
#[cfg(unix)]
use crate::tabs::*;
use crate::types::*;
use crate::*;
use lumen_core::dock::PRIMARY_GROUP;
#[cfg(unix)]
use lumen_core::dock::SplitAxis;
use lumen_core::tabs::{TabKind, TabModel};
use lumen_input::KeyInput;
use lumen_integrations::keepawake::KeepAwakeMode;
#[cfg(unix)]
use lumen_terminal::terminal::TerminalSession;

#[test]
fn terminal_focus_and_primary_group_cycle_stay_consistent() {
    let dir = fresh_dir("terminal-focus");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.term.session = None;
    state.show_center(CenterTab::Terminal);
    state.set_focus(FocusArea::Terminal);
    assert!(!state.terminal_input_active());
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert_eq!(state.focus(), FocusArea::Chat);

    state.new_session();
    let ids: Vec<String> = state
        .sessions
        .iter()
        .take(2)
        .map(|session| session.id.clone())
        .collect();
    let mut tabs = TabModel::new(ids[0].clone());
    tabs.open_session(&ids[1]);
    state.replace_tabs(tabs);
    state.cycle_group_tab(PRIMARY_GROUP, 1);
    assert_eq!(
        state.active_session().map(|session| session.id.as_str()),
        Some(ids[0].as_str())
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terminal_grid_tracks_sidebar_width() {
    let dir = fresh_dir("terminal-grid");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.sidebar_open = true;
    state.sidebar_width = 280.0;
    let narrow_sidebar = state.terminal_grid_size();
    state.sidebar_width = 450.0;
    let wide_sidebar = state.terminal_grid_size();
    assert_ne!(narrow_sidebar, wide_sidebar);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tabs_settings_and_terminal_state_work() {
    let dir = fresh_dir("tabs-settings");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let first_id = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    assert!(!first_id.is_empty());
    assert!(
        state
            .tabs()
            .tabs
            .contains(&TabKind::Session(first_id.clone()))
    );
    state.new_session();
    let second_id = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    assert!(
        state
            .tabs()
            .tabs
            .contains(&TabKind::Session(second_id.clone()))
    );
    assert!(state.tabs().tabs.len() >= 2);
    state.close_tab(&second_id);
    assert!(
        !state
            .tabs()
            .tabs
            .contains(&TabKind::Session(second_id.clone()))
    );
    state.select_tab_kind(TabKind::Session(first_id.clone()));
    assert_eq!(
        state.active_session().map(|s| s.id.as_str()),
        Some(first_id.as_str())
    );
    state.show_settings();
    assert_eq!(state.center_tab(), CenterTab::Settings);
    assert!(state.tabs().tabs.contains(&TabKind::Settings));
    state.toggle_settings();
    assert!(!state.tabs().tabs.contains(&TabKind::Settings));
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.set_keepawake_mode(KeepAwakeMode::Always);
    assert_eq!(state.keepawake_mode, KeepAwakeMode::Always);
    state.set_approval_mode(ApprovalMode::Ask);
    assert_eq!(state.approval_mode, ApprovalMode::Ask);
    state.select_center_chat();
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.handle_resize(900.0, 640.0);
    assert!(state.inspector_open);
    state.viewport = (1568.0, 1005.0);
    state.handle_command("/mcp");
    assert!(
        state
            .active_session()
            .map(|session| session
                .messages
                .iter()
                .any(|m| m.text.starts_with("MCP servers: ")))
            .unwrap_or(false)
    );
    #[cfg(unix)]
    {
        state.open_terminal();
        assert_eq!(state.center_tab(), CenterTab::Terminal);
        assert!(
            state.terminal_screen().is_some(),
            "no pty: {:?}",
            state.terminal_error
        );
        state.terminal_send(b"echo TABS_TERM_OK\n");
        wait_for(&mut state, |state| {
            state
                .terminal_screen()
                .is_some_and(|(lines, ..)| lines.join("\n").contains("TABS_TERM_OK"))
        });
        state.select_center_chat();
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn closing_idle_terminal_tab_stops_the_pty_and_its_children() {
    let (mut state, dir) = fresh_state("term-close-idle");
    state.open_terminal();
    assert!(
        state.term.session.is_some(),
        "no pty: {:?}, status: {}",
        state.terminal_error,
        state.status
    );
    // Start a background job so a leaked child would be visible.
    state.terminal_send(b"sleep 998 &\n");
    state.terminal_send(b"echo BGPID=$!=END\n");
    let mut pid = None;
    wait_for(&mut state, |state| {
        if let Some(lines) = state.terminal_screen().map(|screen| screen.0) {
            for line in lines {
                let num = line.find("BGPID=").and_then(|at| {
                    let rest = &line[at + "BGPID=".len()..];
                    let end = rest
                        .find(|ch: char| !ch.is_ascii_digit())
                        .unwrap_or(rest.len());
                    rest[..end].parse::<u32>().ok()
                });
                if let Some(num) = num {
                    pid = Some(num);
                }
            }
        }
        pid.is_some()
    });
    let Some(pid) = pid else {
        panic!("background pid missing after the wait succeeded");
    };
    assert!(pid_is_alive(pid), "background sleep {pid} is not alive");
    // `echo` output appears before the shell's prompt hook finishes; the tab is idle only
    // once no foreground job owns the PTY again.
    wait_for(&mut state, |state| {
        state
            .term
            .session
            .as_ref()
            .is_some_and(|session| !session.foreground_busy())
    });
    state.close_tab(TERMINAL_TAB);
    assert!(
        state.term.session.is_none(),
        "closing the tab must drop the PTY (status: {}, busy: {})",
        state.status,
        state
            .term
            .session
            .as_ref()
            .is_some_and(TerminalSession::foreground_busy)
    );
    assert!(
        wait_until(|| !pid_is_alive(pid)),
        "background child leaked after tab close"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn closing_busy_terminal_tab_needs_a_second_close() {
    let (mut state, dir) = fresh_state("term-close-busy");
    state.open_terminal();
    assert!(
        state.term.session.is_some(),
        "no pty: {:?}",
        state.terminal_error
    );
    state.terminal_send(b"sleep 997\n");
    assert!(
        wait_until(|| {
            state
                .term
                .session
                .as_ref()
                .is_some_and(TerminalSession::foreground_busy)
        }),
        "a foreground sleep must read as busy"
    );
    state.close_tab(TERMINAL_TAB);
    assert!(
        state.term.session.is_some(),
        "busy terminal must survive the first close"
    );
    assert!(state.status.contains("running command"), "{}", state.status);
    state.close_tab(TERMINAL_TAB);
    assert!(
        state.term.session.is_none(),
        "second close stops the process"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dropping_state_stops_the_terminal() {
    let (mut state, dir) = fresh_state("term-drop");
    state.open_terminal();
    assert!(state.term.session.is_some());
    drop(state);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn split_terminal_receives_shell_output_without_extra_events() {
    let dir = fresh_dir("terminal-split-poll");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.open_tab_in_split(TabKind::Terminal, SplitAxis::Horizontal);
    wait_for(&mut state, |state| {
        state
            .terminal_screen()
            .is_some_and(|(lines, ..)| lines.iter().any(|line| !line.trim().is_empty()))
    });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn terminal_tabs_run_independent_shells_and_cycle_close() {
    let (mut state, dir) = fresh_state("term-tabs");
    // The tab test drives shells, not the user's startup hooks; `/bin/sh` keeps it deterministic.
    state.set_terminal_shell("/bin/sh");
    state.open_terminal();
    assert!(
        state.term.session.is_some(),
        "no pty: {:?}",
        state.terminal_error
    );
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|(lines, ..)| lines.iter().any(|line| !line.trim().is_empty()))
    });
    // `ONE_''TAB` echoes differently than it expands, so a match proves the shell ran the command.
    state.terminal_send(b"echo ONE_''TAB\n");
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("ONE_TAB"))
    });
    assert!(state.terminal_new_tab());
    assert_eq!(state.terminal_tab_count(), 2);
    assert_eq!(state.terminal_active_tab(), 1);
    wait_for(&mut state, |s| {
        s.terminal_screen().is_some_and(|(lines, ..)| {
            lines.iter().any(|line| !line.trim().is_empty())
                && !lines.join("\n").contains("ONE_TAB")
        })
    });
    state.terminal_send(b"echo TWO_''TAB\n");
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("TWO_TAB"))
    });
    let tabs = state.terminal_tab_info();
    assert_eq!(tabs.len(), 2);
    assert!(tabs[1].active && !tabs[0].active);

    state.terminal_select_tab(0);
    assert_eq!(state.terminal_active_tab(), 0);
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("ONE_TAB"))
    });
    assert!(
        !state
            .terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("TWO_TAB"))
    );

    state.terminal_cycle_tab(1);
    assert_eq!(state.terminal_active_tab(), 1);
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("TWO_TAB"))
    });

    wait_for(&mut state, |s| {
        s.term
            .session
            .as_ref()
            .is_some_and(|t| !t.foreground_busy())
            && s.term
                .tabs
                .iter()
                .all(|tab| tab.session.as_ref().is_none_or(|t| !t.foreground_busy()))
    });
    state.terminal_close_active_tab();
    assert_eq!(state.terminal_tab_count(), 1);
    assert_eq!(state.terminal_active_tab(), 0);
    wait_for(&mut state, |s| {
        s.terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("ONE_TAB"))
    });

    state.terminal_close_active_tab();
    assert_eq!(state.terminal_tab_count(), 0);
    assert!(state.term.session.is_none());
    let _ = fs::remove_dir_all(&dir);
}
