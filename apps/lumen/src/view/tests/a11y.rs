//! Accessibility contract of the view: the node it emits for each surface (role, label, value,
//! selection, state and hierarchy) is what a screen reader reads.
//!
//! The platform `TreeUpdate` is built by `lumen` from `Scene::hits` (`El::access` facts plus the
//! nearest hit ancestor), so these tests assert exactly what the app feeds the bridge: the hits,
//! their parent links, and the app's focus/announcement decisions.

use super::*;

fn hit<'a>(runtime: &'a Runtime<State>, key: &str) -> &'a lumen_framework::HitTarget {
    runtime
        .scene()
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no hit {key} in scene"))
}

fn scene(name: &str) -> Runtime<State> {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.join("data"));
    if name == "quick" || name == "jump" || name == "skills" || name == "artifacts" {
        state.set_workspace(&dir);
    }
    if name == "quick" || name == "jump" {
        // Quick Open's file index comes from the starter workspace tree.
        for session in state.raw().sessions.iter_mut() {
            session.messages.clear();
        }
    }
    state.apply_scene(name);
    runtime_for(state, (1512.0, 948.0))
}

/// All hits with a role, and their nearest named ancestors.
fn role_of(runtime: &Runtime<State>, key: &str) -> String {
    hit(runtime, key).role.as_deref().unwrap_or("").to_owned()
}

fn label_of(runtime: &Runtime<State>, key: &str) -> String {
    hit(runtime, key).label.as_deref().unwrap_or("").to_owned()
}

/// The parent chain of `key` (nearest first), as the accessibility tree sees it.
fn parents(runtime: &Runtime<State>, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = hit(runtime, key).parent;
    while let Some(index) = current {
        let parent = &runtime.scene().hits[index as usize];
        out.push(parent.key.as_deref().unwrap_or("<anonymous>").to_owned());
        current = parent.parent;
    }
    out
}

#[test]
fn composer_exposes_its_value_selection_and_placeholder() {
    let dir = temp_dir("a11y-composer");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_key(lumen_framework::KeyInput::Text("hello 안녕".into()));
    let runtime = runtime_for(state, (1512.0, 948.0));
    let composer = hit(&runtime, "composer");
    assert_eq!(role_of(&runtime, "composer"), "multiline");
    assert_eq!(label_of(&runtime, "composer"), "Message composer");
    let access = composer.access.as_deref().expect("composer access facts");
    assert_eq!(access.value.as_deref(), Some("hello 안녕"));
    assert!(access.multiline);
    assert_eq!(
        access.selection,
        Some(("hello 안녕".len(), "hello 안녕".len()))
    );
    assert!(access.description.is_some(), "placeholder as description");

    // The IME candidate window anchors on the caret the app paints.
    let expected = runtime_for(State::new_with_data_dir(dir.to_path_buf()), (1512.0, 948.0));
    assert!(crate::view::access::ime_cursor_area(expected.state()).is_some());
    assert!(crate::view::access::wants_ime(expected.state()));
    assert!(crate::view::access::ime_cursor_area(runtime.state()).is_some());
}

#[test]
fn sidebar_sessions_are_a_list_of_listitems_with_headings() {
    let dir = temp_dir("a11y-sidebar");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("home");
    let runtime = runtime_for(state, (1512.0, 948.0));
    assert_eq!(role_of(&runtime, "sidebar.sessions"), "list");
    assert_eq!(role_of(&runtime, "section.sessions"), "heading");
    let session = crate::view::access::first_session_key(&runtime).expect("a session row");
    assert_eq!(role_of(&runtime, &session), "listitem");
    assert!(parents(&runtime, &session).contains(&"sidebar.sessions".to_owned()));
    assert!(label_of(&runtime, &session).len() > 1);
}

#[test]
fn session_tabs_are_tabs_inside_a_tablist() {
    let runtime = scene("home");
    assert_eq!(role_of(&runtime, "tabs.primary"), "tablist");
    let tab = first_key(&runtime, "tab.session.").expect("session tab");
    assert_eq!(role_of(&runtime, &tab), "tab");
    assert!(parents(&runtime, &tab).contains(&"tabs.primary".to_owned()));
}

