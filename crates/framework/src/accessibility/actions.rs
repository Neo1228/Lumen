//! Assistive-technology actions applied to the runtime.

use accesskit::{Action, ActionData, ActionRequest, TreeId};
use lumen_ui::{Runtime, SCROLL_LINE_PX};

use super::nodes::is_text_input;
use super::roles::map_role;
use super::text::{run_offset, split_runs};
use super::tree::AccessTree;

/// Carry out one AccessKit action. `true` when something handled it (the host
/// then redraws and runs focus callbacks).
pub(crate) fn apply_action<S: 'static>(
    runtime: &mut Runtime<S>,
    tree: &AccessTree,
    request: &ActionRequest,
) -> bool {
    if request.target_tree != TreeId::ROOT {
        return false;
    }
    let Some(key) = tree.key_of(request.target_node).map(str::to_owned) else {
        return false;
    };
    let key = key.as_str();
    let scale = runtime.env().scale.max(f32::MIN_POSITIVE);
    match (&request.action, &request.data) {
        (Action::Click | Action::Expand | Action::Collapse, _) => {
            runtime.activate_key(key) || runtime.focus_key_by_key(key)
        }
        (Action::Focus, _) => runtime.focus_key_by_key(key),
        (Action::Blur, _) if runtime.focused_key() == Some(key) => {
            runtime.clear_focus();
            true
        }
        (Action::Increment, _) => runtime.adjust_key(key, 1),
        (Action::Decrement, _) => runtime.adjust_key(key, -1),
        (Action::ScrollLeft, _) => runtime.scroll_by_x(key, -SCROLL_LINE_PX),
        (Action::ScrollRight, _) => runtime.scroll_by_x(key, SCROLL_LINE_PX),
        (Action::SetScrollOffset, Some(ActionData::SetScrollOffset(point))) => {
            runtime.set_scroll_x(key, point.x as f32 / scale)
        }
        (Action::SetValue, Some(ActionData::Value(value))) => runtime.access_set_value(key, value),
        (Action::ReplaceSelectedText, Some(ActionData::Value(value))) => {
            runtime.focus_key_by_key(key)
                && runtime.input_key(&lumen_input::KeyInput::Text(value.to_string()))
        }
        (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
            let Some(text) = runtime.text_value(key).map(str::to_owned) else {
                return false;
            };
            let runs = split_runs(&text);
            let at = |position: &accesskit::TextPosition| {
                // A position names a run; a position on the input itself counts as run 0.
                let run = tree.run_of(position.node).map_or(0, |(_, run)| run);
                run_offset(&text, &runs, run, position.character_index)
            };
            runtime.access_set_selection(key, at(&selection.anchor), at(&selection.focus))
        }
        _ => false,
    }
}

/// A scroll request on an element the app's wheel handler scrolls: the key,
/// the point to scroll at (its centre) and the wheel delta of one page
/// (positive scrolls towards the start, as a wheel does).
pub(crate) fn wheel_step<S: 'static>(
    runtime: &Runtime<S>,
    tree: &AccessTree,
    request: &ActionRequest,
) -> Option<(String, (f32, f32), f32)> {
    const PAGE_FRACTION: f32 = 0.875;
    let direction = match request.action {
        Action::ScrollUp => 1.0,
        Action::ScrollDown => -1.0,
        _ => return None,
    };
    if request.target_tree != TreeId::ROOT {
        return None;
    }
    let key = tree.key_of(request.target_node)?;
    let hit = runtime
        .scene()
        .hits
        .iter()
        .rev()
        .find(|hit| hit.key.as_deref() == Some(key))?;
    if !hit
        .access
        .as_deref()
        .is_some_and(|access| access.wheel_scroll)
    {
        return None;
    }
    let rect = hit.rect;
    Some((
        key.to_owned(),
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
        direction * rect.h * PAGE_FRACTION,
    ))
}

/// Edit a text field the app owns (the runtime has no state for it) the way a user would: focus
/// it and return the keys to type. `SetValue` selects everything first, so the new value replaces
/// the old one; `ReplaceSelectedText` types over the selection. `None` when the request is not
/// such an edit.
pub(crate) fn text_keys<S: 'static>(
    runtime: &mut Runtime<S>,
    tree: &AccessTree,
    request: &ActionRequest,
) -> Option<Vec<lumen_input::KeyInput>> {
    use lumen_input::KeyInput;
    // A page of a list the app scrolls itself: the same key a sighted keyboard user presses.
    let page = match request.action {
        Action::ScrollUp => Some(KeyInput::PageUp),
        Action::ScrollDown => Some(KeyInput::PageDown),
        _ => None,
    };
    if let Some(page) = page {
        let known =
            request.target_tree == TreeId::ROOT && tree.key_of(request.target_node).is_some();
        return known.then(|| vec![page]);
    }
    let Some(ActionData::Value(value)) = &request.data else {
        return None;
    };
    if request.target_tree != TreeId::ROOT
        || !matches!(
            request.action,
            Action::SetValue | Action::ReplaceSelectedText
        )
    {
        return None;
    }
    let key = tree.key_of(request.target_node)?.to_owned();
    if runtime.text_value(&key).is_some() {
        return None;
    }
    let editable = runtime
        .scene()
        .hits
        .iter()
        .rev()
        .find(|hit| hit.key.as_deref() == Some(key.as_str()))
        .is_some_and(|hit| {
            hit.focusable
                && is_text_input(map_role(hit.role.as_deref(), hit.press))
                && hit
                    .access
                    .as_deref()
                    .is_some_and(|access| access.value.is_some() && !access.read_only)
        });
    if !editable || !runtime.focus_key_by_key(&key) {
        return None;
    }
    let mut keys = Vec::new();
    if request.action == Action::SetValue {
        keys.push(KeyInput::SelectAll);
        if value.is_empty() {
            keys.push(KeyInput::Backspace);
        }
    }
    if !value.is_empty() {
        keys.push(KeyInput::Text(value.to_string()));
    }
    Some(keys)
}
