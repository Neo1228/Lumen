//! Settings sidebar, panes, search, narrow layout, fields and translation.

use super::*;
use crate::state::{SETTINGS_ENTRIES, SettingsField, SettingsPane};
use crate::view::settings::i18n::ko;

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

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
        state.show_settings_pane(pane);
        // Tall enough that no row is cut off by the scroll viewport.
        state.handle_resize(1512.0, 3000.0);
        let runtime = runtime_at(state, 1512.0, 3000.0);
        for entry in SETTINGS_ENTRIES.iter().filter(|entry| entry.pane == pane) {
            assert!(
                has_key(&runtime, &format!("settings.row.{}", entry.anchor)),
                "{pane:?}: no row for anchor {}",
                entry.anchor
            );
        }
    }
}

#[test]
fn every_pane_keeps_its_keys_unique() {
    for pane in SettingsPane::ALL {
        let (_dir, mut state) = fresh(&format!("unique-{}", pane.slug()));
        state.show_settings_pane(pane);
        assert_unique_keys(pane.slug(), state);
    }
}

#[test]
fn sidebar_lists_every_pane_and_clicking_one_opens_it() {
    let (_dir, mut state) = fresh("sidebar");
    state.show_settings();
    let mut runtime = runtime_at(state, 1512.0, 948.0);
    for pane in SettingsPane::ALL {
        assert!(
            has_key(&runtime, &format!("settings.nav.{}", pane.slug())),
            "{pane:?}"
        );
    }
    assert!(has_key(&runtime, "settings.back"));
    assert!(has_key(&runtime, "settings.field.search"));
    click(&mut runtime, "settings.nav.terminal");
    assert_eq!(runtime.state().settings_ui().pane(), SettingsPane::Terminal);
    assert!(
        runtime.tree_text().contains("\"Terminal session\""),
        "{}",
        runtime.tree_text()
    );
    click(&mut runtime, "settings.back");
    assert_ne!(
        runtime.state().panels().center_tab,
        crate::state::CenterTab::Settings
    );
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
fn search_without_a_match_offers_to_clear() {
    let (_dir, mut state) = fresh("search-none");
    state.show_settings();
    state.settings_focus_field(SettingsField::Search);
    state.handle_key(lumen_framework::KeyInput::Text("zzzzqq".into()));
    let mut runtime = runtime_at(state, 1512.0, 948.0);
    assert!(
        runtime.tree_text().contains("No settings match"),
        "{}",
        runtime.tree_text()
    );
    click(&mut runtime, "settings.search.reset");
    assert_eq!(runtime.state().settings_ui().query(), "");
}

#[test]
fn narrow_panes_open_the_sidebar_as_a_left_sheet() {
    let (_dir, mut state) = fresh("narrow");
    state.show_settings();
    // The view lays out the state's viewport, so it must be told the size too.
    state.handle_resize(800.0, 1400.0);
    let mut runtime = runtime_at(state, 800.0, 1400.0);
    // Below 816px the page has no sidebar, only the header button that opens the sheet.
    assert!(has_key(&runtime, "settings.nav.toggle"));
    assert!(!has_key(&runtime, "settings.nav.general"));
    assert!(!has_key(&runtime, "settings.field.search"));
    click(&mut runtime, "settings.nav.toggle");
    assert!(has_key(&runtime, "settings.sheet"), "the sheet opens");
    assert!(has_key(&runtime, "settings.sheet.scrim"));
    assert!(has_key(&runtime, "settings.field.search"));
    // Escape closes the sheet before it leaves Settings.
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert!(!runtime.state().settings_ui().nav_open());
    assert!(runtime.state().settings_fullscreen());
    click(&mut runtime, "settings.nav.toggle");
    click(&mut runtime, "settings.nav.appearance");
    assert_eq!(
        runtime.state().settings_ui().pane(),
        SettingsPane::Appearance
    );
    assert!(
        !has_key(&runtime, "settings.sheet"),
        "choosing a pane closes the sheet"
    );
}

#[test]
fn language_switch_translates_nav_header_and_rows() {
    let (_dir, mut state) = fresh("lang");
    state.show_settings();
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    assert!(runtime.tree_text().contains("\"Back to app\""));
    click(&mut runtime, "settings.select.language");
    click(&mut runtime, "settings.lang.ko");
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("\"앱으로 돌아가기\""), "{text}");
    assert!(text.contains("\"일반\""), "{text}");
    assert!(text.contains("\"언어\""), "{text}");
    assert!(!text.contains("\"Back to app\""));
    click(&mut runtime, "settings.select.language");
    click(&mut runtime, "settings.lang.en");
    assert!(runtime.tree_text().contains("\"Back to app\""));
}

