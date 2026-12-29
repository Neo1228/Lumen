//! A file closed, changed outside and opened again is scanned for what it holds now.

use std::fs;
use std::time::{Duration, Instant};

use lumen_common::testutil::TestDir;

use crate::State;

fn open(state: &mut State, path: &str) {
    state.open_file(path);
    let deadline = Instant::now() + Duration::from_secs(20);
    while state
        .preview
        .viewer
        .as_ref()
        .is_none_or(|viewer| viewer.path != path)
    {
        assert!(Instant::now() < deadline, "{path} did not open");
        state.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn folds_and_symbols_follow_the_text_of_a_reopened_file() {
    let root = TestDir::with_prefix("lumen-editor-reopen", "folds");
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).expect("dir");
    fs::write(workspace.join("a.rs"), "fn a() {\n    1\n}\n// end\n").expect("write");
    let mut state = State::new_with_data_dir(root.join("data"));
    state.set_workspace(&workspace);
    open(&mut state, "a.rs");
    let before = (state.editor_fold_ranges(), state.outline_symbols()[0].line);
    state.close_editor_tab(0);
    fs::write(workspace.join("a.rs"), "// top\nfn b() {\n    1\n}\n").expect("rewrite");
    open(&mut state, "a.rs");
    let after = (state.editor_fold_ranges(), state.outline_symbols()[0].line);
    assert_eq!(before.1, 0);
    assert_eq!(after.1, 1, "symbols of the old text");
    assert_ne!(after.0, before.0, "folds of the old text");
}