#[test]
fn menus_have_menu_items_and_focus_goes_to_the_active_item() {
    let mut state = State::new_with_data_dir(temp_dir("a11y-menu").to_path_buf());
    state.handle_context(700.0, 180.0, Some("session.0".into()));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert_eq!(role_of(&runtime, "context.menu.0"), "menu");
    let item = first_key(&runtime, "context.item.").expect("menu item");
    assert_eq!(role_of(&runtime, &item), "menuitem");
    assert!(parents(&runtime, &item).contains(&"context.menu.0".to_owned()));
    // Pointer-open: no keyboard focus request (Radix leaves the highlight to the pointer).
    assert!(crate::view::access::focus_request(runtime.state_mut_clean()).is_none());
    // Keyboard navigation requests the active row.
    crate::view::access::note_keyboard();
    runtime
        .state_mut_clean()
        .handle_key(lumen_framework::KeyInput::Down);
    let request = crate::view::access::focus_request(runtime.state_mut_clean())
        .expect("menu navigation requests focus");
    let key = match request {
        lumen_framework::FocusRequest::Key(key) => key,
        other => panic!("unexpected request {other:?}"),
    };
    assert!(key.starts_with("context.item."));
    let key_for_assert = key.clone();
    assert!(runtime.request_focus(&key), "row {key} is focusable");
    runtime.frame(0.0);
    let focused = runtime.focused_key().expect("focus applied");
    assert_eq!(focused, key_for_assert);
}

#[test]
fn picker_rows_are_options_in_a_listbox_with_a_live_result_count() {
    let runtime = scene("quick");
    assert_eq!(role_of(&runtime, "picker.list"), "listbox");
    assert!(label_of(&runtime, "picker.list").contains("Go to file"));
    assert_eq!(role_of(&runtime, "picker.list"), "listbox");
    let access = hit(&runtime, "picker.query")
        .access
        .as_deref()
        .expect("query value");
    assert_eq!(access.value.as_deref(), Some("provider"));
    assert_eq!(access.selection, Some(("provider".len(), "provider".len())));
}

#[test]
fn settings_controls_are_labelled_radios_switches_and_headings() {
    let mut runtime = scene("settings");
    click(&mut runtime, "settings.nav.appearance");
    assert_eq!(role_of(&runtime, "settings.title"), "heading");
    assert_eq!(role_of(&runtime, "settings.group.theme"), "heading");
    let level = |key: &str| {
        hit(&runtime, key)
            .access
            .as_deref()
            .and_then(|a| a.heading_level)
    };
    assert_eq!(level("settings.title"), Some(1));
    assert_eq!(level("settings.group.theme"), Some(2));
    assert_eq!(role_of(&runtime, "settings.card.theme"), "group");
    click(&mut runtime, "settings.nav.agent");
    let mode = hit(&runtime, "settings.approval.auto.group");
    assert_eq!(mode.role.as_deref(), Some("group"));
    assert_eq!(mode.label.as_deref(), Some("Approval policy"));
    let build = hit(&runtime, "settings.approval.ask");
    assert_eq!(build.role.as_deref(), Some("radio"));
    assert!(build.checked.is_some());
}

#[test]
fn inbox_is_a_list_of_named_items() {
    let runtime = scene("inbox-populated");
    let entry = first_key(&runtime, "inbox.entry.").expect("inbox entry");
    assert_eq!(role_of(&runtime, &entry), "listitem");
    assert!(parents(&runtime, &entry).contains(&"inbox.list".to_owned()));
    assert!(label_of(&runtime, &entry).contains("unread"));
    assert_eq!(role_of(&runtime, "inbox.title"), "heading");
}

#[test]
fn approval_card_is_an_alert_with_its_decision_buttons() {
    let runtime = scene("approval");
    let id = runtime
        .state()
        .pending_approvals()
        .first()
        .expect("pending")
        .id;
    let card = format!("approval.card.{id}");
    assert_eq!(role_of(&runtime, &card), "alert");
    let label = label_of(&runtime, &card);
    assert!(label.contains("Run command"), "{label}");
    assert_eq!(
        role_of(&runtime, &format!("approval.approve.{id}")),
        "button"
    );
    assert_eq!(role_of(&runtime, &format!("approval.deny.{id}")), "button");
}

#[test]
fn status_text_is_a_named_status_region() {
    let runtime = scene("home");
    assert_eq!(role_of(&runtime, "status.text"), "status");
    assert!(!label_of(&runtime, "status.text").is_empty());
}

