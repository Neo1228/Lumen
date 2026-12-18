//! Assistive-technology actions applied to the runtime.

use accesskit::{Action, ActionData, ActionRequest, TreeId};
use lumen_ui::{Runtime, SCROLL_LINE_PX};

use super::text::byte_offset;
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
            let at = |index: usize| byte_offset(&text, index);
            runtime.access_set_selection(
                key,
                at(selection.anchor.character_index),
                at(selection.focus.character_index),
            )
        }
        _ => false,
    }
}