#[test]
fn language_selector_offers_every_language_by_native_name() {
    let (_dir, mut state) = fresh("lang-native");
    state.show_settings();
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    click(&mut runtime, "settings.select.language");
    for lang in crate::state::Lang::ALL {
        assert!(
            has_key(&runtime, lang.catalog_key()),
            "language option {} is missing",
            lang.catalog_key()
        );
    }
    for language in crate::state::Language::ALL {
        let label = format!("\"{}\"", language.native_name());
        assert!(
            runtime.tree_text().contains(&label),
            "native name {label} is missing from the language list"
        );
    }
    click(&mut runtime, "settings.lang.de");
    assert_eq!(
        runtime.state().settings_ui().prefs().lang,
        crate::state::Lang::De
    );
    assert_eq!(runtime.state().lang(), crate::state::Language::De);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("\"Zur App zurückkehren\""), "{text}");
    assert!(text.contains("\"Allgemein\""), "{text}");
    assert!(text.contains("\"Sprache\""), "{text}");
    assert!(!text.contains("\"Back to app\""), "{text}");
    click(&mut runtime, "settings.select.language");
    click(&mut runtime, "settings.lang.en");
    assert!(runtime.tree_text().contains("\"Back to app\""));
}

#[test]
fn every_pane_and_searchable_title_has_a_korean_entry() {
    for pane in SettingsPane::ALL {
        assert!(ko(pane.title()).is_some(), "pane {}", pane.title());
        if let Some(title) = pane.group().title() {
            assert!(ko(title).is_some(), "group {title}");
        }
    }
    for entry in SETTINGS_ENTRIES.iter() {
        assert!(ko(entry.title).is_some(), "entry {}", entry.title);
    }
}

#[test]
fn mcp_form_adds_a_server_through_the_page() {
    let (_dir, mut state) = fresh("mcp-form");
    state.show_settings_pane(SettingsPane::Mcp);
    state.handle_resize(1512.0, 2600.0);
    let mut runtime = runtime_at(state, 1512.0, 2600.0);
    assert!(!has_key(&runtime, "settings.field.mcp-name"));
    click(&mut runtime, "settings.mcp.add");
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
    assert!(has_key(&runtime, "settings.mcp.edit.files"));
    click(&mut runtime, "settings.mcp.toggle.files");
    assert!(runtime.tree_text().contains("\"disabled\""));
    click(&mut runtime, "settings.mcp.remove.files");
    assert!(
        has_key(&runtime, "settings.mcp.edit.files"),
        "first press only arms"
    );
    click(&mut runtime, "settings.mcp.remove.files");
    assert!(!has_key(&runtime, "settings.mcp.edit.files"));
}

#[test]
fn privacy_clear_button_arms_then_clears() {
    let (_dir, mut state) = fresh("privacy");
    state.apply_scene("inbox-populated");
    state.show_settings_pane(SettingsPane::Privacy);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    assert!(
        runtime.tree_text().contains("never records file names"),
        "the statement is on the page"
    );
    click(&mut runtime, "settings.privacy.inbox");
    assert!(runtime.tree_text().contains("Press again to confirm"));
    assert!(!runtime.state().inbox().is_empty());
    click(&mut runtime, "settings.privacy.inbox");
    assert!(runtime.state().inbox().is_empty());
}

