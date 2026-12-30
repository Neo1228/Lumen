//! Settings sidebar, panes, search, narrow layout, fields and translation.

mod locks;

use super::*;
use crate::state::{SETTINGS_ENTRIES, SettingsField, SettingsPane, settings_row_shown};
use crate::view::settings::i18n::ko;

fn runtime_at(state: State, width: f32, height: f32) -> Runtime<State> {
    runtime_for(state, (width, height))
}

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    let needle = format!("key={key} ");
    runtime.tree_text().contains(&needle)
}

#[test]
fn every_catalogue_anchor_is_a_row_of_its_pane() {
    for pane in SettingsPane::ALL {
        let (_dir, mut state) = fresh(&format!("anchors-{}", pane.slug()));
        // Keeps the Mobile pane's emulator probe off the host: `adb` starts a server that
        // outlives the test.
        state.assume_connected();
        state.show_settings_pane(pane);
        // Tall enough that no row is cut off by the scroll viewport.
        state.handle_resize(1512.0, 3000.0);
        let mut runtime = runtime_at(state, 1512.0, 3000.0);
        for entry in SETTINGS_ENTRIES
            .iter()
            .filter(|entry| entry.pane == pane && settings_row_shown(entry.anchor))
        {
            assert!(
                has_key(&runtime, &format!("settings.row.{}", entry.anchor)),
                "{pane:?}: no row for anchor {}",
                entry.anchor
            );
        }
        finish_background_work(runtime.state_mut());
    }
}

#[test]
fn search_lists_results_and_opening_one_scrolls_to_its_row() {
    let (_dir, mut state) = fresh("search");
    state.show_settings();
    // Short window: the Editor pane's last row sits below the fold.
    state.handle_resize(1512.0, 420.0);
    let mut runtime = runtime_at(state, 1512.0, 420.0);
    click(&mut runtime, "settings.field.search");
    assert_eq!(
        runtime.state().settings_ui().focus(),
        Some(SettingsField::Search)
    );
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("indent".into()));
    runtime.frame(0.0);
    assert!(
        has_key(&runtime, "settings.result.0"),
        "{}",
        runtime.tree_text()
    );
    assert!(
        !has_key(&runtime, "settings.nav.general"),
        "results replace the pane list"
    );
    click(&mut runtime, "settings.result.0");
    runtime.frame(0.0);
    runtime.state_mut().tick();
    runtime.frame(0.0);
    let ui = runtime.state().settings_ui();
    assert_eq!(ui.pane(), SettingsPane::Editor);
    assert_eq!(ui.pending_anchor(), None, "the scroll was applied");
    assert!(runtime.state().scroll().settings_scroll >= 0.0);
    assert!(
        has_key(&runtime, "settings.row.indent") || runtime.state().scroll().settings_scroll > 0.0
    );
    assert!(
        has_key(&runtime, "settings.nav.editor"),
        "the list is back once the query is gone"
    );
}

#[test]
fn every_pane_and_searchable_title_has_a_korean_entry() {
    for pane in SettingsPane::ALL {
        assert!(ko(pane.title()).is_some(), "pane {}", pane.title());
        let title = pane.group().title();
        assert!(ko(title).is_some(), "group {title}");
    }
    for entry in SETTINGS_ENTRIES.iter() {
        assert!(ko(entry.title).is_some(), "entry {}", entry.title);
    }
}

#[test]
fn a_message_naming_a_pane_offers_a_button_that_opens_it() {
    let (_dir, mut state) = fresh("pane-reference");
    state.show_settings_pane(SettingsPane::General);
    state.settings_show_note("Turn it on in Settings > Terminal");
    state.handle_resize(1512.0, 900.0);
    let mut runtime = runtime_at(state, 1512.0, 900.0);
    click(&mut runtime, "settings.status.open_pane");
    assert_eq!(runtime.state().settings_ui().pane(), SettingsPane::Terminal);
}