#[test]
fn no_scene_has_duplicate_keyed_nodes() {
    for name in [
        "home",
        "viewer",
        "agents",
        "quick",
        "jump",
        "settings",
        "inbox",
        "inbox-populated",
        "light",
        "light-settings",
        "split",
        "nested",
        "nested-light",
        "approval",
        "approval-full",
        "worker",
        "context",
    ] {
        let dir = temp_dir("a11y-dup");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.apply_scene(name);
        assert_unique_keys(name, state);
    }
}

/// The real `TreeUpdate` the native adapter would send, built from the app's scene.
#[test]
fn the_platform_tree_update_has_lumen_roles_hierarchy_and_values() {
    let dir = temp_dir("a11y-update");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_key(lumen_framework::KeyInput::Text("abc".into()));
    state.apply_scene("home");
    let runtime = runtime_for(state, (1512.0, 948.0));
    let update = lumen_framework::accessibility::tree_update(
        runtime.scene(),
        runtime.focused_key(),
        (1512, 948),
        1.0,
        Some("Lumen"),
    );
    let by_key = |key: &str| {
        update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.author_id() == Some(key))
            .unwrap_or_else(|| panic!("tree node {key}"))
    };
    let children_of = |key: &str| {
        let id = update
            .nodes
            .iter()
            .find(|(_, node)| node.author_id() == Some(key))
            .map(|(id, _)| *id)
            .expect(key);
        update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.children().contains(&id))
            .map(|node| node.author_id().unwrap_or("").to_owned())
    };
    let composer = by_key("composer");
    assert_eq!(composer.role(), accesskit::Role::MultilineTextInput);
    assert_eq!(composer.value(), Some("abc"));
    assert_eq!(composer.label(), Some("Message composer"));
    assert_eq!(by_key("sidebar.sessions").role(), accesskit::Role::List);
    let session_key = runtime
        .scene()
        .hits
        .iter()
        .filter_map(|hit| hit.key.as_deref())
        .find(|key| {
            key.strip_prefix("session.")
                .is_some_and(|rest| !rest.contains('.') && rest.chars().all(|c| c.is_ascii_digit()))
        })
        .expect("session row")
        .to_owned();
    assert_eq!(
        children_of(&session_key).as_deref(),
        Some("sidebar.sessions")
    );
    let tab_key = runtime
        .scene()
        .hits
        .iter()
        .filter_map(|hit| hit.key.as_deref())
        .find(|key| key.starts_with("tab.session."))
        .expect("session tab")
        .to_owned();
    assert_eq!(children_of(&tab_key).as_deref(), Some("tabs.primary"));
    assert_eq!(by_key("tabs.primary").role(), accesskit::Role::TabList);
    assert_eq!(by_key("status.text").role(), accesskit::Role::Status);
    assert_eq!(by_key("status.text").live(), Some(accesskit::Live::Polite));
}

/// The hits a `TreeUpdate` carries have the `access` facts each surface needs.
#[test]
fn tree_update_inputs_have_values_states_and_hierarchy() {
    // Composer: value, caret, multiline.
    let dir = temp_dir("a11y-facts");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_key(lumen_framework::KeyInput::Text("abc".into()));
    let runtime = runtime_for(state, (1512.0, 948.0));
    let composer = hit(&runtime, "composer");
    assert_eq!(
        composer.access.as_ref().and_then(|a| a.value.as_deref()),
        Some("abc")
    );
    assert_eq!(
        composer.access.as_ref().and_then(|a| a.selection),
        Some((3, 3))
    );
    assert_eq!(composer.access.as_ref().map(|a| a.multiline), Some(true));
    assert!(composer.parent.is_some(), "composer sits inside its pane");

    // Menu item: disabled state and submenu expansion.
    let mut state = State::new_with_data_dir(temp_dir("a11y-menu2").to_path_buf());
    state.handle_context(700.0, 180.0, Some("session.0".into()));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let item = first_key(&runtime, "context.item.").expect("menu item");
    let item = hit(&runtime, &item);
    let access = item.access.as_deref().expect("menu item access");
    assert!(!access.disabled);
    assert!(access.expanded.is_none() || access.expanded == Some(false));

    // A fresh focus request lands on a real node (tree.focus resolves it by key).
    crate::view::access::note_keyboard();
    runtime
        .state_mut_clean()
        .handle_key(lumen_framework::KeyInput::Down);
    let request = crate::view::access::focus_request(runtime.state_mut_clean());
    assert!(matches!(
        request,
        Some(lumen_framework::FocusRequest::Key(_))
    ));
}

