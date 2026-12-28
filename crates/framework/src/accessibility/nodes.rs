//! One AccessKit node per scene hit target.

use accesskit::{Action, Node, NodeId, Rect, Role, TextPosition, TextSelection, Toggled};
use lumen_ui::{HitTarget, Live, Scene};
use unicode_segmentation::UnicodeSegmentation;

use super::roles::{humanize_key, map_role, splitter_orientation};
use super::text::{character_lengths, run_position, split_runs, word_starts};
use super::tree::{AccessTree, Built};

/// A parent role a child needs but the markup may not provide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Container {
    ListBox,
    Menu,
    TabList,
    List,
}

impl Container {
    pub(super) fn role(self) -> Role {
        match self {
            Self::ListBox => Role::ListBox,
            Self::Menu => Role::Menu,
            Self::TabList => Role::TabList,
            Self::List => Role::List,
        }
    }

    /// Whether `parent` already is (or stands in for) this container.
    pub(super) fn accepts(self, parent: Role) -> bool {
        match self {
            Self::ListBox => matches!(
                parent,
                Role::ListBox | Role::ComboBox | Role::EditableComboBox
            ),
            Self::Menu => matches!(
                parent,
                Role::Menu | Role::MenuBar | Role::MenuItem | Role::MenuListPopup
            ),
            Self::TabList => parent == Role::TabList,
            Self::List => matches!(parent, Role::List | Role::ListBox),
        }
    }
}

/// The container a child of `role` must sit in.
pub(super) fn container_for(role: Role) -> Option<Container> {
    match role {
        Role::ListBoxOption => Some(Container::ListBox),
        Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio => Some(Container::Menu),
        Role::Tab => Some(Container::TabList),
        Role::ListItem => Some(Container::List),
        _ => None,
    }
}

/// Whether a hit target is a control that already has a name or a value of its own: the text it
/// paints is part of that name, so static text inside it is not exposed again.
pub(super) fn needs_own_name(hit: &HitTarget) -> bool {
    let access = hit.access.as_deref();
    hit.press
        || hit.focusable
        || is_text_input(map_role(hit.role.as_deref(), hit.press))
        || access.is_some_and(|a| a.value.is_some() || a.numeric.is_some())
}

pub(super) fn is_text_input(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::MultilineTextInput
            | Role::SearchInput
            | Role::PasswordInput
            | Role::EmailInput
            | Role::NumberInput
            | Role::UrlInput
            | Role::PhoneNumberInput
    )
}

fn scaled(rect: lumen_ui::Rect, scale: f32) -> Rect {
    let scale = f64::from(scale);
    Rect {
        x0: f64::from(rect.x) * scale,
        y0: f64::from(rect.y) * scale,
        x1: f64::from(rect.x + rect.w) * scale,
        y1: f64::from(rect.y + rect.h) * scale,
    }
}

/// The node of one visible hit target, without its children. `owns_field` is whether the runtime
/// itself edits this element's text (a framework text input), which decides if the editing
/// actions are offered.
pub(super) fn hit_node(
    hit: &HitTarget,
    key: &str,
    scale: f32,
    scene: &Scene,
    owns_field: bool,
) -> Node {
    let access = hit.access.as_deref();
    let region = scene
        .scrolls
        .iter()
        .rev()
        .find(|region| region.key.as_deref() == Some(key));
    let mut role = map_role(hit.role.as_deref(), hit.press);
    if region.is_some() && hit.role.is_none() {
        role = Role::ScrollView;
    }
    if role == Role::TextInput && access.is_some_and(|a| a.multiline) {
        role = Role::MultilineTextInput;
    }
    // A full-window scrim only dismisses by pointer; Esc is the assistive route, so it stays
    // out of the accessible name/action surface.
    let scrim = key.ends_with(".scrim");
    if scrim {
        role = Role::GenericContainer;
    }
    let mut node = Node::new(role);
    let label = match hit
        .label
        .as_deref()
        .filter(|value| !scrim && !value.is_empty())
    {
        Some(label) => label.to_owned(),
        // An accessibility group is often unnamed; do not invent a name from a synthetic key.
        None if hit.access_tree || scrim => String::new(),
        None => humanize_key(key),
    };
    if !label.is_empty() {
        node.set_label(label);
    }
    node.set_author_id(key);
    node.set_bounds(scaled(hit.rect, scale));
    if hit.press && !scrim {
        node.add_action(Action::Click);
        if matches!(role, Role::ComboBox | Role::EditableComboBox) {
            node.add_action(Action::Expand);
            node.add_action(Action::Collapse);
        }
    }
    if role == Role::Splitter
        && let Some(orientation) = splitter_orientation(hit.role.as_deref(), key)
    {
        node.set_orientation(orientation);
    }
    if hit.focusable {
        node.add_action(Action::Focus);
        node.add_action(Action::Blur);
    }
    if let Some(checked) = hit.checked {
        // A button that also reports a disclosure, current or selected state is not a toggle.
        let stated =
            access.is_some_and(|a| a.expanded.is_some() || a.current || a.selected.is_some());
        if matches!(role, Role::Tab | Role::ListBoxOption | Role::ListItem) {
            node.set_selected(checked);
        } else if !stated {
            node.set_toggled(Toggled::from(checked));
        }
    }
    if let Some(region) = region {
        let factor = f64::from(scale);
        node.set_scroll_x(f64::from(region.offset_x) * factor);
        node.set_scroll_x_min(0.0);
        node.set_scroll_x_max(f64::from(region.max_offset_x) * factor);
        for action in [
            Action::ScrollLeft,
            Action::ScrollRight,
            Action::SetScrollOffset,
        ] {
            node.add_action(action);
        }
    }
    if let Some(access) = access {
        apply_access(&mut node, role, access, owns_field);
        if access.paged_scroll {
            node.add_action(Action::ScrollUp);
            node.add_action(Action::ScrollDown);
        }
    }
    match role {
        Role::Status if access.is_none_or(|a| a.live.is_none()) => {
            node.set_live(accesskit::Live::Polite);
        }
        Role::Alert if access.is_none_or(|a| a.live.is_none()) => {
            node.set_live(accesskit::Live::Assertive);
        }
        _ => {}
    }
    node
}