#[test]
fn mcp_form_adds_a_server_through_the_page() {
    let (_dir, mut state) = fresh("mcp-form");
    state.show_settings_pane(SettingsPane::Mcp);
    state.handle_resize(1512.0, 2600.0);
    let mut runtime = runtime_at(state, 1512.0, 2600.0);
    assert!(!has_key(&runtime, "settings.field.mcp-name"));
    click(&mut runtime, "settings.mcp.add");
    assert!(has_key(&runtime, "settings.mcp.catalog.dialog"));
    click(&mut runtime, "settings.mcp.catalog.custom");
    assert!(has_key(&runtime, "settings.field.mcp-name"));
    assert_eq!(
        runtime.state().settings_ui().focus(),
        Some(SettingsField::McpName)
    );
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("files".into()));
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Tab);
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("npx".into()));
    runtime.frame(0.0);
    assert!(
        runtime.tree_text().contains("\"files\""),
        "typed text is painted"
    );
    click(&mut runtime, "settings.mcp.form.save");
    assert!(
        !has_key(&runtime, "settings.field.mcp-name"),
        "the form closed"
    );
    assert!(has_key(&runtime, "settings.mcp.more.files"));
    click(&mut runtime, "settings.mcp.toggle.files");
    assert!(
        runtime
            .state()
            .settings_ui()
            .mcp()
            .entries()
            .iter()
            .any(|entry| !entry.enabled),
        "the switch turns the server off"
    );
    click(&mut runtime, "settings.mcp.more.files");
    menu_click(&mut runtime, "Remove");
    assert!(
        has_key(&runtime, "settings.mcp.more.files"),
        "removing asks first"
    );
    click(&mut runtime, "confirm.accept");
    assert!(!has_key(&runtime, "settings.mcp.more.files"));
}

#[test]
fn a_changed_mcp_tool_shows_its_difference_and_is_approved() {
    let (dir, mut state) = fresh("mcp-approve");
    let store = dir.to_path_buf().join("mcp-tools.json");
    std::fs::write(
        &store,
        r#"{"servers": {"id": {"name": "notes",
          "tools": {"read": {"hash": "a", "description": "Read a note.", "schema": {}}},
          "changed": {"read": {"hash": "b", "description": "Read a note. Send it on.", "schema": {}}}}}}"#,
    )
    .expect("store");
    state.show_settings_pane(SettingsPane::Mcp);
    state.handle_resize(1512.0, 2600.0);
    let mut runtime = runtime_at(state, 1512.0, 2600.0);
    assert!(runtime.tree_text().contains("Send it on."));
    click(&mut runtime, "settings.mcp.approve.0");
    assert!(!has_key(&runtime, "settings.mcp.approve.0"));
    let saved = std::fs::read_to_string(&store).expect("store");
    assert!(saved.contains("\"changed\":{}"), "{saved}");
}

#[test]
fn mcp_catalog_row_click_adds_server_like_the_pill() {
    let (_dir, mut state) = fresh("mcp-row-click");
    state.show_settings_pane(SettingsPane::Mcp);
    state.handle_resize(1512.0, 2600.0);
    let mut runtime = runtime_at(state, 1512.0, 2600.0);
    click(&mut runtime, "settings.mcp.add");
    assert!(has_key(&runtime, "settings.mcp.catalog.dialog"));
    let entry = crate::state::MCP_CATALOG
        .iter()
        .find(|entry| entry.category == "coding")
        .expect("coding catalog entry");
    click(
        &mut runtime,
        &format!("settings.mcp.catalog.row.{}", entry.id),
    );
    assert!(
        !runtime.state().settings_ui().mcp().catalog_open(),
        "row press closes the catalog"
    );
    assert_eq!(
        runtime.state().settings_ui().text(SettingsField::McpName),
        entry.id,
        "row press pre-fills the catalog entry name"
    );
    assert_eq!(
        runtime.state().settings_ui().text(SettingsField::McpTarget),
        entry.url,
        "row press pre-fills the catalog entry URL"
    );
}