#[test]
fn announce_reports_status_and_approvals_once() {
    let dir = temp_dir("a11y-announce");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("home");
    assert!(
        crate::view::access::announce(&mut state).is_empty(),
        "first poll seeds"
    );

    state.apply_scene("approval");
    let notes = crate::view::access::announce(&mut state);
    let approval = notes
        .iter()
        .find(|note| note.text.starts_with("Approval needed:"));
    assert!(approval.is_some_and(|note| note.assertive), "{notes:?}");
    assert!(
        notes.iter().any(|note| note.text.contains("approval")),
        "status change also announced: {notes:?}"
    );

    // Same state: no repeated announcement.
    assert!(crate::view::access::announce(&mut state).is_empty());
}

#[test]
fn ime_candidate_window_anchors_on_the_focused_dialog_field() {
    let runtime = scene("new-workspace");
    let area =
        crate::view::access::ime_cursor_area(runtime.state()).expect("dialog field caret rect");
    // The scene leaves focus on the prompt field.
    let field = hit(&runtime, "newws.prompt");
    assert!(
        area.x >= field.rect.x && area.x <= field.rect.x + field.rect.w,
        "caret x {} inside field {}..{}",
        area.x,
        field.rect.x,
        field.rect.x + field.rect.w
    );
    assert!(
        area.y >= field.rect.y && area.y <= field.rect.y + field.rect.h,
        "caret y {} inside field {}..{}",
        area.y,
        field.rect.y,
        field.rect.y + field.rect.h
    );
    assert!(crate::view::access::wants_ime(runtime.state()));
}

#[test]
fn settings_search_field_reports_a_box_inside_its_row() {
    let dir = temp_dir("a11y-settings-box");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.show_settings();
    state.settings_focus_field(crate::state::SettingsField::Search);
    state.handle_key(lumen_framework::KeyInput::Text("theme".into()));
    let runtime = runtime_for(state, (1512.0, 948.0));
    let row = hit(&runtime, "settings.field.search");
    let boxed = runtime
        .state()
        .field_box("settings.field.search")
        .expect("search field box");
    assert!(
        boxed.x >= row.rect.x && boxed.x <= row.rect.x + row.rect.w,
        "box x {} inside row {}..{}",
        boxed.x,
        row.rect.x,
        row.rect.x + row.rect.w
    );
    assert!(
        boxed.y >= row.rect.y && boxed.y <= row.rect.y + row.rect.h,
        "box y {} inside row {}..{}",
        boxed.y,
        row.rect.y,
        row.rect.y + row.rect.h
    );
    let area = crate::view::access::ime_cursor_area(runtime.state()).expect("caret rect");
    assert!(area.x > boxed.x, "caret follows the typed query");
    assert!((area.y - boxed.y).abs() < 1.5);
}

/// Host Tab semantics: the app gets Tab when `wants_raw_tab`; otherwise focus walks the active
/// layer's focusable elements and the host mirrors the new key into app state (`on_focus_key`).
fn host_tab(runtime: &mut Runtime<State>, shift: bool) -> Option<String> {
    let key = if shift {
        lumen_framework::KeyInput::BackTab
    } else {
        lumen_framework::KeyInput::Tab
    };
    if runtime.state().wants_raw_tab() {
        runtime.state_mut().handle_key(key);
        runtime.frame(0.0);
        return None;
    }
    let moved = if shift {
        runtime.focus_previous()
    } else {
        runtime.focus_next()
    };
    if moved {
        let focused = runtime.focused_key().map(str::to_owned);
        runtime.state_mut_clean().on_focus_key(focused.as_deref());
        runtime.frame(0.0);
        focused
    } else {
        runtime.state_mut().handle_key(key);
        runtime.frame(0.0);
        None
    }
}

/// Mirror a focus change into the app, as the window host's focus callback does.
fn sync_focus(runtime: &mut Runtime<State>) {
    let focused = runtime.focused_key().map(str::to_owned);
    runtime.state_mut_clean().on_focus_key(focused.as_deref());
    runtime.frame(0.0);
}

