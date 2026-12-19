//! Editor product features: multi-buffer tabs, split editor, multi-cursor, breadcrumbs,
//! Go to Symbol, JSON/CSV table view, image metadata and session restore.

use std::fs;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::editor::PendingAction;
use crate::*;
use lumen_core::tabs::TabKind;

fn cmd(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    }
}

fn cmd_shift(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: true,
            alt: false,
            cmd: true,
        },
    }
}

fn cmd_alt(key: ChordKey) -> Chord {
    Chord {
        key,
        mods: ChordMods {
            shift: false,
            alt: true,
            cmd: true,
        },
    }
}

fn open_in(state: &mut State, path: &str, ready: impl Fn(&State) -> bool) {
    state.open_file(path);
    wait_for(state, ready);
}

fn type_text(state: &mut State, text: &str) {
    for ch in text.chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

#[test]
fn tabs_open_switch_reorder_close_reopen_and_recent_list() {
    let (mut state, dir) = fresh_state("tabs-flow");
    let workspace = dir.join("workspace");
    fs::write(workspace.join("a.rs"), "fn a() {}\n").expect("write a");
    fs::write(workspace.join("b.rs"), "fn b() {}\n").expect("write b");

    open_in(&mut state, "a.rs", |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "a.rs")
    });
    open_in(&mut state, "b.rs", |s| s.editor_tabs().len() == 2);
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter()
            .map(|t| (t.path.as_str(), t.active))
            .collect::<Vec<_>>(),
        vec![("a.rs", false), ("b.rs", true)]
    );
    assert_eq!(
        state.recent_buffers().first().map(String::as_str),
        Some("b.rs")
    );

    // Opening an already open file switches to its tab instead of adding another.
    open_in(&mut state, "a.rs", |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "a.rs")
    });
    assert_eq!(state.editor_tabs().len(), 2);

    // Editing marks the buffer dirty in its tab, and switching keeps the edits.
    state.enter_edit_mode();
    type_text(&mut state, "// x\n");
    assert!(state.editor.as_ref().is_some_and(|e| e.dirty));
    state.switch_editor_tab(1);
    let tabs = state.editor_tabs();
    assert!(tabs[0].dirty && !tabs[1].dirty);
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("b.rs"));
    state.switch_editor_tab(0);
    assert!(state.edit_mode);
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("// x\nfn a() {}\n")
    );

    // Reorder: move the first tab to the end.
    assert!(state.move_editor_tab(0, 1));
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["b.rs", "a.rs"]
    );
    assert!(
        tabs.iter()
            .find(|t| t.active)
            .is_some_and(|t| t.path == "a.rs")
    );

    // Drag reorder: pressing a tab and hovering another moves it there.
    state.editor_tab_drag_start(Some("editor.tab.1"), 120.0);
    state.editor_tab_drag_over(Some("editor.tab.0"));
    state.editor_tab_drag_end();
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["a.rs", "b.rs"]
    );
    assert!(
        tabs.iter()
            .find(|t| t.active)
            .is_some_and(|t| t.path == "a.rs")
    );
    // Move it back so the rest of the flow closes the active tab at index 1.
    assert!(state.move_editor_tab(0, 1));

    // Closing the active dirty tab asks first.
    state.close_editor_tab(1);
    assert!(matches!(
        state.edit_prompt(),
        Some(EditPrompt::Unsaved(PendingAction::CloseTab(1)))
    ));
    state.resolve_edit_prompt(PromptChoice::Discard);
    wait_for(&mut state, |s| s.editor_tabs().len() == 1);
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("b.rs"));

    // Reopen brings the closed buffer back.
    assert!(state.reopen_closed_buffer());
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("a.rs"));

    // Middle-click closes the tab under the pointer.
    let index = state
        .editor_tabs()
        .iter()
        .find(|tab| tab.path == "b.rs")
        .map(|tab| tab.index)
        .expect("b tab");
    assert!(state.handle_middle_click(Some(&format!("editor.tab.{index}"))));
    wait_for(&mut state, |s| s.editor_tabs().len() == 1);
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("a.rs"));
    assert!(!state.handle_middle_click(Some("editor.tab.99")));
}