#[test]
fn notification_switches_and_test_button_work() {
    let (_dir, mut state) = fresh("notify");
    state.show_settings_pane(SettingsPane::Notifications);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    click(&mut runtime, "settings.notify.agent");
    assert!(!runtime.state().settings_ui().prefs().notify_agent);
    click(&mut runtime, "settings.notify.agent");
    assert!(runtime.state().settings_ui().prefs().notify_agent);
    let before = runtime.state().inbox().len();
    click(&mut runtime, "settings.notify.test");
    assert_eq!(runtime.state().inbox().len(), before + 1);
}

#[test]
fn doctor_pane_lists_every_probed_tool_with_its_status() {
    let (_dir, mut state) = fresh("doctor");
    state.show_settings_pane(SettingsPane::Advanced);
    let tool = |name: &'static str, path: Option<&str>| lumen_state::ToolProbe {
        name,
        purpose: "test tool",
        path: path.map(str::to_owned),
        version: "1.0".to_owned(),
    };
    state.seed_doctor_results(vec![
        tool("git", Some("/usr/bin/git")),
        tool("gh", None),
        tool("rust-analyzer", Some("/x/ra")),
        tool("lldb-dap", None),
        tool("ssh", Some("/usr/bin/ssh")),
        tool("shell", Some("/bin/zsh")),
    ]);
    state.handle_resize(1512.0, 4200.0);
    let runtime = runtime_at(state, 1512.0, 4200.0);
    let text = runtime.tree_text();
    for tool in [
        "\"git\"",
        "\"gh\"",
        "\"rust-analyzer\"",
        "\"lldb-dap\"",
        "\"ssh\"",
        "\"shell\"",
    ] {
        assert!(text.contains(tool), "{tool} missing: {text}");
    }
    assert!(text.contains("\"Not found\""));
    assert!(text.contains("\"Found\""));
}

#[test]
fn appearance_zoom_stepper_and_density_work() {
    let (_dir, mut state) = fresh("appearance-controls");
    state.show_settings_pane(SettingsPane::Appearance);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    assert_eq!(runtime.state().ui_zoom(), 1.0);
    click(&mut runtime, "settings.zoom.in");
    assert!((runtime.state().ui_zoom() - 1.1).abs() < 0.001);
    click(&mut runtime, "settings.zoom.out");
    assert!((runtime.state().ui_zoom() - 1.0).abs() < 0.001);
    click(&mut runtime, "settings.zoom.out");
    assert!((runtime.state().ui_zoom() - 0.9).abs() < 0.001);
    click(&mut runtime, "settings.zoom.reset");
    assert!((runtime.state().ui_zoom() - 1.0).abs() < 0.001);
    click(&mut runtime, "settings.density.compact");
    assert_eq!(
        runtime.state().settings_ui().prefs().density,
        crate::state::Density::Compact
    );
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("\"Compact\""));
}