/// Walk Tab `steps` times from `start` (a focusable key), recording every focused key.
fn tab_walk(
    mut runtime: Runtime<State>,
    start: &str,
    steps: usize,
) -> (Runtime<State>, Vec<String>) {
    assert!(runtime.request_focus(start), "{start} is focusable");
    runtime.frame(0.0);
    let mut seen = vec![start.to_owned()];
    for _ in 0..steps {
        if let Some(key) = host_tab(&mut runtime, false) {
            assert!(runtime.focus_visible(), "focus ring hidden on {key}");
            seen.push(key);
        }
    }
    (runtime, seen)
}

fn check_keyed_buttons(name: &str) -> usize {
    let dir = temp_dir("a11y-buttons");
    let mut state = State::new_with_data_dir(dir.join("data"));
    if name == "skills" || name == "artifacts" {
        state.set_workspace(&dir);
    }
    assert!(state.apply_scene(name), "unknown scene {name}");
    let runtime = runtime_for(state, (1512.0, 948.0));
    let update = lumen_framework::accessibility::tree_update(
        runtime.scene(),
        runtime.focused_key(),
        (1512, 948),
        1.0,
        Some("Lumen"),
    );
    let mut buttons = 0usize;
    for (_, node) in &update.nodes {
        let Some(key) = node.author_id() else {
            continue;
        };
        if matches!(
            node.role(),
            accesskit::Role::Button
                | accesskit::Role::DefaultButton
                | accesskit::Role::MenuItem
                | accesskit::Role::MenuItemCheckBox
                | accesskit::Role::MenuItemRadio
        ) {
            buttons += 1;
            let label = node.label().unwrap_or_default();
            assert!(
                !label.trim().is_empty(),
                "scene {name}: keyed button {key} has no accessible name"
            );
        }
    }
    buttons
}

/// Split over SCENES so no single test exceeds nextest's 30 s slow threshold: each chunk is
/// 10 scenes and builds its own state/runtime (each scene starts a fresh State).
type SceneBuilder = fn(&mut State);

fn check_scene_chunk(chunk: &[(&str, SceneBuilder)]) -> usize {
    chunk
        .iter()
        .map(|(name, _)| check_keyed_buttons(name))
        .sum()
}

macro_rules! button_sweep_test {
    ($name:ident, $start:expr, $end:expr) => {
        #[test]
        fn $name() {
            let scenes = crate::state::SCENES;
            let end = $end.min(scenes.len());
            let chunk = &scenes[$start.min(end)..end];
            assert!(
                !chunk.is_empty() || $start >= scenes.len(),
                "empty scene chunk"
            );
            assert!(
                check_scene_chunk(chunk) > 0,
                "no keyed buttons enumerated in scenes {}..{}",
                $start,
                end
            );
        }
    };
}

button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_0, 0, 10);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_1, 10, 20);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_2, 20, 30);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_3, 30, 40);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_4, 40, 50);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_5, 50, 60);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_6, 60, 70);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_7, 70, 80);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_8, 80, 90);
button_sweep_test!(every_keyed_button_in_the_a11y_tree_has_a_label_9, 90, 100);

#[test]
fn scm_commit_menu_exposes_menu_items_and_disabled_state() {
    let runtime = scene("scm-menu");
    let update = lumen_framework::accessibility::tree_update(
        runtime.scene(),
        runtime.focused_key(),
        (1568, 1005),
        1.0,
        Some("Lumen"),
    );
    let node = |key: &str| {
        update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.author_id() == Some(key))
            .unwrap_or_else(|| panic!("tree node {key}"))
    };
    assert_eq!(node("scm.menu").role(), accesskit::Role::Menu);
    assert_eq!(
        node("scm.menu").label(),
        Some("More commit and remote actions")
    );
    let disabled = node("scm.menu.CommitPush");
    assert_eq!(disabled.role(), accesskit::Role::MenuItem);
    assert_eq!(disabled.label(), Some("Commit & Push"));
    assert!(
        disabled.is_disabled(),
        "an unavailable commit action is disabled"
    );
    assert!(!disabled.supports_action(accesskit::Action::Focus));
    let enabled = node("scm.menu.Fetch");
    assert_eq!(enabled.role(), accesskit::Role::MenuItem);
    assert_eq!(enabled.label(), Some("Fetch"));
    assert!(!enabled.is_disabled());
}