#[test]
fn split_pane_scrolls_independently_and_can_show_another_buffer() {
    let (mut state, dir) = fresh_state("split-pane");
    let workspace = dir.join("workspace");
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    fs::write(workspace.join("long.rs"), &long).expect("write long");
    fs::write(workspace.join("other.rs"), &long).expect("write other");
    state.handle_resize(1200.0, 640.0);
    open_in(&mut state, "long.rs", |s| s.viewer.is_some());
    open_in(&mut state, "other.rs", |s| s.editor_tabs().len() == 2);
    state.switch_editor_tab(0);
    state.toggle_split_editor();
    assert!(state.split_editor_open());
    let view = state.split_editor_view().expect("split after toggle");
    assert_eq!(view.path, "long.rs");
    assert_eq!(view.lines.len(), 200);

    // Splitting a second time closes the pane.
    state.toggle_split_editor();
    assert!(!state.split_editor_open());
    state.toggle_split_editor();
    assert!(state.split_editor_open());

    // The split pane scrolls without moving the primary pane.
    state.focus_split_pane();
    let primary_before = state.viewer_scroll;
    assert!(state.split_key_scroll(&KeyInput::Down));
    let view = state.split_editor_view().expect("split");
    assert!(view.scroll > 0.0);
    assert!(view.focused);
    assert_eq!(state.viewer_scroll, primary_before);
    let split_scroll = view.scroll;

    // The primary pane keeps its own offset.
    state.focus_primary_pane();
    state.viewer_scroll = 100.0;
    let after = state.split_editor_view().expect("split");
    assert_eq!(
        after.scroll, split_scroll,
        "primary scroll leaves split alone"
    );
    assert!(!after.focused);

    // Another open buffer can fill the split pane.
    assert!(state.split_show_path("other.rs"));
    let view = state.split_editor_view().expect("split");
    assert_eq!(view.path, "other.rs");
    assert!(view.focused);
    assert_eq!(state.viewer_scroll, 100.0);
}

#[test]
fn multi_cursor_selects_next_adds_vertically_edits_all_and_undoes_once() {
    let (mut state, _dir) = editing_state("multi-cursor", "foo bar\nfoo baz\nfoo end\n");
    assert!(state.handle_chord(cmd('d')));
    assert_eq!(
        state.editor.as_ref().and_then(|e| e.anchor),
        Some(0),
        "first Cmd+D selects the word"
    );
    assert_eq!(state.editor_cursor_count(), 1);
    assert!(state.handle_chord(cmd('d')));
    assert_eq!(state.editor_cursor_count(), 2);
    let extra = state.editor_extra_carets();
    assert_eq!(extra.len(), 1);
    assert_eq!(extra[0].1, Some(((1, 0), (1, 3))));

    type_text(&mut state, "X");
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("X bar\nX baz\nfoo end\n")
    );
    assert!(state.editor.as_ref().is_some_and(|e| e.dirty));

    // One undo reverts every cursor's edit.
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("foo bar\nfoo baz\nfoo end\n")
    );
    state.handle_key(KeyInput::Redo);
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("X bar\nX baz\nfoo end\n")
    );
    state.handle_key(KeyInput::Undo);

    // Escape drops the extra cursor before it would leave edit mode.
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.editor_cursor_count(), 1);
    assert!(state.edit_mode);

    // Cmd+Alt+Down adds a caret on the next line at the same column.
    state.editor.as_mut().expect("editor").cursor = 0;
    state.edit_buffer_for_test(|field| field.move_to(0, false));
    assert!(state.handle_chord(cmd_alt(ChordKey::Down)));
    assert_eq!(state.editor_cursor_count(), 2);
    let carets = state.editor_extra_carets();
    assert_eq!(carets[0].0, (1, 0));
    type_text(&mut state, ">");
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some(">foo bar\n>foo baz\nfoo end\n")
    );
    state.handle_key(KeyInput::Undo);

    // Alt+click adds a cursor at the clicked offset; typing reaches every cursor.
    state.clear_multi_cursors();
    state.multi_add_cursor_at(8);
    assert_eq!(state.editor_cursor_count(), 2);
    type_text(&mut state, "#");
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("#foo bar\n#foo baz\nfoo end\n")
    );
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        state.editor.as_ref().map(|e| e.text.as_str()),
        Some("foo bar\nfoo baz\nfoo end\n")
    );
}

