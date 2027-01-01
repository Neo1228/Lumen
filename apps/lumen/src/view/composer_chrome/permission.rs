//! The composer's permission chip: what the agent may do without asking.

use super::*;
use crate::state::{ApprovalMode, PermissionRow};
use crate::view::theme::{FS_SMALL, RADIUS_MD, SPACE_SM};
use lumen_provider::HarnessMode;

/// lucide `hand` (Ask for approval).
const HAND: &str = lucide!(
    r#"<path d="M18 11V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2"/><path d="M14 10V4a2 2 0 0 0-2-2a2 2 0 0 0-2 2v2"/><path d="M10 10.5V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/>"#
);
/// lucide `shield-alert` (Full access).
const SHIELD_ALERT: &str = lucide!(
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);

/// The glyph of a permission, from a hand (plans only) to an alert shield (full access).
pub(in crate::view) fn permission_glyph(row: PermissionRow) -> &'static str {
    match row {
        PermissionRow::AUTO => icons::svg(AppIcon::Play),
        // Any other pair is drawn as its mode: what the agent does before it asks.
        _ => match row.pair().0 {
            HarnessMode::Plan => HAND,
            HarnessMode::Build => icons::svg(AppIcon::Pencil),
            HarnessMode::AcceptEdits => icons::svg(AppIcon::FilePen),
            HarnessMode::Full => SHIELD_ALERT,
        },
    }
}

/// Whether the pair runs edits and commands unasked, which its glyph says in yellow.
pub(in crate::view) fn runs_unasked(row: PermissionRow) -> bool {
    let (mode, approval) = row.pair();
    mode == HarnessMode::Full || (mode != HarnessMode::Plan && approval == ApprovalMode::Auto)
}

/// The word on the permission chip: none for the default, which is what a person expects.
fn permission_word(state: &State) -> Option<String> {
    let permission = state.permission();
    (permission != PermissionRow::ASK).then(|| tr(permission.short_label_id()))
}

/// Width of [`permission_chip`] with its word: a square button under the default.
pub(in crate::view) fn permission_chip_width(state: &State) -> f32 {
    let Some(word) = permission_word(state) else {
        return TOOL_PX;
    };
    // Inset, glyph, the button kit's 6 px gap, the word, inset.
    let word = text_width_px(&word, FS_SMALL, true).ceil() + 1.0;
    2.0 * TOOL_INSET_PX + TOOL_ICON_PX + SPACE_SM + word
}

/// The permission of the chat's next turn: one control that shows it and opens the menu that
/// changes it. Every value but the default is named beside its glyph when there is room
/// (`labelled`).
pub(in crate::view) fn permission_chip(state: &State, labelled: bool) -> El {
    let permission = state.permission();
    let value = permission.label();
    let name = tr_args("state.settings.permission", &[("value", Arg::Str(&value))]);
    let pick = |s: &mut State| s.set_picker(PickerKind::Modes);
    let ink = if runs_unasked(permission) {
        yellow()
    } else {
        t().text
    };
    let word = if labelled {
        permission_word(state)
    } else {
        None
    };
    let Some(word) = word else {
        return ghost_icon_button(
            state,
            "ctrl.mode",
            name,
            permission_glyph(permission),
            TOOL_PX,
            TOOL_ICON_PX,
            if permission == PermissionRow::ASK {
                muted_toolbar()
            } else {
                ink
            },
            pick,
        );
    };
    let fill = if is_hovered(state, "ctrl.mode") {
        crate::theme_tokens::mix(t().fill, crate::view::theme::composer_fill(), 80.0)
    } else {
        t().fill
    };
    let spec = ButtonSpec::new("ctrl.mode", &word)
        .name(&name)
        .size(ButtonSize::Sm24)
        .height(TOOL_PX)
        .width(permission_chip_width(state))
        .svg(permission_glyph(permission))
        .icon_size(TOOL_ICON_PX)
        .ink(ink)
        .fill(fill)
        .radius(RADIUS_MD)
        .border(Color::TRANSPARENT);
    Button::new(spec).on_press(pick).build(state)
}