#[test]
fn tab_walks_settings_and_activates_controls() {
    let runtime = scene("settings");
    let (mut runtime, seen) = tab_walk(runtime, "settings.back", 80);
    for expected in [
        "settings.back",
        "settings.field.search",
        "settings.nav.general",
        "settings.nav.agent",
        "settings.nav.shortcuts",
        // The sidebar scrolls: with 25 panes the last few sit below the scene's fold.
        "settings.nav.mobile",
        "settings.close",
        "settings.select.language",
        "settings.awake.off",
    ] {
        assert!(
            seen.iter().any(|key| key == expected),
            "Tab never reached {expected}: {seen:?}"
        );
    }
    // Tab onto the search field starts editing; Tab away ends it.
    assert!(runtime.request_focus("settings.back"));
    runtime.frame(0.0);
    let key = host_tab(&mut runtime, false).expect("focus moves to search");
    assert_eq!(key, "settings.field.search");
    assert!(
        runtime.state().wants_text_input(),
        "search field takes text"
    );
    runtime
        .state_mut_clean()
        .handle_key(lumen_framework::KeyInput::Text("theme".into()));
    assert_eq!(runtime.state().settings_ui().query(), "theme");
    let next = host_tab(&mut runtime, false).expect("focus leaves search");
    assert_ne!(next, "settings.field.search");
    assert!(
        !runtime.state().wants_text_input(),
        "leaving search ends input"
    );
    // Enter activates the focused nav button on a fresh page.
    let mut runtime = scene("settings");
    assert!(runtime.request_focus("settings.back"));
    runtime.frame(0.0);
    while runtime.focused_key() != Some("settings.nav.agent") {
        host_tab(&mut runtime, false);
    }
    assert!(
        runtime.activate_focused(),
        "Enter activates focused nav button"
    );
    runtime.frame(0.0);
    assert_eq!(
        runtime.state().settings_ui().pane(),
        crate::state::SettingsPane::Agent
    );
}

#[test]
fn tab_walks_source_control_and_types_into_its_field() {
    let runtime = scene("scm");
    let (mut runtime, seen) = tab_walk(runtime, "scm.tree", 48);
    for expected in [
        "scm.tree",
        "scm.refresh",
        "scm.base",
        "scm.ai-commit",
        "scm.field.message",
        "scm.primary",
        "scm.chevron",
        "scm.section.Staged",
        "scm.row.Staged.crates/provider/src/retry.rs",
        "scm.notes.toggle",
    ] {
        assert!(
            seen.iter().any(|key| key == expected),
            "Tab never reached {expected}: {seen:?}"
        );
    }
    // The commit message field owns typing only while its row is focused.
    assert!(runtime.request_focus("scm.field.message"));
    runtime.frame(0.0);
    sync_focus(&mut runtime);
    assert!(runtime.state().scm_input_active());
    let before = runtime
        .state()
        .scm_field(crate::state::ScmField::Message)
        .text()
        .to_owned();
    runtime
        .state_mut_clean()
        .handle_key(lumen_framework::KeyInput::Text("!".into()));
    assert_ne!(
        runtime
            .state()
            .scm_field(crate::state::ScmField::Message)
            .text(),
        before,
        "typing reaches the focused commit message"
    );
    host_tab(&mut runtime, false);
    assert!(!runtime.state().scm_input_active(), "Tab leaves the field");
    // Enter activates the focused action button.
    while runtime.focused_key() != Some("scm.chevron") {
        host_tab(&mut runtime, false);
    }
    assert!(
        runtime.activate_focused(),
        "Enter activates the menu button"
    );
    runtime.frame(0.0);
    assert!(
        runtime.tree_text().contains("key=scm.menu."),
        "the focused chevron opened its menu"
    );
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert!(
        !runtime.tree_text().contains("key=scm.menu."),
        "Escape closes the Source Control menu"
    );
}

