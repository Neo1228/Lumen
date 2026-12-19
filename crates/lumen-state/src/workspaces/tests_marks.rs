//! The workspace card's agent marks, unread state and card heights, on the seeded scene list.

use super::*;
use crate::State;

fn scene_state(tag: &str) -> (State, lumen_core::testutil::TestDir) {
    let dir = lumen_core::testutil::TestDir::with_prefix("lumen-marks", tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.scene_workspaces();
    (state, dir)
}

fn rows(state: &State) -> Vec<WorkspaceRowView> {
    state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .collect()
}

#[test]
fn cards_are_two_lines_only_while_an_agent_is_there_and_grow_for_a_review_icon() {
    let (state, _dir) = scene_state("heights");
    let rows = rows(&state);
    let docs = rows
        .iter()
        .find(|r| r.name.contains("docs-pass"))
        .expect("docs row");
    assert!(docs.needs_you);
    assert_eq!(docs.marks[0].state, AgentMarkState::Waiting);
    assert_eq!(card_height(docs), WORKSPACE_CARD_REVIEW_H);
    assert_eq!(
        row_height(docs),
        WORKSPACE_CARD_REVIEW_H + WORKSPACE_CARD_GAP
    );
    let idle = rows
        .iter()
        .find(|r| r.name.contains("old-experiment"))
        .expect("idle row");
    assert!(idle.marks.is_empty() && idle.sleeping);
    assert_eq!(card_height(idle), WORKSPACE_CARD_SINGLE_H);
    let main = rows.iter().find(|r| r.active).expect("active row");
    assert_eq!(main.marks[0].glyph, "anthropic");
    assert_eq!(card_height(main), WORKSPACE_CARD_AGENT_H);
}

#[test]
fn finished_work_marks_a_workspace_unread_until_it_is_opened() {
    let (mut state, _dir) = scene_state("unread");
    let login = rows(&state)
        .into_iter()
        .find(|r| r.name.contains("feature-login"))
        .expect("login row");
    assert!(login.unread, "the scene seeds unread work");
    assert!(login.marks.iter().any(|m| m.state == AgentMarkState::Done));
    state.open_workspace_row(&login.path);
    let again = rows(&state)
        .into_iter()
        .find(|r| r.name.contains("feature-login"))
        .expect("login row");
    assert!(!again.unread, "opening a workspace reads it");
}

#[test]
fn finishing_in_the_open_workspace_leaves_no_unread_mark() {
    let (mut state, _dir) = scene_state("open");
    let cwd = state.cwd.clone();
    state.nav.list.unread.clear();
    state.mark_workspace_unread(&cwd, "lumen");
    assert!(state.nav.list.unread.is_empty());
}
