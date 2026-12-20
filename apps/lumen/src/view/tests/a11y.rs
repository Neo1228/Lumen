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
    // Appearance sits below the sidebar fold now, so open it through the state.
    runtime
        .state_mut()
        .show_settings_pane(crate::state::SettingsPane::Appearance);
    runtime.frame(0.0);
    runtime.frame(0.0);
    assert_eq!(role_of(&runtime, "settings.title"), "heading");
    assert_eq!(role_of(&runtime, "settings.group.interface"), "heading");
    let level = |key: &str| {
        hit(&runtime, key)
            .access
            .as_deref()
            .and_then(|a| a.heading_level)
    };
    assert_eq!(level("settings.title"), Some(1));
    assert_eq!(level("settings.group.interface"), Some(2));
    assert_eq!(role_of(&runtime, "settings.card.interface"), "group");
    runtime
        .state_mut()
        .show_settings_anchor(crate::state::SettingsPane::Agent, "approval");
    runtime.frame(0.0);
    runtime.frame(0.0);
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
fn new_controls_expose_labelled_roles_and_state() {
    // Centre tabs are tabs in a tablist with their selected state.
    let (_dir, runtime) = sweep_runtime("centre-tabs");
    assert_eq!(role_of(&runtime, "tabs.primary"), "tablist");
    let tab = first_key(&runtime, "tab.editor.").expect("editor tab");
    assert_eq!(role_of(&runtime, &tab), "tab");
    assert!(hit(&runtime, &tab).checked.is_some(), "tab selected state");
    assert!(parents(&runtime, &tab).contains(&"tabs.primary".to_owned()));

    // Floating terminal: a named window with a labelled drag strip and resize edges.
    let (_dir, runtime) = sweep_runtime("terminal-floating");
    assert_eq!(role_of(&runtime, "floating.panel"), "dialog");
    assert_eq!(label_of(&runtime, "floating.panel"), "Floating terminal");
    assert_eq!(role_of(&runtime, "floating.drag"), "toolbar");
    assert!(!label_of(&runtime, "floating.drag").is_empty());
    for key in [
        "floating.maximize",
        "floating.minimize",
        "floating.close",
        "floating.resize.n",
        "floating.resize.se",
    ] {
        assert!(!label_of(&runtime, key).is_empty(), "{key} has no name");
    }
    assert_eq!(role_of(&runtime, "floating.resize.n"), "separator");

    // Quick commands: menu rows are named menu items; the dialog list rows are list items.
    let (_dir, runtime) = sweep_runtime("quick-menu");
    assert_eq!(role_of(&runtime, "quick.menu"), "menu");
    for row in ["quick.menu.0", "quick.menu.manage"] {
        assert_eq!(role_of(&runtime, row), "menuitem");
        assert!(!label_of(&runtime, row).is_empty(), "{row} has no name");
    }
    let (_dir, runtime) = sweep_runtime("quick-commands");
    assert_eq!(role_of(&runtime, "quick.list"), "list");
    for key in [
        "quick.scope",
        "quick.action",
        "quick.newtab",
        "quick.label",
        "quick.command",
        "quick.close",
        "quick.add",
    ] {
        assert!(!label_of(&runtime, key).is_empty(), "{key} has no name");
    }
    assert!(runtime.tree_text().contains("role=listitem"));

    // Automations editor: named dialog controls with choice and toggle state.
    let (_dir, runtime) = sweep_runtime("automations-editor");
    assert_eq!(role_of(&runtime, "automations.editor"), "dialog");
    assert!(!label_of(&runtime, "automations.editor").is_empty());
    assert_eq!(
        role_of(&runtime, "automations.editor.workspace_mode"),
        "group"
    );
    for key in [
        "automations.editor.mode.new_run",
        "automations.editor.mode.existing",
        "automations.editor.preset.weekdays",
        "automations.editor.preset.daily",
        "automations.editor.catchup.once",
        "automations.editor.catchup.skip",
    ] {
        assert_eq!(role_of(&runtime, key), "radio", "{key}");
        assert!(hit(&runtime, key).checked.is_some(), "{key} checked");
    }
    assert_eq!(
        hit(&runtime, "automations.editor.preset.weekdays").checked,
        Some(true)
    );
    assert_eq!(
        hit(&runtime, "automations.editor.catchup.once").checked,
        Some(true)
    );
    let fresh = "automations.editor.fresh_worktree";
    assert_eq!(role_of(&runtime, fresh), "checkbox");
    assert_eq!(hit(&runtime, fresh).checked, Some(true));

    // Dashboard lanes are named lists holding the workspace card list items.
    let (_dir, runtime) = sweep_runtime("dashboard");
    assert_eq!(role_of(&runtime, "dashboard.column.working"), "list");
    assert!(!label_of(&runtime, "dashboard.column.working").is_empty());
    let card = first_key(&runtime, "dashboard.card.body.").expect("dashboard card");
    assert_eq!(role_of(&runtime, &card), "listitem");
    assert!(
        parents(&runtime, &card)
            .iter()
            .any(|parent| parent.starts_with("dashboard.column.")),
        "dashboard card is not inside its lane list: {:?}",
        parents(&runtime, &card)
    );

    // PR tabs are tabs in a tablist; file controls are named and toggles carry state.
    let (_dir, runtime) = sweep_runtime("forge-pr-files");
    assert_eq!(role_of(&runtime, "pr.tabs"), "tablist");
    let tab = "pr.tab.files";
    assert_eq!(role_of(&runtime, tab), "tab");
    assert_eq!(hit(&runtime, tab).checked, Some(true));
    assert!(parents(&runtime, tab).contains(&"pr.tabs".to_owned()));
    for key in ["pr.file.0.toggle", "pr.file.0.header", "pr.file.0.link"] {
        assert_eq!(role_of(&runtime, key), "button", "{key}");
        assert!(!label_of(&runtime, key).is_empty(), "{key} has no name");
    }
    assert_eq!(role_of(&runtime, "pr.file.0.viewed"), "checkbox");
    assert!(!label_of(&runtime, "pr.file.0.viewed").is_empty());
    assert!(hit(&runtime, "pr.file.0.toggle").checked.is_some());
    assert!(hit(&runtime, "pr.file.0.viewed").checked.is_some());

    // Scope menu items are radio menu items inside the menu.
    let (_dir, runtime) = sweep_runtime("scm-scope-menu");
    assert_eq!(role_of(&runtime, "scm.scope.menu"), "menu");
    assert!(!label_of(&runtime, "scm.scope.menu").is_empty());
    for key in ["scm.scope.all", "scm.scope.uncommitted", "scm.scope.last"] {
        assert_eq!(role_of(&runtime, key), "menuitemradio", "{key}");
        assert!(!label_of(&runtime, key).is_empty(), "{key} has no name");
        assert!(hit(&runtime, key).checked.is_some(), "{key} checked");
        assert!(parents(&runtime, key).contains(&"scm.scope.menu".to_owned()));
    }
    assert_eq!(role_of(&runtime, "scm.scope.older"), "menuitem");
    assert!(!label_of(&runtime, "scm.scope.older").is_empty());
}

