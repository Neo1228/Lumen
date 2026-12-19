//! View tests for the editor product features: tab strip, split panes, breadcrumbs, symbol
//! picker, table view and image metadata.

use super::bench::viewer_state;
use super::*;
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::inspector_viewer_header;

fn layer_of(el: &El, key: &str) -> Option<u8> {
    if el.key.as_deref() == Some(key) {
        return Some(el.style.layer);
    }
    el.children.iter().find_map(|child| layer_of(child, key))
}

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
fn split_view_paints_two_panes_with_headers() {
    let (_dir, mut state) = viewer_state(
        "editor-split-view",
        "long.rs",
        (0..80).map(|i| format!("line {i}")).collect(),
        false,
    );
    state.toggle_split_editor();
    assert!(state.split_editor_open());
    let body = inspector_viewer_body(&state, 760.0, 720.0);
    assert!(has_key(&body, "split.body"));
    assert!(has_key(&body, "split.pane.primary"));
    assert!(has_key(&body, "split.pane.secondary"));
    assert!(has_key(&body, "split.head.primary"));
    assert!(has_key(&body, "split.head.split"));
    assert!(has_key(&body, "split.divider"));
    assert!(has_key(&body, "split.line.0"));

    // Clicking the split header gives that pane focus; clicking primary returns it.
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "split.head.split");
    assert!(
        runtime
            .state()
            .split_editor_view()
            .is_some_and(|split| split.focused)
    );
    click(&mut runtime, "split.head.primary");
    assert!(
        runtime
            .state()
            .split_editor_view()
            .is_some_and(|split| !split.focused)
    );
}

#[test]
fn symbol_picker_overlay_renders_rows_and_breadcrumbs_follow_the_symbol() {
    let (_dir, mut state) = viewer_state(
        "editor-symbols-view",
        "main.rs",
        vec![
            "pub struct Engine {".into(),
            "    speed: u32,".into(),
            "}".into(),
            "impl Engine {".into(),
            "    pub fn start(&mut self) {}".into(),
            "}".into(),
        ],
        false,
    );
    state.raw().viewer.as_mut().expect("viewer").selected_line = Some(4);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.breadcrumbs"));
    assert!(has_key(&body, "viewline.0"));

    state.open_go_to_symbol();
    assert!(state.symbol_picker().is_some());
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "symbol.picker"));
    assert!(
        layer_of(&body, "symbol.picker").is_some_and(|layer| layer >= 2),
        "the picker paints above the editor text"
    );
    assert!(has_key(&body, "symbol.row.0"));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let row_key = first_key(&runtime, "symbol.row.").expect("a symbol row");
    click(&mut runtime, &row_key);
    assert!(
        runtime.state().symbol_picker().is_none(),
        "click jumps and closes"
    );
}

#[test]
fn table_view_renders_a_grid_and_header_toggles_it() {
    let (_dir, mut state) = viewer_state(
        "editor-table-view",
        "data.json",
        vec![r#"[{"name":"alpha","count":1},{"name":"beta","count":2}]"#.into()],
        false,
    );
    let header = inspector_viewer_header(&state, 420.0);
    assert!(
        has_key(&header, "viewer.table"),
        "table toggle shown for JSON"
    );
    state.toggle_table_view();
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "table.body"));
    assert!(has_key(&body, "table.row.0"));
    assert!(has_key(&body, "table.cell.0.0"));
    let header = inspector_viewer_header(&state, 420.0);
    assert!(has_key(&header, "viewer.table"));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "viewer.table");
    assert!(
        !runtime.state().viewer_table_active(),
        "toggle returns to raw"
    );
}

#[test]
fn jpeg_viewer_shows_metadata_card_and_header_note() {
    let (_dir, mut state) = viewer_state("editor-image-view", "photo.jpg", vec![], true);
    let jpeg: Vec<u8> = vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0,
        0x02, 0x80, 0x03,
    ];
    {
        let viewer = state.raw().viewer.as_mut().expect("viewer");
        viewer.is_binary = true;
        viewer.size = jpeg.len() as u64;
        viewer.image_png = Some(jpeg);
        viewer.lines = vec!["ff d8".into()];
    }
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image.meta"));
    assert!(has_key(&body, "viewer.image.dims"));
    let header = inspector_viewer_header(&state, 420.0);
    let mut texts = Vec::new();
    texts_of(&header, &mut texts);
    assert!(
        texts.iter().any(|text| text.contains("JPEG image")),
        "header note: {texts:?}"
    );
}

