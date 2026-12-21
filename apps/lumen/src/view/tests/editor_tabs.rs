//! View tests for the editor product features: tab strip, split panes, breadcrumbs, symbol
//! picker, table view and image metadata.

use super::viewer_state;
use super::*;
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::inspector_viewer_header;

fn el_width(el: &El, key: &str) -> Option<f32> {
    if el.key.as_deref() == Some(key)
        && let Size::Fixed(w) = el.style.width
    {
        return Some(w);
    }
    el.children.iter().find_map(|child| el_width(child, key))
}

fn has_key(el: &El, key: &str) -> bool {
    if el.key.as_deref() == Some(key) {
        return true;
    }
    el.children.iter().any(|child| has_key(child, key))
}

fn open_second(state: &mut State, dir: &std::path::Path, name: &str) {
    std::fs::write(dir.join(name), "seed\n").expect("write second file");
    state.open_file(name);
    for _ in 0..200 {
        state.tick();
        if state.editor_tabs().len() == 2 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("second tab did not open: {}", state.status());
}

#[test]
fn tab_strip_shows_and_switches_editor_buffers() {
    let (dir, mut state) =
        viewer_state("editor-tabs-view", "a.rs", vec!["fn a() {}".into()], false);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(!has_key(&body, "editor.tabs"), "one buffer has no strip");
    open_second(&mut state, &dir, "b.rs");
    assert_eq!(state.editor_tabs().len(), 2);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(
        has_key(&body, "editor.tabs"),
        "strip appears with two buffers"
    );
    assert!(has_key(&body, "editor.tab.0"));
    assert!(has_key(&body, "editor.tab.1"));
    assert!(has_key(&body, "editor.tab.1.close"));
    let header = inspector_viewer_header(&state, 420.0);
    assert!(has_key(&header, "viewer.breadcrumbs") || has_key(&body, "viewer.breadcrumbs"));
    assert!(has_key(&body, "viewer.breadcrumbs"));

    // Clicking the first tab switches back to it.
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "editor.tab.0");
    assert_eq!(
        runtime
            .state()
            .inspector()
            .viewer
            .map(|viewer| viewer.path.as_str()),
        Some("a.rs")
    );
}

#[test]
fn pinned_tabs_are_compact_preview_tabs_marked_and_switcher_overlay_paints() {
    let (dir, mut state) = viewer_state(
        "editor-pin-view",
        "a_very_long_file_name_for_width.rs",
        vec!["fn a() {}".into()],
        false,
    );
    open_second(&mut state, &dir, "b.rs");
    // Single-click open another file as a preview tab.
    std::fs::write(dir.join("c.rs"), "seed\n").expect("write third");
    state.open_file_preview("c.rs");
    for _ in 0..200 {
        state.tick();
        if state.editor_tabs().len() == 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(state.editor_tabs().iter().any(|tab| tab.preview));
    let before = inspector_viewer_body(&state, 420.0, 720.0);
    let normal_w = el_width(&before, "editor.tab.0").expect("tab 0 width");
    assert!(
        normal_w > 96.0,
        "long unpinned title is wider than compact: {normal_w}"
    );
    state.pin_editor_tab(0);
    let tabs = state.editor_tabs();
    assert!(tabs[0].pinned, "{tabs:?}");
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "editor.tabs"));
    assert!(has_key(&body, "editor.tab.0"));
    let pinned_w = el_width(&body, "editor.tab.0").expect("pinned tab width");
    assert!(pinned_w <= 96.0, "pinned tab compact width, got {pinned_w}");
    assert!(
        pinned_w < normal_w,
        "pinned {pinned_w} narrower than normal {normal_w}"
    );

    // The Ctrl+Tab switcher overlay paints its rows.
    let (_dir2, mut switcher_state) = viewer_state(
        "editor-switcher-view",
        "a.rs",
        vec!["fn a() {}".into()],
        false,
    );
    open_second(&mut switcher_state, &_dir2, "b.rs");
    switcher_state.cycle_editor_tab(1);
    let runtime = runtime_for(switcher_state, (1512.0, 948.0));
    let text = runtime.tree_text();
    assert!(
        text.contains("key=tab.switcher "),
        "switcher overlay painted"
    );
    assert!(
        text.contains("key=tab.switcher.row.0"),
        "switcher rows painted"
    );
}