#[test]
fn editor_terminal_fonts_word_wrap_scrollback_and_sound_work() {
    let (_dir, mut state) = fresh("text-controls");
    state.show_settings_pane(SettingsPane::Editor);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    click(&mut runtime, "settings.editor.font.up");
    assert_eq!(
        runtime.state().settings_ui().prefs().editor_font_size(),
        14.0
    );
    click(&mut runtime, "settings.editor.font.down");
    assert_eq!(
        runtime.state().settings_ui().prefs().editor_font_size(),
        13.0
    );
    assert!(runtime.state().settings_ui().prefs().word_wrap());
    click(&mut runtime, "settings.wordwrap");
    assert!(!runtime.state().settings_ui().prefs().word_wrap());
    click(&mut runtime, "settings.wordwrap");
    assert!(runtime.state().settings_ui().prefs().word_wrap());

    let (_dir, mut state) = fresh("terminal-controls");
    state.show_settings_pane(SettingsPane::Terminal);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    click(&mut runtime, "settings.terminal.font.up");
    assert_eq!(
        runtime.state().settings_ui().prefs().terminal_font_size(),
        13.0
    );
    click(&mut runtime, "settings.terminal.font.down");
    assert_eq!(
        runtime.state().settings_ui().prefs().terminal_font_size(),
        12.5
    );
    click(&mut runtime, "settings.scrollback.50000");
    assert_eq!(
        runtime.state().settings_ui().prefs().terminal_scrollback(),
        50_000
    );
    // Font family and palette hide their choices behind a compact select until opened.
    assert!(!has_key(
        &runtime,
        "settings.select.terminal_font_family.group"
    ));
    click(&mut runtime, "settings.select.terminal_font_family");
    assert!(has_key(
        &runtime,
        "settings.select.terminal_font_family.group"
    ));
    assert!(has_key(&runtime, "settings.fontfamily.menlo"));
    click(&mut runtime, "settings.fontfamily.menlo");
    assert_eq!(
        runtime.state().settings_ui().prefs().terminal_font_family(),
        Some("Menlo")
    );
    assert!(!has_key(
        &runtime,
        "settings.select.terminal_font_family.group"
    ));
    click(&mut runtime, "settings.select.terminal_palette");
    assert!(has_key(&runtime, "settings.select.terminal_palette.group"));
    click(&mut runtime, "settings.palette.ember");
    assert_eq!(
        runtime
            .state()
            .settings_ui()
            .prefs()
            .terminal_palette()
            .id(),
        "ember"
    );
    assert!(!has_key(&runtime, "settings.select.terminal_palette.group"));
    click(&mut runtime, "settings.select.terminal_palette");
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert!(runtime.state().settings_ui().open_select().is_none());
    assert_eq!(runtime.state().settings_ui().pane(), SettingsPane::Terminal);

    let (_dir, mut state) = fresh("notification-sound");
    state.show_settings_pane(SettingsPane::Notifications);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    assert!(runtime.state().settings_ui().prefs().notify_sound);
    click(&mut runtime, "settings.notify.sound");
    assert!(!runtime.state().settings_ui().prefs().notify_sound);
}

#[test]
fn search_results_highlight_matching_title_text() {
    let (_dir, mut state) = fresh("search-highlight");
    state.show_settings();
    state.settings_focus_field(SettingsField::Search);
    state.settings_set_query("wrap");
    state.handle_resize(1512.0, 948.0);
    let runtime = runtime_at(state, 1512.0, 948.0);
    let tree = runtime.tree_text();
    assert!(tree.contains("key=settings.result.0"), "{tree}");
    assert!(tree.contains("\"Word \""), "{tree}");
    assert!(tree.contains("\"wrap\""), "{tree}");
}

