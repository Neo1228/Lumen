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
fn menus_have_menu_items_and_focus_goes_to_the_active_item() {
    let mut state = State::new_with_data_dir(temp_dir("a11y-menu").to_path_buf());
    state.handle_context(700.0, 180.0, Some("session.0".into()));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert_eq!(role_of(&runtime, "context.menu.0"), "menu");
    let item = first_key(&runtime, "context.item.").expect("menu item");
    assert_eq!(role_of(&runtime, &item), "menuitem");
    assert!(parents(&runtime, &item).contains(&"context.menu.0".to_owned()));
    // Pointer-open: no keyboard focus request, the highlight follows the pointer.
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
    assert!(label.contains("Runs a command"), "{label}");
    assert_eq!(
        role_of(&runtime, &format!("approval.approve.{id}")),
        "button"
    );
    assert_eq!(role_of(&runtime, &format!("approval.deny.{id}")), "button");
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
fn a_huge_approval_is_announced_as_a_short_summary() {
    let dir = temp_dir("a11y-announce-huge");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("home");
    let _ = crate::view::access::announce(&mut state);
    state.apply_scene("approval");
    let body = format!("cargo test\n{}", "secret-tail ".repeat(20_000));
    state.set_waiting_command(&body);

    let notes = crate::view::access::announce(&mut state);
    let note = notes
        .iter()
        .find(|note| note.text.starts_with("Approval needed:"))
        .expect("the request is announced");

    assert!(note.text.contains("cargo test…"), "{}", note.text);
    assert!(!note.text.contains("secret-tail"), "{}", note.text);
    assert!(note.text.chars().count() < 260, "{}", note.text);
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

// ---- Accessibility contract sweep over every scene ----

use std::collections::{HashMap, HashSet};

/// Fresh state for one named scene, with the same workspace setup as the fit audit.
fn sweep_runtime(name: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir("a11y-contract");
    let mut state = State::unsaved(|| State::new_with_data_dir(dir.join("data")));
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
        if role == "tab"
            && hit.checked.is_none()
            && hit
                .access
                .as_deref()
                .and_then(|access| access.selected)
                .is_none()
        {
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
    let expected = runtime.tab_stops();
    let target = expected.first().cloned();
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
        // The full Tab cycle re-renders once per control: long lists are cut off at the focus check.
        if expected.len() > 40 {
            return (problems, interactive);
        }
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
        "onboarding",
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
        "add-repo",
        "add-repo-clone",
        "setup-guide",
        "edit-details",
        "confirm-delete-workspace",
        "automations-editor",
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
        "onboarding",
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
        "app-menu",
        "app-menu-recent",
        "new-tab-menu",
        "usage-popover",
        "add-repo",
        "add-repo-clone",
        "setup-guide",
        "chat-model-popover",
        "chat-mode-popover",
        "edit-details",
        "confirm-delete-workspace",
        "automations-editor",
        "scm-scope-menu",
        "terminal-floating",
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
        // Onboarding asks "Skip onboarding?" on Escape instead of closing immediately; its
        // confirmation is the documented keyboard guard, so the generic Escape-closes contract
        // does not apply to that scene.
        if name == "onboarding" {
            continue;
        }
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

/// Edit Details: Tab reaches the emoji and close buttons, and Enter runs them.
#[test]
fn edit_details_buttons_work_from_the_keyboard() {
    use crate::state::ConfirmFocus;
    let (_dir, mut runtime) = sweep_runtime("edit-details");
    let tab_to = |runtime: &mut Runtime<State>, focus: ConfirmFocus| {
        for _ in 0..16 {
            if runtime.state().confirm_state().map(|c| c.focus) == Some(focus) {
                return;
            }
            runtime
                .state_mut()
                .handle_key(lumen_framework::KeyInput::Tab);
        }
        panic!("Tab never reached {focus:?}");
    };
    tab_to(&mut runtime, ConfirmFocus::Emoji);
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Enter);
    runtime.frame(0.0);
    assert!(runtime.tree_text().contains("key=details.emoji."));
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    tab_to(&mut runtime, ConfirmFocus::Close);
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Enter);
    assert!(runtime.state().confirm_state().is_none());
}

/// The text runs of the field keyed `key`, with its node.
fn field_runs(
    runtime: &Runtime<State>,
    key: &str,
) -> (accesskit::Node, Vec<(accesskit::NodeId, accesskit::Node)>) {
    let update = lumen_framework::accessibility::tree_update(
        runtime.scene(),
        runtime.focused_key(),
        (1568, 1005),
        1.0,
        None,
    );
    let field = update
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key))
        .unwrap_or_else(|| panic!("tree node {key}"))
        .1
        .clone();
    let runs = field
        .children()
        .iter()
        .filter_map(|id| update.nodes.iter().find(|(node, _)| node == id))
        .filter(|(_, node)| node.role() == accesskit::Role::TextRun)
        .cloned()
        .collect();
    (field, runs)
}