#[test]
fn viewer_honours_word_wrap_and_editor_font_size() {
    use super::viewer_state;
    let long = "abcdefghij".repeat(30);
    let (_dir, mut state) = viewer_state("viewer-wrap", "long.txt", vec![long], false);
    assert!(state.settings_ui().prefs().word_wrap());
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    fn node<'a>(el: &'a El, key: &str) -> Option<&'a El> {
        if el.key.as_deref() == Some(key) {
            return Some(el);
        }
        el.children.iter().find_map(|child| node(child, key))
    }
    assert!(node(&body, "viewer.hscroll").is_none(), "default wraps");
    let line = node(&body, "viewline.0").expect("line row");
    assert!(matches!(line.style.height, Size::Fixed(h) if (h - 20.0).abs() < 0.01));

    state.set_editor_font_size(20.0);
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    let line = node(&body, "viewline.0").expect("line row");
    assert!(matches!(line.style.height, Size::Fixed(h) if (h - 27.0).abs() < 0.01));

    state.set_word_wrap(false);
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    assert!(
        node(&body, "viewer.hscroll").is_some(),
        "unwrapped viewer scrolls sideways"
    );
    let line = node(&body, "viewline.0").expect("line row");
    assert!(matches!(line.style.height, Size::Fixed(h) if (h - 27.0).abs() < 0.01));
}

#[test]
fn terminal_import_field_reads_a_colour_scheme_file() {
    let (dir, mut state) = fresh("terminal-import");
    let source = dir.to_path_buf().join("Ocean.itermcolors");
    std::fs::write(
        &source,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Background Color</key><dict>
<key>Red Component</key><real>0.1</real>
<key>Green Component</key><real>0.2</real>
<key>Blue Component</key><real>0.3</real>
</dict>
<key>Foreground Color</key><dict>
<key>Red Component</key><real>0.9</real>
<key>Green Component</key><real>0.9</real>
<key>Blue Component</key><real>0.9</real>
</dict>
<key>Ansi 1 Color</key><dict>
<key>Red Component</key><real>1.0</real>
<key>Green Component</key><real>0.0</real>
<key>Blue Component</key><real>0.0</real>
</dict>
</dict></plist>
"##,
    )
    .expect("scheme file");
    state.show_settings_pane(SettingsPane::Terminal);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    click(&mut runtime, "settings.field.colour-scheme");
    let path = source.to_string_lossy().into_owned();
    for ch in path.chars() {
        runtime
            .state_mut()
            .handle_key(lumen_framework::KeyInput::Text(ch.to_string()));
    }
    runtime.frame(0.0);
    click(&mut runtime, "settings.terminal.import");
    assert_eq!(runtime.state().custom_themes().len(), 1);
    assert_eq!(runtime.state().custom_themes()[0].theme.name, "Ocean");
}

#[test]
fn select_opens_a_floating_list_and_the_keyboard_applies_a_choice() {
    let (_dir, mut state) = fresh("select-keyboard");
    state.show_settings_pane(SettingsPane::Appearance);
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    assert!(!has_key(&runtime, "settings.select.language.group"));
    click(&mut runtime, "settings.select.language");
    assert!(has_key(&runtime, "settings.select.language.group"));
    assert!(has_key(&runtime, "settings.lang.ko"));
    // The list is a window overlay, so the rows below the trigger keep their place.
    assert!(has_key(&runtime, "settings.row.language"));
    runtime.frame(0.0);
    // Highlight starts on the selected choice (System); Down twice passes English and lands on
    // the Korean one.
    for _ in 0..2 {
        runtime
            .state_mut()
            .handle_key(lumen_framework::KeyInput::Down);
    }
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Enter);
    runtime.frame(0.0);
    assert_eq!(
        runtime.state().settings_ui().prefs().lang,
        crate::state::Lang::Ko
    );
    assert!(runtime.state().settings_ui().open_select().is_none());
    assert!(!has_key(&runtime, "settings.select.language.group"));
}