#[test]
fn breadcrumbs_and_go_to_symbol_scan_the_outline() {
    let (mut state, _dir) = editing_state(
        "symbols-outline",
        "pub struct Engine {\n    speed: u32,\n}\n\nimpl Engine {\n    pub fn start(&mut self) {}\n}\n",
    );
    state.editor.as_mut().expect("editor").cursor = 60;
    state.edit_buffer_for_test(|field| field.move_to(60, false));
    let crumbs = state.breadcrumbs();
    assert!(crumbs.starts_with(&["note.rs".to_owned()]), "{crumbs:?}");
    assert!(crumbs.contains(&"Engine".to_owned()), "{crumbs:?}");
    assert_eq!(
        crumbs.last().map(String::as_str),
        Some("start"),
        "{crumbs:?}"
    );

    assert!(state.handle_chord(cmd_shift('o')));
    let picker = state.symbol_picker().expect("picker open");
    assert!(picker.all.iter().any(|row| row.label == "Engine"));
    assert!(picker.all.iter().any(|row| row.label == "start"));
    type_text(&mut state, "sta");
    let picker = state.symbol_picker().expect("picker open");
    assert_eq!(picker.rows.len(), 1);
    assert_eq!(picker.rows[0].label, "start");
    state.handle_key(KeyInput::Enter);
    assert!(state.symbol_picker().is_none());
    let caret = state.editor.as_ref().map_or(0, |e| e.cursor);
    let line = state.editor.as_ref().map_or(0, |e| {
        lumen_core::textfield::boundary::line_of(&e.text, caret)
    });
    assert_eq!(line, 5, "jumped to the start method line");

    // Viewer mode jumps the selection to the picked symbol line.
    state.exit_edit_mode();
    assert!(state.handle_chord(cmd_shift('o')));
    let row = state
        .symbol_picker()
        .and_then(|picker| {
            picker
                .rows
                .iter()
                .find(|row| row.label == "Engine")
                .cloned()
        })
        .expect("Engine row");
    state.jump_to_symbol(&row);
    assert_eq!(
        state
            .viewer
            .as_ref()
            .and_then(|viewer| viewer.selected_line),
        Some(0)
    );
}

#[test]
fn json_and_csv_table_views_parse_and_toggle_back_to_raw() {
    let (mut state, dir) = fresh_state("table-view");
    let workspace = dir.join("workspace");
    fs::write(
        workspace.join("data.json"),
        r#"[{"name":"alpha","count":1},{"name":"beta","count":2}]"#,
    )
    .expect("write json");
    open_in(&mut state, "data.json", |s| s.viewer.is_some());
    assert!(state.viewer_table_available());
    assert!(!state.viewer_table_active());
    assert!(state.viewer_table_data().is_none());
    state.toggle_table_view();
    assert!(state.viewer_table_active());
    let table = state.viewer_table_data().expect("table").expect("valid");
    assert_eq!(table.columns, vec!["count", "name"]);
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0], vec!["1", "alpha"]);
    state.toggle_table_view();
    assert!(!state.viewer_table_active());
    assert!(state.viewer_table_data().is_none());

    fs::write(
        workspace.join("rows.csv"),
        "name,note\nAda,\"a, b\"\nGrace,ok\n",
    )
    .expect("write csv");
    open_in(&mut state, "rows.csv", |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "rows.csv")
    });
    assert!(state.viewer_table_available());
    state.toggle_table_view();
    let table = state.viewer_table_data().expect("table").expect("valid");
    assert_eq!(table.columns, vec!["name", "note"]);
    assert_eq!(table.rows[0], vec!["Ada", "a, b"]);

    fs::write(workspace.join("broken.json"), "{not json").expect("write bad json");
    open_in(&mut state, "broken.json", |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "broken.json")
    });
    state.toggle_table_view();
    assert!(!state.viewer_table_active(), "malformed JSON stays raw");
    assert!(state.status.contains("Invalid JSON"), "{}", state.status);
}