#[test]
fn progressive_jpeg_preview_renders_as_an_image() {
    let (_dir, mut state) = viewer_state("editor-jpeg-view", "photo.jpg", vec![], true);
    let jpeg = include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/photo.jpg");
    {
        let viewer = state.raw().viewer.as_mut().expect("viewer");
        viewer.is_binary = true;
        viewer.size = jpeg.len() as u64;
        viewer.image_png = Some(jpeg.to_vec());
        viewer.lines = vec!["ff d8".into()];
    }
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image"), "decoded preview is painted");
    assert!(has_key(&body, "viewer.image.bar"), "info bar is painted");
    assert!(has_key(&body, "viewer.image.name"));
    assert!(has_key(&body, "viewer.image.details"));
    assert!(
        !has_key(&body, "viewer.image.meta"),
        "metadata card is the fallback only"
    );
    let header = inspector_viewer_header(&state, 420.0);
    let mut texts = Vec::new();
    texts_of(&header, &mut texts);
    assert!(
        texts.iter().any(|text| text.contains("JPEG image")),
        "header note: {texts:?}"
    );
}

#[test]
fn sticky_symbol_row_shows_when_scrolled_inside_a_function() {
    let mut lines = vec!["pub fn render_frame() {".to_owned()];
    lines.extend((0..40).map(|i| format!("    let row_{i} = {i};")));
    lines.push("}".to_owned());
    let (_dir, mut state) = viewer_state("editor-sticky-view", "frame.rs", lines, false);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(!has_key(&body, "viewer.sticky"), "no sticky row at the top");
    *state.raw().viewer_scroll = 20.0 * 20.0;
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.sticky"), "sticky row over body");
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    assert!(
        texts.iter().any(|text| text.contains("render_frame")),
        "enclosing symbol name: {texts:?}"
    );
}

#[test]
fn split_header_sync_button_toggles_scroll_sync() {
    let (_dir, mut state) = viewer_state(
        "editor-split-sync-view",
        "long.rs",
        (0..80).map(|i| format!("line {i}")).collect(),
        false,
    );
    state.toggle_split_editor();
    let body = inspector_viewer_body(&state, 760.0, 720.0);
    assert!(
        has_key(&body, "split.sync"),
        "sync toggle in the split header"
    );
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "split.sync");
    assert!(runtime.state().split_scroll_sync());
    click(&mut runtime, "split.sync");
    assert!(!runtime.state().split_scroll_sync());
}

#[test]
fn find_bar_select_all_button_makes_a_cursor_per_match() {
    let (dir, mut state) = viewer_state("editor-find-cursors-view", "note.rs", vec![], false);
    std::fs::write(dir.join("note.rs"), "seed seed\n").expect("write note");
    state.enter_edit_mode();
    assert!(state.inspector().edit_mode, "{}", state.status());
    state.open_editor_bar(crate::state::BarKind::Find);
    for ch in "seed".chars() {
        state.handle_key(lumen_framework::KeyInput::Text(ch.to_string()));
    }
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "bar.select_all"), "select-all button in bar");
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    click(&mut runtime, "bar.select_all");
    assert_eq!(
        runtime.state().editor_cursor_count(),
        2,
        "one selection cursor per match"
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

#[test]
fn settings_general_shows_preview_tabs_and_pinned_close_switches() {
    let (_dir, mut state) = viewer_state(
        "editor-settings-tabs",
        "a.rs",
        vec!["fn a() {}".into()],
        false,
    );
    state.show_settings();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(runtime.state().settings_ui().prefs().preview_tabs);
    assert!(runtime.state().settings_ui().prefs().confirm_close_pinned);
    click(&mut runtime, "settings.preview_tabs");
    assert!(!runtime.state().settings_ui().prefs().preview_tabs);
    click(&mut runtime, "settings.confirm.close_pinned");
    assert!(!runtime.state().settings_ui().prefs().confirm_close_pinned);
}
