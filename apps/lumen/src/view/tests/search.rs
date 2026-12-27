//! Workspace search panel view: controls, streaming rows, click-to-open, collapse and replace
//! preview rendering.

use super::*;
use crate::state::{InspectorTab, SearchField};
use lumen_framework::KeyInput;

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let workspace = dir.join("workspace");
    let _ = std::fs::create_dir_all(&workspace);
    let _ = std::fs::write(workspace.join("a.txt"), "old one\nold two\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    (dir, state)
}

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    let needle = format!("key={key} ");
    runtime.tree_text().contains(&needle)
}

fn settle(runtime: &mut Runtime<State>, mut done: impl FnMut(&State) -> bool) {
    for _ in 0..1000 {
        runtime.state_mut().tick();
        runtime.frame(0.0);
        if done(runtime.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("search panel did not settle");
}

#[test]
fn an_invalid_pattern_is_explained_in_the_panel() {
    let (_dir, mut state) = fresh("panel-bad-pattern");
    state.toggle_search_panel();
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    click(&mut runtime, "search.toggle.regex");
    click(&mut runtime, "search.field.query");
    runtime
        .state_mut()
        .handle_key(KeyInput::Text("(old".into()));
    settle(&mut runtime, |state| !state.search().is_running());
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Invalid pattern: unclosed group"), "{tree}");
    assert!(!has_key(&runtime, "search.file.a.txt"));
}

#[test]
fn search_panel_renders_controls_and_click_opens_match() {
    let (_dir, mut state) = fresh("panel");
    state.toggle_search_panel();
    assert_eq!(state.inspector_tab(), InspectorTab::Search);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    for key in [
        "search.field.query",
        "search.toggle.case",
        "search.toggle.word",
        "search.toggle.regex",
        "search.toggle.replace",
    ] {
        assert!(has_key(&runtime, key), "missing {key}");
    }
    click(&mut runtime, "search.field.query");
    assert_eq!(
        runtime.state().search_focused_field(),
        Some(SearchField::Query)
    );
    runtime.state_mut().handle_key(KeyInput::Text("old".into()));
    settle(&mut runtime, |state| !state.search().is_running());
    assert!(has_key(&runtime, "search.file.a.txt"));
    assert!(has_key(&runtime, "search.match.a.txt:1:1"));
    assert!(runtime.tree_text().contains("2 matches in 1 file"));
    click(&mut runtime, "search.match.a.txt:1:1");
    settle(&mut runtime, |state| state.inspector().viewer.is_some());
    let state_ref = runtime.state();
    let viewer = state_ref.inspector().viewer;
    assert_eq!(viewer.map(|viewer| viewer.path.as_str()), Some("a.txt"));
}