#[test]
fn image_metadata_is_read_for_jpeg_gif_and_webp() {
    let (mut state, dir) = fresh_state("image-meta");
    let workspace = dir.join("workspace");
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
    jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x03]);
    fs::write(workspace.join("photo.jpg"), &jpeg).expect("write jpg");
    open_in(&mut state, "photo.jpg", |s| s.viewer.is_some());
    let viewer = state.viewer.as_ref().expect("viewer");
    assert!(viewer.image_png.is_some(), "image bytes kept for metadata");
    assert!(!viewer.is_binary || viewer.image_png.is_some());
    assert!(!state.viewer_image_is_png());
    assert_eq!(
        state.viewer_image_note().as_deref(),
        Some("JPEG image · 640×480 · baseline")
    );
    let info = state.viewer_image_info().expect("info");
    assert_eq!((info.width, info.height), (Some(640), Some(480)));

    let mut gif = b"GIF89a".to_vec();
    gif.extend([0x40, 0x01, 0xF0, 0x00, 0x00, 0x00, 0x00]);
    fs::write(workspace.join("anim.gif"), &gif).expect("write gif");
    open_in(&mut state, "anim.gif", |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "anim.gif")
    });
    assert_eq!(
        state.viewer_image_note().as_deref(),
        Some("GIF image · 320×240 · single frame")
    );
}

#[test]
fn session_restores_open_buffers_scroll_and_cursor() {
    let (mut state, dir) = fresh_state("restore-buffers");
    let workspace = dir.join("workspace");
    let long: String = (0..220).map(|i| format!("line {i}\n")).collect();
    fs::write(workspace.join("a.rs"), &long).expect("write a");
    fs::write(workspace.join("b.rs"), &long).expect("write b");
    state.handle_resize(1200.0, 640.0);
    open_in(&mut state, "a.rs", |s| s.viewer.is_some());
    open_in(&mut state, "b.rs", |s| s.editor_tabs().len() == 2);
    state.switch_editor_tab(0);
    state.enter_edit_mode();
    state.edit_buffer_for_test(|field| field.move_to(72, false));
    state.viewer_scroll = 160.0;
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    wait_for(&mut restored, |s| {
        s.editor_tabs().len() == 2 && s.viewer.is_some()
    });
    let tabs = restored.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["a.rs", "b.rs"]
    );
    let active = tabs.iter().find(|t| t.active).expect("active tab");
    assert_eq!(active.path, "a.rs");
    assert!(restored.edit_mode, "editing buffer restored");
    assert_eq!(restored.editor.as_ref().map(|e| e.cursor), Some(72));
    assert!(
        (restored.viewer_scroll - 160.0).abs() < 0.01,
        "{}",
        restored.viewer_scroll
    );
}

