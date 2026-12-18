//! One AccessKit node per scene hit target.

use accesskit::{Action, Node, NodeId, Rect, Role, TextPosition, TextSelection, Toggled};
use lumen_ui::{HitTarget, Live, Scene};

use super::roles::{humanize_key, map_role, splitter_orientation};
use super::text::{character_index, character_lengths, word_starts};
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

fn is_text_input(role: Role) -> bool {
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

/// The node of one visible hit target, without its children.
pub(super) fn hit_node(hit: &HitTarget, key: &str, scale: f32, scene: &Scene) -> Node {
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
    let mut node = Node::new(role);
    let label = match hit.label.as_deref().filter(|value| !value.is_empty()) {
        Some(label) => label.to_owned(),
        // An accessibility group is often unnamed; do not invent a name from a synthetic key.
        None if hit.access_tree => String::new(),
        None => humanize_key(key),
    };
    if !label.is_empty() {
        node.set_label(label);
    }
    node.set_author_id(key);
    node.set_bounds(scaled(hit.rect, scale));
    if hit.press {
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
        if matches!(role, Role::Tab | Role::ListBoxOption) {
            node.set_selected(checked);
        } else {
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
        apply_access(&mut node, role, access);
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
fn apply_access(node: &mut Node, role: Role, access: &lumen_ui::AccessInfo) {
    if let Some(value) = &access.value {
        node.set_value(value.as_str());
    }
    if is_text_input(role) && !access.read_only {
        for action in [
            Action::SetValue,
            Action::SetTextSelection,
            Action::ReplaceSelectedText,
        ] {
            node.add_action(action);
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
}

/// For a text input with a value: the text-run child that carries characters
/// and the selection. Pushes the run and returns its id.
pub(super) fn push_text_run(
    tree: &mut AccessTree,
    hit: &HitTarget,
    key: &str,
    scale: f32,
    node: &mut Node,
    out: &mut Vec<Built>,
) -> Option<NodeId> {
    let access = hit.access.as_deref()?;
    let value = access.value.as_deref()?;
    if !is_text_input(node.role()) {
        return None;
    }
    let id = tree.id_for_run(key);
    let mut run = Node::new(Role::TextRun);
    run.set_bounds(scaled(hit.rect, scale));
    run.set_value(value);
    run.set_character_lengths(character_lengths(value));
    if let Some(starts) = word_starts(value) {
        run.set_word_starts(starts);
    }
    if let Some((anchor, focus)) = access.selection {
        let at = |offset: usize| TextPosition {
            node: id,
            character_index: character_index(value, offset),
        };
        node.set_text_selection(TextSelection {
            anchor: at(anchor),
            focus: at(focus),
        });
    }
    out.push(Built {
        id,
        node: run,
        own: Vec::new(),
    });
    Some(id)
}
