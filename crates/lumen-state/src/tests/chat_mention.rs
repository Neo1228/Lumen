//! Composer `@` mention popup: token detection, fuzzy rows, keyboard and insertion.

use std::fs;

use super::support::*;
use crate::*;
use lumen_input::KeyInput;

fn mention_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let workspace = dir.join("workspace");
    fs::create_dir_all(workspace.join("src")).unwrap();
    fs::write(workspace.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    fs::write(workspace.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(workspace.join("README.md"), "# readme\n").unwrap();
    fs::write(workspace.join("my notes.txt"), "spaces\n").unwrap();
    state.set_workspace(&workspace);
    (state, dir)
}

fn type_and_wait(state: &mut State, text: &str) {
    state.handle_key(KeyInput::Text(text.into()));
    wait_for(state, |s| !s.mention_popup_rows().is_empty());
}

#[test]
fn token_needs_an_at_after_whitespace_and_reports_the_query_before_the_caret() {
    assert_eq!(
        mention_token_at("see @src/li", 11),
        Some((4, 11, "src/li".into()))
    );
    assert_eq!(mention_token_at("@", 1), Some((0, 1, String::new())));
    // The token reaches past the caret; the query stops at it.
    assert_eq!(mention_token_at("x @abcd", 5), Some((2, 7, "ab".into())));
    assert_eq!(mention_token_at("mail a@b.com", 12), None);
    assert_eq!(mention_token_at("plain text", 5), None);
    assert_eq!(mention_token_at("@done and", 9), None);
}

#[test]
fn typing_at_lists_fuzzy_matches_and_skips_paths_with_spaces() {
    let (mut state, _dir) = mention_state("mention-rows");
    type_and_wait(&mut state, "look at @");
    let all: Vec<String> = state
        .mention_popup_rows()
        .into_iter()
        .map(|row| row.path)
        .collect();
    assert!(all.contains(&"src/lib.rs".to_owned()), "{all:?}");
    assert!(all.iter().all(|path| !path.contains(' ')), "{all:?}");
    state.handle_key(KeyInput::Text("rdm".into()));
    let rows = state.mention_popup_rows();
    assert_eq!(rows.first().map(|row| row.path.as_str()), Some("README.md"));
    assert_eq!(rows[0].name, "README.md");
    assert_eq!(rows[0].dir, "");
}

#[test]
fn arrows_select_and_tab_inserts_the_path_with_a_trailing_space() {
    let (mut state, _dir) = mention_state("mention-accept");
    type_and_wait(&mut state, "open @src/");
    let rows = state.mention_popup_rows();
    assert!(rows.len() >= 2, "{rows:?}");
    assert_eq!(state.mention_popup_selected(), 0);
    state.handle_key(KeyInput::Down);
    assert_eq!(state.mention_popup_selected(), 1);
    state.handle_key(KeyInput::Up);
    state.handle_key(KeyInput::Up);
    assert_eq!(state.mention_popup_selected(), rows.len() - 1);
    state.handle_key(KeyInput::Down);
    let first = rows[0].path.clone();
    state.handle_key(KeyInput::Tab);
    assert_eq!(state.composer().draft, format!("open @{first} "));
    assert!(state.mention_popup_rows().is_empty());
}

#[test]
fn escape_dismisses_until_the_token_changes() {
    let (mut state, _dir) = mention_state("mention-escape");
    type_and_wait(&mut state, "@re");
    state.handle_key(KeyInput::Escape);
    assert!(state.mention_popup_rows().is_empty());
    assert_eq!(state.composer().draft, "@re");
    state.handle_key(KeyInput::Text("a".into()));
    assert!(!state.mention_popup_rows().is_empty());
}

#[test]
fn enter_accepts_in_the_middle_of_a_token() {
    let (mut state, _dir) = mention_state("mention-middle");
    type_and_wait(&mut state, "@mai");
    state.handle_key(KeyInput::Text(" tail".into()));
    // Caret back before " tail".
    for _ in 0..5 {
        state.handle_key(KeyInput::Left);
    }
    wait_for(&mut state, |s| !s.mention_popup_rows().is_empty());
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.composer().draft, "@src/main.rs tail");
}