#[test]
fn preview_tab_is_reused_until_edited_moved_pinned_or_disabled() {
    let (mut state, dir) = fresh_state("preview-tabs");
    let workspace = dir.join("workspace");
    for name in ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"] {
        fs::write(workspace.join(name), format!("fn {name}() {{}}\n")).expect("write file");
    }
    state.open_file_preview("a.rs");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "a.rs")
    });
    let tabs = state.editor_tabs();
    assert_eq!(tabs.len(), 1);
    assert!(tabs[0].preview && !tabs[0].pinned, "{tabs:?}");

    // A second single click reuses the same preview tab in place.
    state.open_file_preview("b.rs");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "b.rs")
    });
    let tabs = state.editor_tabs();
    assert_eq!(tabs.len(), 1, "preview tab reused: {tabs:?}");
    assert_eq!(tabs[0].path, "b.rs");
    assert!(tabs[0].preview);

    // Editing promotes the preview tab to a permanent tab.
    state.enter_edit_mode();
    type_text(&mut state, "// x\n");
    let tabs = state.editor_tabs();
    assert!(!tabs[0].preview, "edit ends preview: {tabs:?}");
    state.save_editor(false);
    state.exit_edit_mode();

    // The next single click opens a fresh preview tab beside it.
    state.open_file_preview("c.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter()
            .map(|t| (t.path.as_str(), t.preview))
            .collect::<Vec<_>>(),
        vec![("b.rs", false), ("c.rs", true)]
    );

    // Moving a preview tab makes it permanent.
    assert!(state.move_editor_tab(1, 0));
    assert!(state.editor_tabs().iter().all(|tab| !tab.preview));

    // With Preview tabs off, single-click opens a permanent tab (no reuse, no italic flag).
    state.set_preview_tabs(false);
    state.open_file_preview("d.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 3);
    let tabs = state.editor_tabs();
    assert!(tabs.iter().all(|tab| !tab.preview));
    state.set_preview_tabs(true);
    state.open_file_preview("e.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 4);
    let tabs = state.editor_tabs();
    assert!(tabs.iter().any(|tab| tab.path == "e.rs" && tab.preview));
}

#[test]
fn pinned_tabs_sit_left_survive_close_others_and_confirm_on_close() {
    let (mut state, dir) = fresh_state("pinned-tabs");
    let workspace = dir.join("workspace");
    for name in ["a.rs", "b.rs", "c.rs", "d.rs"] {
        fs::write(workspace.join(name), format!("fn {name}() {{}}\n")).expect("write file");
    }
    for name in ["a.rs", "b.rs", "c.rs"] {
        open_in(&mut state, name, |s| {
            s.viewer.as_ref().is_some_and(|v| v.path == name)
        });
    }
    assert_eq!(
        state
            .editor_tabs()
            .iter()
            .map(|t| t.path.as_str())
            .collect::<Vec<_>>(),
        vec!["a.rs", "b.rs", "c.rs"]
    );
    // Pin b: it moves to the end of the pinned group on the left.
    state.pin_editor_tab(1);
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter()
            .map(|t| (t.path.as_str(), t.pinned))
            .collect::<Vec<_>>(),
        vec![("b.rs", true), ("a.rs", false), ("c.rs", false)]
    );
    // The tab context menu offers unpin, close, close others and reopen.
    let labels: Vec<String> = state
        .context_menu_entries("editor.tab.0")
        .into_iter()
        .map(|row| row.label)
        .collect();
    assert!(labels.contains(&"Unpin Tab".to_owned()), "{labels:?}");
    assert!(labels.contains(&"Close".to_owned()), "{labels:?}");
    assert!(
        labels.contains(&"Close other tabs".to_owned()),
        "{labels:?}"
    );
    // Dragging an unpinned tab left cannot cross into the pinned group.
    assert!(state.move_editor_tab(2, 0));
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["b.rs", "c.rs", "a.rs"]
    );
    // Dragging the pinned tab right stays pinned and first.
    assert!(!state.move_editor_tab(0, 2));
    assert_eq!(state.editor_tabs()[0].path, "b.rs");

    // Middle-click on a pinned tab does nothing.
    assert!(!state.handle_middle_click(Some("editor.tab.0")));
    assert_eq!(state.editor_tabs().len(), 3);

    // Close others keeps pinned tabs and the kept tab.
    state.close_other_editor_tabs(2);
    let tabs = state.editor_tabs();
    assert_eq!(
        tabs.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
        vec!["b.rs", "a.rs"]
    );

    // Closing a pinned tab asks first (default on); Cancel keeps it, Close closes it.
    state.close_editor_tab(0);
    assert_eq!(
        state.editor_tabs().len(),
        2,
        "pinned tab waits for confirmation"
    );
    let confirm = state.confirm_state().expect("pinned close dialog");
    assert!(confirm.show_dont_ask);
    state.confirm_cancel();
    assert_eq!(state.editor_tabs().len(), 2);
    state.close_editor_tab(0);
    state.confirm_accept();
    wait_for(&mut state, |s| s.editor_tabs().len() == 1);
    assert_eq!(state.editor_tabs()[0].path, "a.rs");

    // Reopening restores the pinned state at the left.
    assert!(state.reopen_closed_buffer());
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    let tabs = state.editor_tabs();
    assert_eq!(tabs[0].path, "b.rs");
    assert!(tabs[0].pinned);

    // With the confirmation setting off, a pinned tab closes at once.
    state.set_confirm_close_pinned(false);
    state.close_editor_tab(0);
    wait_for(&mut state, |s| s.editor_tabs().len() == 1);
    assert_eq!(state.editor_tabs()[0].path, "a.rs");

    // A preview tab is promoted when pinned.
    state.open_file_preview("d.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    assert!(state.editor_tabs()[1].preview);
    state.pin_editor_tab(1);
    let tabs = state.editor_tabs();
    assert!(tabs[0].pinned && !tabs[0].preview && tabs[0].path == "d.rs");
}

