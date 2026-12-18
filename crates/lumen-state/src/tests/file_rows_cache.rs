//! `file_rows()` is read on every frame while the Files pane is visible.

use super::support::*;
use crate::*;

/// 100 expanded directories with 50 files each: 5,100 rows.
fn big_tree(state: &mut State) {
    let mut top = Vec::new();
    for d in 0..100 {
        let dir = format!("dir{d:03}");
        top.push((dir.clone(), true));
        let files: Vec<(String, bool)> =
            (0..50).map(|f| (format!("file{f:02}.rs"), false)).collect();
        state.tree.dir_children.insert(dir.clone(), files);
        state.tree.expanded_dirs.insert(dir);
    }
    state.tree.dir_children.insert(String::new(), top);
    state.bump_file_tree();
}

#[test]
fn repeated_frames_reuse_the_flattened_rows() {
    let (mut state, dir) = fresh_state("file-rows");
    big_tree(&mut state);
    let first = state.file_rows();
    assert_eq!(first.len(), 5_100);
    // Same allocation, not an equal copy: a frame costs a reference-count bump, with no timing bound
    // that a loaded machine could break.
    for _ in 0..300 {
        assert!(
            std::rc::Rc::ptr_eq(&first, &state.file_rows()),
            "rows are rebuilt every frame"
        );
    }
    state.bump_file_tree();
    assert!(
        !std::rc::Rc::ptr_eq(&first, &state.file_rows()),
        "a tree change must rebuild the rows"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tree_changes_invalidate_the_cached_rows() {
    let (mut state, dir) = fresh_state("file-rows-invalidate");
    big_tree(&mut state);
    assert_eq!(state.file_rows().len(), 5_100);
    // Collapsing a directory hides its 50 files.
    state.toggle_dir("dir007");
    assert_eq!(state.file_rows().len(), 5_050);
    // New children for an expanded directory show up (what a finished scan does).
    state
        .tree
        .dir_children
        .insert("dir001".into(), vec![("only.rs".into(), false)]);
    state.bump_file_tree();
    assert_eq!(state.file_rows().len(), 5_050 - 49);
    // Re-expanding uses the children already loaded.
    state.toggle_dir("dir007");
    assert_eq!(state.file_rows().len(), 5_050 - 49 + 50);
    // A refresh drops everything.
    state.refresh_files();
    assert!(state.file_rows().len() < 100);
    let _ = std::fs::remove_dir_all(&dir);
}
