//! The Tests tab lists source tests with a named run button each.

use super::*;
use crate::state::InspectorTab;

#[test]
fn the_tests_tab_lists_source_tests_with_named_run_buttons() {
    let dir = temp_dir("tests-tab");
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(workspace.join("src")).expect("scratch folder is writable");
    std::fs::write(workspace.join("Cargo.toml"), "[package]\n").expect("writable");
    std::fs::write(workspace.join("src/lib.rs"), "#[test]\nfn adds() {}\n").expect("writable");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.set_inspector_tab(InspectorTab::Tests);
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    for _ in 0..1000 {
        runtime.state_mut().tick();
        runtime.frame(0.0);
        if !runtime.state().tests_listing() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let tree = runtime.accessibility_tree();
    assert!(tree.contains("label=\"adds, not run\""), "{tree}");
    assert!(tree.contains("label=\"Run adds\""), "{tree}");
}