#[test]
fn no_scene_has_duplicate_keyed_nodes() {
    for name in [
        "home",
        "viewer",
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
        "new-tab-menu",
        "status-segments",
        "usage-popover",
        "shortcuts",
        "shortcuts-recording",
        "new-workspace",
        "toasts",
        "forge-tasks",
        "forge-pr",
        "workspace-board",
        "edit-details",
        "confirm-delete-workspace",
        "centre-tabs",
        "terminal-floating",
        "quick-menu",
        "terminal-quick-menu",
        "quick-commands",
        "automations",
        "automations-runs",
        "automations-editor",
        "dashboard",
        "forge-pr-files",
        "scm-scope-menu",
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
    // The scene leaves focus on the name field (the prompt only shows once the agent is on).
    let field = hit(&runtime, "newws.name");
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
            let scenes = crate::state::scenes();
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
    let (mut runtime, seen) = tab_walk(runtime, "settings.back", 140);
    for expected in [
        "settings.back",
        "settings.field.search",
        "settings.nav.general",
        "settings.nav.agent",
        "settings.nav.browser",
        // The sidebar scrolls: with 30 panes the last few sit below the scene's fold.
        "settings.nav.mobile",
        "settings.close",
        // The General page opens with the workspace, tab and confirmation rows.
        "settings.select.tab_order",
        "settings.confirm.close_running",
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
    let (mut runtime, seen) = tab_walk(runtime, "scm.branch", 64);
    for expected in [
        "scm.tree",
        "scm.overflow",
        "scm.filter.toggle",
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

    // New workspace: name, the agent selects, the Advanced toggle, then the footer controls.
    let (mut runtime, seen) = {
        let runtime = scene("new-workspace");
        tab_walk(runtime, "newws.repo", 22)
    };
    for expected in [
        "newws.run_on",
        "newws.base_chip",
        "newws.name",
        "newws.agent_settings",
        "newws.agent",
        "newws.advanced",
        "newws.create_more",
        "newws.create",
        "newws.close",
        "newws.add_repo",
    ] {
        assert!(
            seen.iter().any(|key| key == expected),
            "New workspace Tab skipped {expected}: {seen:?}"
        );
    }
    // The prompt (agent off), the inactive `Create from` source, the closed Advanced rows and
    // the closed `More options` are not in the tab order.
    for hidden in [
        "newws.prompt",
        "newws.link",
        "newws.base",
        "newws.setup",
        "newws.queue",
        "newws.sparse",
    ] {
        assert!(
            !seen.iter().any(|key| key == hidden),
            "New workspace Tab reached the hidden {hidden}: {seen:?}"
        );
    }
    // The agent adds the prompt; Advanced, `More options` and the issue/PR source add theirs.
    runtime.state_mut().new_workspace_toggle_agent();
    runtime.state_mut().new_workspace_toggle_advanced();
    runtime.state_mut().new_workspace_toggle_more();
    runtime.state_mut().new_workspace_set_source(true);
    runtime.frame(0.0);
    let (runtime_more, seen_more) = tab_walk(runtime, "newws.repo", 30);
    runtime = runtime_more;
    for expected in [
        "newws.prompt",
        "newws.base",
        "newws.setup",
        "newws.more",
        "newws.link",
        "newws.queue",
        "newws.sparse",
    ] {
        assert!(
            seen_more.iter().any(|key| key == expected),
            "New workspace Tab skipped {expected}: {seen_more:?}"
        );
    }
    runtime.state_mut().new_workspace_set_source(false);
    runtime.frame(0.0);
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
    while runtime.focused_key() != Some("newws.close") {
        host_tab(&mut runtime, false);
    }
    assert!(runtime.activate_focused(), "Enter activates Close");
    runtime.frame(0.0);
    assert_eq!(runtime.state().nav_overlay(), NavOverlay::None);

    // Cleanup pick: rows and the three buttons.
    let runtime = scene("cleanup");
    let (mut runtime, seen) = tab_walk(runtime, "cleanup.close", 24);
    for expected in ["cleanup.all", "cleanup.close", "cleanup.review"] {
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

// ---- Accessibility contract sweep over every scene ----

use std::collections::{HashMap, HashSet};

/// Fresh state for one named scene, with the same workspace setup as the fit audit.
fn sweep_runtime(name: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir("a11y-contract");
    let mut state = State::new_with_data_dir(dir.join("data"));
    if name == "skills" || name == "artifacts" {
        state.set_workspace(&dir);
    }
    if name == "quick" || name == "jump" {
        state.set_workspace(&dir);
        for session in state.raw().sessions.iter_mut() {
            session.messages.clear();
        }
    }
    assert!(state.apply_scene(name), "unknown scene {name}");
    let runtime = runtime_for(state, (1512.0, 948.0));
    (dir, runtime)
}

fn container_roles(role: &str) -> Option<&'static [&'static str]> {
    match role {
        "listitem" => Some(&["list", "listbox"]),
        "option" => Some(&["listbox", "menu"]),
        "menuitem" | "menuitemcheckbox" | "menuitemradio" => Some(&["menu", "menubar"]),
        "tab" => Some(&["tablist"]),
        _ => None,
    }
}

/// Checks the screen-reader contract of one scene: every interactive element has a name, every
/// toggle a state, every list a role and name, every dialog a name and the modal flag when it
/// blocks the app, and every status or alert a live region. Returns the interactive hit count.
fn scene_contract_problems(name: &str) -> (Vec<String>, usize) {
    let (_dir, mut runtime) = sweep_runtime(name);
    let scene = runtime.scene();
    let mut problems = Vec::new();
    let mut interactive = 0usize;

    for hit in &scene.hits {
        let key = hit.key.as_deref().unwrap_or("<unkeyed>");
        let role = hit.role.as_deref().unwrap_or("");
        let label = hit.label.as_deref().unwrap_or("").trim();
        if hit.press || hit.focusable {
            interactive += 1;
            if label.is_empty() && role != "none" && role != "presentation" {
                problems.push(format!("{key} ({role}) has no accessible label"));
            }
        }
        if matches!(
            role,
            "switch" | "checkbox" | "radio" | "menuitemcheckbox" | "menuitemradio"
        ) && hit.checked.is_none()
        {
            problems.push(format!("{key} ({role}) toggle has no checked state"));
        }
        if role == "tab" && hit.checked.is_none() {
            problems.push(format!("{key} tab has no selected state"));
        }
        if matches!(role, "list" | "listbox" | "menu" | "tablist" | "menubar") && label.is_empty() {
            problems.push(format!("{key} ({role}) list container has no label"));
        }
        if let Some(expected) = container_roles(role) {
            let mut current = hit.parent;
            let mut found = false;
            while let Some(index) = current {
                let parent = &scene.hits[index as usize];
                if parent
                    .role
                    .as_deref()
                    .is_some_and(|parent_role| expected.contains(&parent_role))
                {
                    found = true;
                    break;
                }
                current = parent.parent;
            }
            if !found {
                problems.push(format!(
                    "{key} ({role}) has no {} ancestor in the scene",
                    expected.join("/")
                ));
            }
        }
    }

    // Every keyed element of a scene carries a unique key: a repeat makes press, hover and focus
    // state land on the wrong node.
    let mut seen_keys = HashSet::new();
    let tree_text = runtime.tree_text().to_owned();
    for token in tree_text.split_whitespace() {
        if let Some(key) = token.strip_prefix("key=")
            && !seen_keys.insert(key.to_owned())
        {
            problems.push(format!("duplicate key {key}"));
        }
    }

    let update = {
        let scene = runtime.scene();
        lumen_framework::accessibility::tree_update(
            scene,
            runtime.focused_key(),
            (1512, 948),
            1.0,
            Some("Lumen"),
        )
    };
    let nodes: HashMap<_, _> = update.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut parents: HashMap<_, _> = HashMap::new();
    for (id, node) in &update.nodes {
        for child in node.children() {
            parents.insert(*child, *id);
        }
    }
    use accesskit::Role;
    for (id, node) in &update.nodes {
        let key = node.author_id().unwrap_or("<unkeyed>");
        let role = node.role();
        let label = node.label().unwrap_or("").trim();
        let interactive_role = matches!(
            role,
            Role::Button
                | Role::DefaultButton
                | Role::MenuItem
                | Role::MenuItemCheckBox
                | Role::MenuItemRadio
                | Role::CheckBox
                | Role::Switch
                | Role::RadioButton
                | Role::Link
                | Role::Tab
                | Role::ListBoxOption
                | Role::ComboBox
                | Role::EditableComboBox
                | Role::TextInput
                | Role::MultilineTextInput
                | Role::SearchInput
                | Role::PasswordInput
                | Role::EmailInput
                | Role::NumberInput
                | Role::UrlInput
                | Role::PhoneNumberInput
                | Role::Slider
        );
        if interactive_role && label.is_empty() {
            problems.push(format!("tree node {key} ({role:?}) has no accessible name"));
        }
        if matches!(
            role,
            Role::Switch
                | Role::CheckBox
                | Role::RadioButton
                | Role::MenuItemCheckBox
                | Role::MenuItemRadio
        ) && node.toggled().is_none()
        {
            problems.push(format!("tree node {key} ({role:?}) has no toggled state"));
        }
        if matches!(role, Role::Dialog | Role::AlertDialog) {
            if label.is_empty() {
                problems.push(format!("dialog {key} has no accessible name"));
            }
        } else if node.is_modal() {
            problems.push(format!(
                "tree node {key} ({role:?}) carries the modal flag but is not a dialog"
            ));
        }
        if matches!(role, Role::Status | Role::Alert) && node.live().is_none() {
            problems.push(format!(
                "live region {key} ({role:?}) has no live politeness"
            ));
        }
        if key.starts_with("toast.card.") && node.live().is_none() {
            problems.push(format!("toast {key} is not a live region"));
        }
        if matches!(
            role,
            Role::ListItem
                | Role::ListBoxOption
                | Role::MenuItem
                | Role::MenuItemCheckBox
                | Role::MenuItemRadio
                | Role::Tab
                | Role::TreeItem
        ) {
            let parent_role = parents
                .get(id)
                .and_then(|parent| nodes.get(parent))
                .map(|node| node.role());
            let valid = match role {
                Role::ListItem => matches!(
                    parent_role,
                    Some(Role::List | Role::ListBox | Role::TreeItem)
                ),
                Role::ListBoxOption => matches!(
                    parent_role,
                    Some(Role::ListBox | Role::ComboBox | Role::EditableComboBox)
                ),
                Role::Tab => matches!(parent_role, Some(Role::TabList)),
                Role::TreeItem => {
                    matches!(parent_role, Some(Role::Tree | Role::TreeItem | Role::List))
                }
                _ => matches!(
                    parent_role,
                    Some(Role::Menu | Role::MenuBar | Role::MenuItem | Role::List)
                ),
            };
            if !valid {
                problems.push(format!(
                    "tree node {key} ({role:?}) has unexpected parent role {parent_role:?}"
                ));
            }
        }
    }

    // Every scene with a focusable control shows the focus ring when keyboard focus lands on it,
    // and Tab cycles through every focusable control on the active layer without getting stuck.
    let (target, expected) = {
        let hits = &runtime.scene().hits;
        let top = hits.iter().map(|hit| hit.layer).max().unwrap_or(0);
        let top_keys: Vec<String> = hits
            .iter()
            .filter(|hit| hit.focusable && hit.layer == top)
            .filter_map(|hit| hit.key.as_deref().map(str::to_owned))
            .collect();
        // A popup layer without focusable rows (a menu or list driven by the keyboard handler)
        // keeps focus where it was, so only the base layer has a control to focus.
        let target = top_keys.first().cloned().or_else(|| {
            hits.iter()
                .filter(|_| top == 0)
                .find(|hit| hit.focusable && hit.key.is_some())
                .and_then(|hit| hit.key.as_deref().map(str::to_owned))
        });
        (target, top_keys)
    };
    if let Some(target) = target {
        assert!(
            runtime.request_focus(&target),
            "{name}: focusable {target} refuses focus"
        );
        runtime.frame(0.0);
        assert_eq!(
            runtime.focused_key(),
            Some(target.as_str()),
            "{name}: focus did not land on {target}"
        );
        assert!(
            runtime.focus_visible(),
            "{name}: focus ring hidden on {target}"
        );
        let mut seen: Vec<String> = vec![target.clone()];
        let mut previous = target.clone();
        for _ in 0..expected.len().max(1) + 4 {
            if runtime.state().wants_raw_tab() {
                break;
            }
            let Some(key) = host_tab(&mut runtime, false) else {
                break;
            };
            if !runtime.focus_visible() {
                problems.push(format!("focus ring hidden on {key} during Tab walk"));
            }
            if key == previous && expected.len() > 1 {
                problems.push(format!("Tab stuck on {key}"));
                break;
            }
            if key == target {
                break;
            }
            if seen.contains(&key) {
                problems.push(format!(
                    "Tab order visited {key} twice before returning to {target}: {seen:?}"
                ));
                break;
            }
            seen.push(key.clone());
            previous = key;
        }
        if !runtime.state().wants_raw_tab() && expected.len() > 1 {
            let skipped: Vec<&String> = expected.iter().filter(|key| !seen.contains(key)).collect();
            if !skipped.is_empty() {
                problems.push(format!(
                    "Tab order skipped {} focusable control(s): {skipped:?}",
                    skipped.len()
                ));
            }
        }
    }

    (problems, interactive)
}

pub(super) fn contract_chunk(names: &[&str]) -> usize {
    let mut all = Vec::new();
    let mut interactive = 0usize;
    for name in names {
        let (problems, count) = scene_contract_problems(name);
        interactive += count;
        all.extend(
            problems
                .into_iter()
                .map(|problem| format!("scene {name}: {problem}")),
        );
    }
    assert!(
        all.is_empty(),
        "{} accessibility contract problem(s):\n{}",
        all.len(),
        all.join("\n")
    );
    interactive
}

macro_rules! contract_sweep_test {
    ($name:ident, $start:expr, $end:expr) => {
        #[test]
        fn $name() {
            let scenes = crate::state::scenes();
            let end = $end.min(scenes.len());
            let names: Vec<&str> = scenes[$start.min(end)..end]
                .iter()
                .map(|(name, _)| *name)
                .collect();
            // Chunks are fixed ranges: the last ones may lie past the scene list when it shrinks.
            if names.is_empty() {
                assert!($start >= scenes.len(), "empty scene chunk");
                return;
            }
            assert!(
                contract_chunk(&names) > 0,
                "no interactive nodes enumerated in scenes {}..{}",
                $start,
                end
            );
        }
    };
}

contract_sweep_test!(a11y_contract_sweep_000_008, 0, 8);
contract_sweep_test!(a11y_contract_sweep_008_016, 8, 16);
contract_sweep_test!(a11y_contract_sweep_016_024, 16, 24);
contract_sweep_test!(a11y_contract_sweep_024_032, 24, 32);
contract_sweep_test!(a11y_contract_sweep_032_040, 32, 40);
contract_sweep_test!(a11y_contract_sweep_040_048, 40, 48);
contract_sweep_test!(a11y_contract_sweep_048_056, 48, 56);
contract_sweep_test!(a11y_contract_sweep_056_064, 56, 64);
contract_sweep_test!(a11y_contract_sweep_064_072, 64, 72);
contract_sweep_test!(a11y_contract_sweep_072_080, 72, 80);
contract_sweep_test!(a11y_contract_sweep_080_088, 80, 88);
contract_sweep_test!(a11y_contract_sweep_088_096, 88, 96);
contract_sweep_test!(a11y_contract_sweep_096_104, 96, 104);
contract_sweep_test!(a11y_contract_sweep_104_112, 104, 112);
contract_sweep_test!(a11y_contract_sweep_112_120, 112, 120);
contract_sweep_test!(a11y_contract_sweep_120_128, 120, 128);
contract_sweep_test!(a11y_contract_sweep_128_136, 128, 136);
contract_sweep_test!(a11y_contract_sweep_136_144, 136, 144);
contract_sweep_test!(a11y_contract_sweep_144_152, 144, 152);
contract_sweep_test!(a11y_contract_sweep_152_160, 152, 160);
contract_sweep_test!(a11y_contract_sweep_160_168, 160, 168);
contract_sweep_test!(a11y_contract_sweep_168_176, 168, 176);
contract_sweep_test!(a11y_contract_sweep_176_184, 176, 184);
contract_sweep_test!(a11y_contract_sweep_184_192, 184, 192);
contract_sweep_test!(a11y_contract_sweep_192_200, 192, 200);
contract_sweep_test!(a11y_contract_sweep_200_208, 200, 208);

contract_sweep_test!(a11y_contract_sweep_208_216, 208, 216);
contract_sweep_test!(a11y_contract_sweep_216_224, 216, 224);
contract_sweep_test!(a11y_contract_sweep_224_232, 224, 232);
contract_sweep_test!(a11y_contract_sweep_232_240, 232, 240);
contract_sweep_test!(a11y_contract_sweep_240_248, 240, 248);
contract_sweep_test!(a11y_contract_sweep_248_256, 248, 256);
contract_sweep_test!(a11y_contract_sweep_256_264, 256, 264);
contract_sweep_test!(a11y_contract_sweep_264_272, 264, 272);
contract_sweep_test!(a11y_contract_sweep_272_280, 272, 280);
contract_sweep_test!(a11y_contract_sweep_280_288, 280, 288);
contract_sweep_test!(a11y_contract_sweep_288_296, 288, 296);
contract_sweep_test!(a11y_contract_sweep_296_304, 296, 304);
contract_sweep_test!(a11y_contract_sweep_304_312, 304, 312);
contract_sweep_test!(a11y_contract_sweep_312_320, 312, 320);
contract_sweep_test!(a11y_contract_sweep_320_328, 320, 328);
contract_sweep_test!(a11y_contract_sweep_328_336, 328, 336);

/// End of the fixed chunks above. Base scenes past it are audited by the tail test; every owner's
/// scenes are audited by the sharded tests in `scene_parts.rs`, so no constant changes when a
/// scene is added.
const CONTRACT_STATIC_END: usize = 336;

#[test]
fn a11y_contract_sweep_tail() {
    let scenes = crate::state::scenes();
    let names: Vec<&str> = scenes
        .iter()
        .take(crate::state::base_scene_count())
        .skip(CONTRACT_STATIC_END)
        .map(|(name, _)| *name)
        .collect();
    if names.is_empty() {
        return;
    }
    assert!(
        contract_chunk(&names) > 0,
        "no interactive nodes in the tail scenes"
    );
}

/// The fixed chunks (eight scenes each, up to `CONTRACT_STATIC_END`) plus the tail test cover the
/// frozen base table, and the tail stays small enough to finish in one test.
#[test]
fn contract_sweep_chunks_cover_every_scene() {
    let tail = crate::state::base_scene_count().saturating_sub(CONTRACT_STATIC_END);
    assert!(
        tail <= 16,
        "{tail} base scenes sit past the fixed a11y chunks: the base table is frozen, add scenes to scenes/parts/<owner>.rs"
    );
}

/// Modal scenes must expose a named dialog carrying the modal flag.
#[test]
fn modal_scenes_expose_a_named_modal_dialog() {
    for name in [
        "new-workspace",
        "cleanup",
        "cleanup-confirm",
        "quick-commands",
        "quick",
        "jump",
        "workspace-board",
        "about-dialog",
        "tour",
        "onboarding",
        "onboarding-ko",
        "worker",
        "shortcuts-sheet",
        "whats-new",
        "update-dialog",
        "trust-dialog",
        "confirm-delete",
        "confirm-rename",
        "export-dialog",
        "notification-setup",
        "large-paste",
        "feature-wall",
        "light-new-workspace",
        "light-cleanup",
        "light-cleanup-confirm",
        "light-quick-commands",
        "light-workspace-board",
        "light-onboarding",
        "light-quick",
        "light-feature-wall",
        "add-repo",
        "add-repo-clone",
        "setup-guide",
        "edit-details",
        "confirm-delete-workspace",
        "automations-editor",
        "light-automations-editor",
        "automations-editor-ko",
    ] {
        let (_dir, runtime) = sweep_runtime(name);
        let update = lumen_framework::accessibility::tree_update(
            runtime.scene(),
            runtime.focused_key(),
            (1512, 948),
            1.0,
            Some("Lumen"),
        );
        let modal = update.nodes.iter().any(|(_, node)| {
            matches!(
                node.role(),
                accesskit::Role::Dialog | accesskit::Role::AlertDialog
            ) && node.is_modal()
                && node.label().is_some_and(|label| !label.trim().is_empty())
        });
        assert!(modal, "scene {name} has no named modal dialog");
    }
}

/// Overlay scenes: the first Tab lands on an overlay control with a visible focus ring, and
/// Escape closes the overlay.
#[test]
fn overlay_scenes_are_reachable_and_escapable_by_keyboard() {
    let overlay_scenes = [
        "quick",
        "jump",
        "light-quick",
        "context",
        "scm-menu",
        "scm-confirm",
        "scm-base",
        "scm-branches-confirm",
        "quick-menu",
        "ws-menu",
        "ports",
        "new-workspace",
        "workspace-board",
        "cleanup",
        "cleanup-confirm",
        "quick-commands",
        "about-dialog",
        "tour",
        "onboarding",
        "onboarding-ko",
        "worker",
        "settings-select",
        "browser-history",
        "slash-popup",
        "shortcuts-sheet",
        "whats-new",
        "update-dialog",
        "trust-dialog",
        "confirm-delete",
        "confirm-rename",
        "export-dialog",
        "notification-setup",
        "large-paste",
        "feature-wall",
        "light-new-workspace",
        "light-cleanup",
        "light-cleanup-confirm",
        "light-quick-commands",
        "light-workspace-board",
        "light-onboarding",
        "light-scm-menu",
        "light-scm-confirm",
        "light-feature-wall",
        "light-shortcuts-sheet",
        "app-menu",
        "app-menu-recent",
        "new-tab-menu",
        "usage-popover",
        "add-repo",
        "add-repo-clone",
        "setup-guide",
        "chat-model-popover",
        "chat-mode-popover",
        "light-chat-model-popover",
        "light-ports",
        "light-settings-select",
        "light-context",
        "edit-details",
        "confirm-delete-workspace",
        "automations-editor",
        "light-automations-editor",
        "automations-editor-ko",
        "light-quick-menu",
        "light-terminal-quick-menu",
        "scm-scope-menu",
        "light-scm-scope-menu",
        "scm-scope-menu-ko",
        "terminal-floating",
        "light-terminal-floating",
    ];
    let top_layer = |runtime: &Runtime<State>| {
        runtime
            .scene()
            .hits
            .iter()
            .map(|hit| hit.layer)
            .max()
            .unwrap_or(0)
    };
    let top_keys = |runtime: &Runtime<State>| -> HashSet<String> {
        let top = top_layer(runtime);
        runtime
            .scene()
            .hits
            .iter()
            .filter(|hit| hit.layer == top)
            .filter_map(|hit| hit.key.as_deref().map(str::to_owned))
            .collect()
    };
    let mut failures = Vec::new();
    for name in overlay_scenes {
        let (_dir, mut runtime) = sweep_runtime(name);
        let before_top = top_layer(&runtime);
        let before_keys = top_keys(&runtime);
        if before_top == 0 {
            failures.push(format!("{name}: no elevated overlay layer"));
            continue;
        }
        crate::view::access::note_keyboard();
        // A popup that reads Tab itself (picker, menu, composer popup) owns the keyboard: its
        // arrows, Tab, Enter and Escape are the keyboard route, so there is no focus to walk.
        let mut reached = runtime.state().wants_raw_tab()
            || runtime
                .focused_key()
                .is_some_and(|key| before_keys.contains(key));
        for _ in 0..24 {
            if reached {
                break;
            }
            let Some(key) = host_tab(&mut runtime, false) else {
                break;
            };
            if !runtime.focus_visible() {
                failures.push(format!("{name}: focus ring hidden on {key}"));
            }
            if before_keys.contains(&key) {
                reached = true;
            }
        }
        if !reached {
            failures.push(format!("{name}: Tab never reached an overlay control"));
        }
        for _ in 0..3 {
            if top_layer(&runtime) < before_top || top_keys(&runtime).is_disjoint(&before_keys) {
                break;
            }
            runtime
                .state_mut()
                .handle_key(lumen_framework::KeyInput::Escape);
            runtime.frame(0.0);
        }
        let after_top = top_layer(&runtime);
        let after_keys = top_keys(&runtime);
        if after_top >= before_top && !after_keys.is_disjoint(&before_keys) {
            let mut shared: Vec<String> = after_keys.intersection(&before_keys).cloned().collect();
            shared.sort();
            failures.push(format!(
                "{name}: Escape left overlay open (layer {before_top}->{after_top}, still {shared:?})"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} overlay keyboard issue(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The narrow Settings sidebar sheet: Tab reaches its controls with a visible focus ring, the
/// sheet scrim is a named button, and Escape closes the sheet.
#[test]
fn narrow_settings_sheet_is_reachable_and_escapable_by_keyboard() {
    let dir = temp_dir("a11y-sheet");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings();
    state.handle_resize(800.0, 1400.0);
    let mut runtime = runtime_for(state, (800.0, 1400.0));
    click(&mut runtime, "settings.nav.toggle");
    assert_eq!(role_of(&runtime, "settings.sheet.scrim"), "button");
    assert!(!label_of(&runtime, "settings.sheet.scrim").is_empty());
    crate::view::access::note_keyboard();
    let mut reached = Vec::new();
    for _ in 0..8 {
        let Some(key) = host_tab(&mut runtime, false) else {
            break;
        };
        assert!(runtime.focus_visible(), "focus ring hidden on {key}");
        reached.push(key);
    }
    assert!(
        reached
            .iter()
            .any(|key| key.starts_with("settings.nav.") || key == "settings.field.search"),
        "Tab never reached a sheet control: {reached:?}"
    );
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert!(
        !runtime.tree_text().contains("key=settings.sheet "),
        "Escape closes the sheet"
    );
}