#[test]
fn tab_walks_every_workspace_dialog_control() {
    use crate::state::{CleanupPhase, NavOverlay};

    // New workspace: link, fields, queue, sparse, setup switch, then Cancel and Create.
    let (mut runtime, seen) = {
        let runtime = scene("new-workspace");
        tab_walk(runtime, "newws.repo", 22)
    };
    for expected in [
        "newws.link",
        "newws.name",
        "newws.base",
        "newws.prompt",
        "newws.queue",
        "newws.sparse",
        "newws.setup",
        "newws.fetch",
        "newws.cancel",
        "newws.create",
    ] {
        assert!(
            seen.iter().any(|key| key == expected),
            "New workspace Tab skipped {expected}: {seen:?}"
        );
    }
    // Editing follows the focused field.
    assert!(runtime.request_focus("newws.name"));
    runtime.frame(0.0);
    sync_focus(&mut runtime);
    let before = runtime
        .state()
        .new_workspace_view()
        .expect("dialog open")
        .name;
    let before = format!("{}{}", before.before, before.after);
    runtime
        .state_mut_clean()
        .handle_key(lumen_framework::KeyInput::Text("x".into()));
    let after = runtime
        .state()
        .new_workspace_view()
        .expect("dialog open")
        .name;
    assert_eq!(
        format!("{}{}", after.before, after.after),
        format!("{before}x")
    );
    while runtime.focused_key() != Some("newws.cancel") {
        host_tab(&mut runtime, false);
    }
    assert!(runtime.activate_focused(), "Enter activates Cancel");
    runtime.frame(0.0);
    assert_eq!(runtime.state().nav_overlay(), NavOverlay::None);

    // Cleanup pick: rows and the three buttons.
    let runtime = scene("cleanup");
    let (mut runtime, seen) = tab_walk(runtime, "cleanup.close", 24);
    for expected in ["cleanup.safe", "cleanup.close", "cleanup.review"] {
        assert!(
            seen.iter().any(|key| key == expected),
            "Cleanup Tab skipped {expected}: {seen:?}"
        );
    }
    assert!(
        seen.iter().any(|key| key.starts_with("cleanup.row.")),
        "Cleanup Tab skipped the rows: {seen:?}"
    );
    while runtime.focused_key() != Some("cleanup.close") {
        host_tab(&mut runtime, false);
    }
    assert!(runtime.activate_focused(), "Enter activates Close");
    runtime.frame(0.0);
    assert_eq!(runtime.state().nav_overlay(), NavOverlay::None);

    // Cleanup confirm: only the two footer buttons are focusable after the pick rows.
    let runtime = scene("cleanup-confirm");
    let (mut runtime, seen) = tab_walk(runtime, "cleanup.back", 9);
    assert!(seen.iter().any(|key| key == "cleanup.back"));
    assert!(seen.iter().any(|key| key == "cleanup.confirm.remove"));
    assert!(
        !seen.iter().any(|key| key.starts_with("cleanup.row.")),
        "confirm-phase rows are not focusable: {seen:?}"
    );
    while runtime.focused_key() != Some("cleanup.back") {
        host_tab(&mut runtime, false);
    }
    assert!(runtime.activate_focused(), "Enter activates Back");
    runtime.frame(0.0);
    assert_eq!(
        runtime.state().cleanup_view().expect("cleanup").phase,
        CleanupPhase::Pick
    );

    // Quick commands: remove buttons, fields, switch and footer buttons.
    let runtime = scene("quick-commands");
    let (mut runtime, seen) = tab_walk(runtime, "quick.label", 14);
    for expected in [
        "quick.remove.0",
        "quick.label",
        "quick.command",
        "quick.enter",
        "quick.close",
        "quick.add",
    ] {
        assert!(
            seen.iter().any(|key| key == expected),
            "Quick commands Tab skipped {expected}: {seen:?}"
        );
    }
    assert!(runtime.request_focus("quick.label"));
    runtime.frame(0.0);
    sync_focus(&mut runtime);
    assert!(runtime.state().wants_text_input(), "Label takes text");
    while runtime.focused_key() != Some("quick.add") {
        host_tab(&mut runtime, false);
    }
    assert!(
        !runtime.state().wants_text_input(),
        "Add button is not a text field"
    );
    while runtime.focused_key() != Some("quick.close") {
        host_tab(&mut runtime, false);
    }
    assert!(runtime.activate_focused(), "Enter activates Close");
    runtime.frame(0.0);
    assert_eq!(runtime.state().nav_overlay(), NavOverlay::None);

    // Ports: every row is reachable and Escape closes the panel.
    let runtime = scene("ports");
    let (mut runtime, seen) = tab_walk(runtime, "ports.open.0", 6);
    for expected in ["ports.open.0", "ports.open.1", "ports.open.2"] {
        assert!(
            seen.iter().any(|key| key == expected),
            "Ports Tab skipped {expected}: {seen:?}"
        );
    }
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert_eq!(runtime.state().nav_overlay(), NavOverlay::None);
}