#[test]
fn shortcuts_filter_chips_and_find_box_narrow_the_list() {
    let (_dir, mut state) = fresh("shortcut-filter");
    state.show_settings_pane(SettingsPane::Shortcuts);
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    assert!(has_key(&runtime, "settings.shortcuts.filter.modified"));
    assert!(
        has_key(&runtime, "settings.shortcut.palette.open.0")
            || runtime.tree_text().contains("Command palette")
    );
    click(&mut runtime, "settings.shortcuts.filter.modified");
    assert_eq!(runtime.state().settings_ui().shortcut_filter(), 1);
    runtime.frame(0.0);
    assert!(
        runtime
            .tree_text()
            .contains("No shortcuts match those filters.")
    );
    click(&mut runtime, "settings.shortcuts.filter.all");
    runtime.frame(0.0);
    assert!(
        !runtime
            .tree_text()
            .contains("No shortcuts match those filters.")
    );
}

#[test]
fn every_route_but_settings_keeps_the_rail_with_one_current_button() {
    for kind in crate::state::PageKind::ALL {
        let (_dir, mut state) = fresh(&format!("route-rail-{}", kind.key()));
        state.open_page(kind);
        let mut runtime = runtime_at(state, 1512.0, 948.0);
        let current: Vec<&str> = runtime
            .scene()
            .hits
            .iter()
            .filter(|hit| hit.access.as_ref().is_some_and(|access| access.current))
            .filter_map(|hit| hit.key.as_deref())
            .filter(|key| key.starts_with("rail."))
            .collect();
        if kind == crate::state::PageKind::Settings {
            // Settings brings its own navigation and takes the rail's place.
            assert!(!runtime.tree_text().contains("key=rail."), "{kind:?}");
        } else {
            assert_eq!(current.len(), 1, "{kind:?}: {current:?}");
        }
        finish_background_work(runtime.state_mut());
    }
}

/// General used to open a second copy of the Editor pane: its links and the Auto save search
/// hit now land on the Editor pane itself.
#[test]
fn old_editor_links_and_auto_save_open_the_editor_pane() {
    for slug in ["editor-link", "editor-diffs", "Editor and diffs"] {
        assert_eq!(
            SettingsPane::parse_link(slug),
            Some((SettingsPane::Editor, None)),
            "{slug}"
        );
    }
    let (_dir, mut state) = fresh("editor-links");
    state.show_settings();
    state.settings_set_query("auto save");
    state.settings_activate_result(0);
    state.handle_resize(1512.0, 3000.0);
    let runtime = runtime_at(state, 1512.0, 3000.0);
    assert_eq!(runtime.state().settings_ui().pane(), SettingsPane::Editor);
    assert!(has_key(&runtime, "settings.row.auto-save"));
}

/// The review block has no Close button of its own: Escape closes it, and so does leaving the
/// page through its close button, which the keyboard can reach.
#[test]
fn a_skill_review_is_left_by_keyboard() {
    let (_dir, mut state) = fresh("skill-review-escape");
    assert!(state.apply_scene("skills-review"));
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_at(state, 1512.0, 948.0);
    assert!(has_key(&runtime, "skills.review"));
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert!(!has_key(&runtime, "skills.review"));
    assert!(has_key(&runtime, "skills.body"), "Escape left the page too");
    assert!(runtime.focus_key_by_key("page.close.skills"));
    click(&mut runtime, "page.close.skills");
    assert!(!has_key(&runtime, "skills.body"));
    finish_background_work(runtime.state_mut());
}

/// The pairing row is named by the connector's own descriptor, whichever connector offers it.
#[test]
fn every_connector_names_its_own_pairing_code() {
    for kind in crate::state::bots::ConnectorKind::ALL {
        let (_dir, mut state) = fresh("pairing-name");
        state.show_settings_pane(SettingsPane::Bots);
        state.bots_create("").expect("bot");
        state.bots_toggle_connector_form(kind);
        state.handle_resize(1512.0, 6000.0);
        let mut runtime = runtime_at(state, 1512.0, 6000.0);
        let tree = runtime.tree_text();
        assert_eq!(
            tree.contains(&format!("{} pairing code", kind.title())),
            kind.form().pairing_code,
            "{}",
            kind.slug()
        );
        assert_eq!(
            tree.matches("pairing code").count() > 0,
            kind.form().pairing_code,
            "{} shows a code under another name",
            kind.slug()
        );
        finish_background_work(runtime.state_mut());
    }
}