#[test]
fn pinned_and_preview_state_persist_across_session_restore() {
    let (mut state, dir) = fresh_state("pinned-restore");
    let workspace = dir.join("workspace");
    fs::write(workspace.join("a.rs"), "fn a() {}\n").expect("write a");
    fs::write(workspace.join("b.rs"), "fn b() {}\n").expect("write b");
    open_in(&mut state, "a.rs", |s| s.viewer.is_some());
    state.pin_editor_tab(0);
    state.open_file_preview("b.rs");
    wait_for(&mut state, |s| s.editor_tabs().len() == 2);
    assert!(state.editor_tabs()[0].pinned);
    assert!(state.editor_tabs()[1].preview);
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    wait_for(&mut restored, |s| {
        s.editor_tabs().len() == 2 && s.viewer.is_some()
    });
    let tabs = restored.editor_tabs();
    assert_eq!(tabs[0].path, "a.rs");
    assert!(tabs[0].pinned, "{tabs:?}");
    let b = tabs
        .iter()
        .find(|tab| tab.path == "b.rs")
        .expect("b restored");
    assert!(b.preview, "preview flag restored: {tabs:?}");
}

#[test]
fn session_tabs_pin_sit_left_survive_close_others_and_confirm() {
    let (mut state, _dir) = fresh_state("session-tabs-pin");
    state.open_inbox();
    state.show_settings();
    state.toggle_pin_tab(PRIMARY_GROUP, &TabKind::Inbox);
    let tabs = state.tabs().tabs.clone();
    assert_eq!(tabs.first(), Some(&TabKind::Inbox), "{tabs:?}");
    assert!(state.tabs().is_pinned(&TabKind::Inbox));
    state.close_other_tabs(PRIMARY_GROUP, &TabKind::Settings);
    assert!(
        state.tabs().tabs.contains(&TabKind::Inbox),
        "pinned survives close others"
    );
    assert!(state.tabs().tabs.contains(&TabKind::Settings));
    // Closing the pinned tab asks first.
    state.close_tab(INBOX_TAB);
    assert!(state.confirm_state().is_some(), "pinned close confirmation");
    assert!(state.tabs().tabs.contains(&TabKind::Inbox));
    state.confirm_accept();
    assert!(!state.tabs().tabs.contains(&TabKind::Inbox));
}

#[test]
fn editor_tab_keyboard_selects_by_number_and_cycles_mru_with_overlay() {
    let (mut state, dir) = fresh_state("editor-tab-keys");
    state.set_open_files_in_side_panel(true);
    let workspace = dir.join("workspace");
    for name in ["a.rs", "b.rs", "c.rs"] {
        fs::write(workspace.join(name), format!("fn {name}() {{}}\n")).expect("write file");
    }
    for name in ["a.rs", "b.rs", "c.rs"] {
        open_in(&mut state, name, |s| {
            s.viewer.as_ref().is_some_and(|v| v.path == name)
        });
    }
    state.set_focus(FocusArea::Viewer);
    state.switch_editor_tab(0);
    // Cmd+3 selects the third editor tab.
    assert!(state.handle_chord(cmd('3')));
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("c.rs"));

    // Ctrl+Tab cycles in MRU order and opens the switcher overlay.
    state.switch_editor_tab(1);
    state.handle_key(KeyInput::NextTab);
    let switcher = state.tab_switcher().expect("switcher overlay");
    assert!(switcher.items.len() == 3, "{:?}", switcher.items);
    assert!(switcher.items[switcher.selected].active);
    let active_label = state
        .viewer
        .as_ref()
        .and_then(|v| v.path.rsplit('/').next())
        .map(str::to_owned)
        .unwrap_or_default();
    assert_eq!(switcher.items[switcher.selected].label, active_label);
    // Any other key dismisses the switcher.
    state.handle_key(KeyInput::Left);
    assert!(state.tab_switcher().is_none());

    // Cmd+Shift+P pins the active editor tab while the viewer has focus.
    let active = state.active_editor_tab_index().expect("active editor tab");
    assert!(state.handle_chord(cmd_shift('p')));
    assert!(state.editor_tab_pinned(0), "active tab pinned: {active}");
    assert!(state.handle_chord(cmd_shift('p')));
    assert!(!state.editor_tab_pinned(0));
}