/// Value, range, live-region and state facts an element reports.
///
/// A text value the runtime does not edit itself (the app owns it) cannot report an exact
/// `SetTextSelection`, so that one action is offered for runtime fields only.
fn apply_access(node: &mut Node, role: Role, access: &lumen_ui::AccessInfo, owns_field: bool) {
    if let Some(value) = &access.value {
        if role == Role::PasswordInput {
            node.set_value(mask(value));
        } else {
            node.set_value(value.as_str());
        }
    }
    if is_text_input(role) && !access.read_only {
        // Every editable field takes a value and replacement text (the host types them in for
        // fields the app owns); only fields the runtime edits can place the selection exactly.
        node.add_action(Action::SetValue);
        node.add_action(Action::ReplaceSelectedText);
        if owns_field {
            node.add_action(Action::SetTextSelection);
        }
    }
    if access.read_only {
        node.set_read_only();
    }
    if let Some(number) = access.numeric {
        node.set_numeric_value(number.value);
        node.set_min_numeric_value(number.min);
        node.set_max_numeric_value(number.max);
        node.set_numeric_value_step(number.step);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
    }
    if let Some(live) = access.live {
        node.set_live(match live {
            Live::Polite => accesskit::Live::Polite,
            Live::Assertive => accesskit::Live::Assertive,
        });
        node.set_live_atomic();
    }
    if let Some(description) = &access.description {
        node.set_description(description.as_str());
    }
    if let Some(expanded) = access.expanded {
        node.set_expanded(expanded);
    }
    if let Some(level) = access.heading_level
        && role == Role::Heading
    {
        node.set_level(usize::from(level));
    }
    if access.disabled {
        node.set_disabled();
    }
    if let Some(selected) = access.selected {
        node.set_selected(selected);
    }
    if let Some(pressed) = access.pressed {
        // AccessKit exposes `aria-pressed` as the toggle state (Toggled).
        node.set_toggled(Toggled::from(pressed));
    }
    if access.current {
        node.set_aria_current(accesskit::AriaCurrent::True);
    }
    match access.popup {
        Some("menu") => node.set_has_popup(accesskit::HasPopup::Menu),
        Some("listbox") => node.set_has_popup(accesskit::HasPopup::Listbox),
        Some("dialog") => node.set_has_popup(accesskit::HasPopup::Dialog),
        _ => {}
    }
    if access.invalid {
        node.set_invalid(accesskit::Invalid::True);
    }
    if access.required {
        node.set_required();
    }
    if access.modal && matches!(role, Role::Dialog | Role::AlertDialog) {
        node.set_modal();
    }
}

/// The text of a password field as an assistive technology sees it: one bullet per character.
fn mask(value: &str) -> String {
    "\u{2022}".repeat(value.graphemes(true).count())
}

/// For a text input with a value: the text-run children that carry characters and the selection
/// (one run per line, long lines cut into several), pushed to `out`. Returns their ids.
pub(super) fn push_text_runs(
    tree: &mut AccessTree,
    hit: &HitTarget,
    key: &str,
    scale: f32,
    node: &mut Node,
    out: &mut Vec<Built>,
) -> Vec<NodeId> {
    let Some(access) = hit.access.as_deref() else {
        return Vec::new();
    };
    let Some(value) = access.value.as_deref() else {
        return Vec::new();
    };
    if !is_text_input(node.role()) {
        return Vec::new();
    }
    let password = node.role() == Role::PasswordInput;
    let ranges = split_runs(value);
    let ids: Vec<NodeId> = (0..ranges.len()).map(|i| tree.id_for_run(key, i)).collect();
    let whole = scaled(hit.rect, scale);
    let count = ranges.len() as f64;
    let band = (whole.y1 - whole.y0) / count;
    for (index, range) in ranges.iter().enumerate() {
        let text = &value[range.clone()];
        let shown;
        let text = if password {
            shown = mask(text);
            shown.as_str()
        } else {
            text
        };
        let mut run = Node::new(Role::TextRun);
        // One band of the field per run: the exact line boxes belong to the layout, which does
        // not report them; the band keeps the run inside the field and in line order.
        run.set_bounds(Rect {
            x0: whole.x0,
            y0: whole.y0 + band * index as f64,
            x1: whole.x1,
            y1: whole.y0 + band * (index + 1) as f64,
        });
        run.set_value(text);
        run.set_character_lengths(character_lengths(text));
        if let Some(starts) = word_starts(text) {
            run.set_word_starts(starts);
        }
        out.push(Built {
            id: ids[index],
            node: run,
            own: Vec::new(),
        });
    }
    if let Some((anchor, focus)) = access.selection {
        let at = |offset: usize| {
            let (run, character_index) = run_position(value, &ranges, offset);
            TextPosition {
                node: ids[run],
                character_index,
            }
        };
        node.set_text_selection(TextSelection {
            anchor: at(anchor),
            focus: at(focus),
        });
    }
    ids
}