#[test]
fn viewer_honours_word_wrap_and_editor_font_size() {
    use super::bench::viewer_state;
    let long = "abcdefghij".repeat(30);
    let (_dir, mut state) = viewer_state("viewer-wrap", "long.txt", vec![long.clone()], false);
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
fn colour_theme_motion_and_sound_controls_work() {
    let (dir, mut state) = fresh("new-settings-controls");
    let themes = dir.to_path_buf().join("themes");
    std::fs::create_dir_all(&themes).expect("themes dir");
    std::fs::write(
        themes.join("moss.json"),
        r##"{"name":"Moss","dark":true,"colors":{"background":"#102010","foreground":"#e6f0e6"}}"##,
    )
    .expect("theme file");
    state.tick();
    state.show_settings_pane(SettingsPane::Appearance);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    click(&mut runtime, "settings.select.colour-theme");
    click(&mut runtime, "settings.colour-theme.1");
    assert_eq!(runtime.state().settings_ui().prefs().theme_id, "moss");
    assert_eq!(
        runtime
            .state()
            .active_theme()
            .map(|theme| theme.name.as_str()),
        Some("Moss")
    );
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("\"Moss\""));
    click(&mut runtime, "settings.select.colour-theme");
    click(&mut runtime, "settings.colour-theme.0");
    assert_eq!(runtime.state().settings_ui().prefs().theme_id, "");
    assert!(runtime.state().theme_is_dark());

    assert_eq!(
        runtime.state().settings_ui().prefs().reduce_motion,
        crate::state::ReduceMotion::System
    );
    click(&mut runtime, "settings.motion.reduced");
    assert!(runtime.state().reduce_motion_effective());
    click(&mut runtime, "settings.motion.full");
    assert!(!runtime.state().reduce_motion_effective());
    click(&mut runtime, "settings.motion.system");
    // "System" follows the host's accessibility setting, which a CI runner may have enabled.
    assert_eq!(
        runtime.state().settings_ui().prefs().reduce_motion,
        crate::state::ReduceMotion::System
    );

    let (_dir, mut state) = fresh("new-notification-sounds");
    state.show_settings_pane(SettingsPane::Notifications);
    state.handle_resize(1512.0, 4200.0);
    let mut runtime = runtime_at(state, 1512.0, 4200.0);
    click(&mut runtime, "settings.select.notify_sound_turn");
    click(&mut runtime, "settings.sound.turn.ping");
    assert_eq!(
        runtime.state().settings_ui().prefs().sound_turn,
        crate::state::NotifySound::Ping
    );
    click(&mut runtime, "settings.select.notify_sound_agent");
    click(&mut runtime, "settings.sound.agent.tink");
    assert_eq!(
        runtime.state().settings_ui().prefs().sound_agent,
        crate::state::NotifySound::Tink
    );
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
    state.show_settings();
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    assert!(!has_key(&runtime, "settings.select.language.group"));
    click(&mut runtime, "settings.select.language");
    assert!(has_key(&runtime, "settings.select.language.group"));
    assert!(has_key(&runtime, "settings.lang.ko"));
    // The list is a window overlay, so the rows below the trigger keep their place.
    assert!(has_key(&runtime, "settings.awake.off"));
    runtime.frame(0.0);
    // Highlight starts on the selected choice (English); Down moves to the Korean one.
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Down);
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
fn clicking_the_scrim_closes_an_open_select() {
    let (_dir, mut state) = fresh("select-scrim");
    state.show_settings();
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    click(&mut runtime, "settings.select.language");
    click(&mut runtime, "settings.select.scrim");
    assert!(runtime.state().settings_ui().open_select().is_none());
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
fn experimental_switch_changes_the_flag_and_reset_restores_it() {
    use crate::state::FeatureFlag;
    let (_dir, mut state) = fresh("flags-pane");
    state.show_settings_pane(SettingsPane::Experimental);
    let mut runtime = runtime_at(state, 1512.0, 948.0);
    assert!(has_key(&runtime, "settings.flag.multi-window"));
    click(&mut runtime, "settings.flag.multi-window");
    assert!(!runtime.state().feature_enabled(FeatureFlag::MultiWindow));
    click(&mut runtime, "settings.flags.reset");
    assert!(runtime.state().feature_enabled(FeatureFlag::MultiWindow));
}

#[test]
fn remote_pane_adds_connects_and_removes_a_host() {
    let (_dir, mut state) = fresh("remote-pane");
    state.show_settings_pane(SettingsPane::Remote);
    state.settings_focus_field(SettingsField::RemoteHost);
    state.handle_key(lumen_framework::KeyInput::Text("build.internal".into()));
    let mut runtime = runtime_at(state, 1512.0, 1200.0);
    click(&mut runtime, "settings.remote.add");
    assert_eq!(runtime.state().remote_hosts().len(), 1);
    runtime.frame(0.0);
    assert!(has_key(&runtime, "settings.remote.connect.0"));
    assert!(
        runtime
            .tree_text()
            .contains("ssh -p 2222 lumen@build.internal")
    );
    click(&mut runtime, "settings.remote.remove.0");
    assert!(runtime.state().remote_hosts().is_empty());
}

#[test]
fn shortcut_row_disables_and_enables_its_chords() {
    let (_dir, mut state) = fresh("shortcut-disable-pane");
    state.show_settings_pane(SettingsPane::Shortcuts);
    state.handle_resize(1512.0, 2400.0);
    let mut runtime = runtime_at(state, 1512.0, 2400.0);
    let id = "session.new";
    let menu = format!("settings.select.{id}");
    let key = format!("settings.shortcut.{id}.menu.disable");
    click(&mut runtime, &menu);
    assert!(has_key(&runtime, &key));
    click(&mut runtime, &key);
    runtime.frame(0.0);
    assert!(has_key(&runtime, &format!("settings.shortcut.{id}.enable")));
    click(&mut runtime, &format!("settings.shortcut.{id}.enable"));
    runtime.frame(0.0);
    click(&mut runtime, &menu);
    assert!(has_key(&runtime, &key));
}