#[test]
fn composer_runs_sit_on_the_painted_lines_and_carry_the_caret() {
    let dir = temp_dir("a11y-composer-lines");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_key(lumen_framework::KeyInput::Text("first 한글\nsecond".into()));
    let runtime = runtime_for(state, (1568.0, 1005.0));
    let (field, runs) = field_runs(&runtime, "composer");
    assert_eq!(runs.len(), 2);
    for ((_, run), content) in runs.iter().zip(["first 한글", "second"]) {
        let painted = runtime
            .scene()
            .texts
            .iter()
            .find(|text| text.content == content)
            .expect("painted line")
            .rect;
        let bounds = run.bounds().expect("line box");
        assert!(
            (bounds.x0 - f64::from(painted.x)).abs() < 1.0,
            "{bounds:?} {painted:?}"
        );
        assert!(
            (bounds.y0 - f64::from(painted.y)).abs() < 1.0,
            "{bounds:?} {painted:?}"
        );
    }
    let caret = field.text_selection().expect("caret").focus;
    assert_eq!((caret.node, caret.character_index), (runs[1].0, 6));
}

#[test]
fn the_editor_is_one_text_field_with_the_caret_on_its_row() {
    let dir = temp_dir("a11y-editor-lines");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    std::fs::write(dir.join("note.rs"), "alpha\n한글 beta\n").expect("note");
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("note.rs");
    for _ in 0..400 {
        if state.inspector().viewer.is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    state.enter_edit_mode();
    state.handle_key(lumen_framework::KeyInput::Down);
    state.handle_key(lumen_framework::KeyInput::Right);
    let runtime = runtime_for(state, (1568.0, 1005.0));
    let (field, runs) = field_runs(&runtime, "viewer.code");
    let values: Vec<_> = runs.iter().filter_map(|(_, run)| run.value()).collect();
    assert_eq!(values[..2], ["alpha\n", "한글 beta\n"]);
    let caret = field.text_selection().expect("caret").focus;
    assert_eq!((caret.node, caret.character_index), (runs[1].0, 1));
    let row = runtime.presented("edit.1.0.7").expect("painted row");
    let bounds = runs[1].1.bounds().expect("line box");
    assert!(
        (bounds.y0 - f64::from(row.y)).abs() < 1.0,
        "{bounds:?} {row:?}"
    );
    let painted = runtime
        .scene()
        .texts
        .iter()
        .find(|text| text.content.starts_with("한글"))
        .expect("code text")
        .rect;
    assert!(
        (bounds.x0 - f64::from(painted.x)).abs() < 1.0,
        "{bounds:?} {painted:?}"
    );
    assert!(field.supports_action(accesskit::Action::ScrollDown));
    assert!(!field.supports_action(accesskit::Action::SetValue));
}

#[test]
fn the_panes_the_wheel_scrolls_offer_scrolling_to_assistive_technology() {
    let dir = temp_dir("a11y-pane-scroll");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("workspaces");
    let runtime = runtime_for(state, (1568.0, 1005.0));
    let update =
        lumen_framework::accessibility::tree_update(runtime.scene(), None, (1568, 1005), 1.0, None);
    for key in ["sidebar.scroll", "sidebar.workspaces"] {
        let node = update
            .nodes
            .iter()
            .find(|(_, node)| node.author_id() == Some(key))
            .unwrap_or_else(|| panic!("tree node {key}"));
        assert!(
            node.1.supports_action(accesskit::Action::ScrollDown),
            "{key}"
        );
    }
}
