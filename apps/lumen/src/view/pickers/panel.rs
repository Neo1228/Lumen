//! The list and frame around a picker.

use super::*;
use crate::theme_tokens::SPACE_XL_PLUS;
use crate::theme_tokens::{SPACE_2XS, SPACE_XL};

pub(in super::super) fn picker_rows_cols(state: &State, _chat_w: f32) -> (usize, usize) {
    match state.picker().kind {
        PickerKind::Models => (state.filtered_models().len().min(9), 1),
        PickerKind::Modes => (4, 1),
        PickerKind::Efforts => (
            state
                .selected_model()
                .map(|m| m.efforts.len())
                .unwrap_or(Effort::ALL.len())
                .max(1),
            1,
        ),
        PickerKind::Commands => (state.filtered_palette_commands().len().min(10), 1),
        PickerKind::Quick if state.quick_symbol_mode() => {
            (state.quick_symbol_results().len().min(9), 1)
        }
        PickerKind::Quick => (state.picker().quick_results.len().min(9), 1),
        PickerKind::Jump => (state.picker().jump_results.len().min(14), 1),
        PickerKind::Context => (state.context_panel_rows().len().min(12), 1),
        PickerKind::None => (0, 1),
    }
}

/// Quick Open and Jump open a centred window overlay, not a menu anchored to the composer.
pub(in super::super) fn picker_is_dialog(state: &State) -> bool {
    matches!(state.picker().kind, PickerKind::Quick | PickerKind::Jump)
}

/// `fixed top-[20%] left-[50%] w-[660px] max-w-[90vw] translate-x-[-50%] rounded-lg border
/// border-floating-border`; the Jump palette is `surface="palette"` (`rounded-xl`, border at 70%)
/// over the `bg-black/55` dialog scrim.
pub(in super::super) fn picker_dialog_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !picker_is_dialog(state) {
        return None;
    }
    if state.picker().kind == PickerKind::Jump {
        return Some(jump_dialog_overlay(state, width, height));
    }
    let dialog_w = 660.0_f32.min((width * 0.9).floor());
    let top = (height * 0.2).round();
    let available = (height - top - 24.0).max(160.0);
    let (rows, _) = picker_rows_cols(state, dialog_w);
    let desired = 12.0 + picker_panel_height(state.picker().kind, rows);
    let total_h = desired.min(available);
    let panel = picker_row(state, dialog_w, dialog_w, total_h);
    let scrim_el = scrim(
        "picker.scrim",
        &tr("picker.close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.set_picker(PickerKind::None),
    );
    let left = ((width - dialog_w) / 2.0).round();
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top - 6.0),
    ))
}

/// The `listbox` that parents a picker's `option` rows. Its label carries the result count and is
/// a polite live region, so a screen reader hears "Go to file, 4 results" as the query narrows.
pub(super) fn picker_listbox(title: &str, count: usize, items: Vec<El>, role: &str) -> El {
    let label = if count == 0 {
        tr_args("picker.listbox.no_results", &[("title", Arg::Str(title))])
    } else {
        tr_args(
            "picker.listbox.results",
            &[("title", Arg::Str(title)), ("n", Arg::Usize(count))],
        )
    };
    col()
        .key("picker.list")
        .role(role)
        .label(label)
        .access(AccessInfo::default().with_live(Live::Polite))
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(SPACE_2XS)
        .children(items)
}

/// The bordered panel card (rows are added by the caller).
pub(super) fn picker_panel_shell(state: &State, chat_w: f32, panel_h: f32) -> El {
    let enter = if picker_is_dialog(state) {
        crate::view::widgets::enter::dialog("picker.panel")
    } else {
        crate::view::widgets::enter::popover("picker.panel", crate::view::widgets::enter::Side::Top)
    };
    col()
        .key("picker.panel")
        .enter(enter)
        .role("dialog")
        .label(picker_title(state.picker().kind))
        .size(Size::Fixed(chat_w), Size::Fixed(panel_h))
        .fill(if picker_is_dialog(state) {
            // `bg-dialog-surface` of the palette `CommandDialog`.
            t().dialog_surface
        } else {
            t().panel_surface
        })
        .border(
            if picker_is_dialog(state) {
                // `border-floating-border` (`/70` on the palette surface).
                let floating = crate::view::theme::floating_border();
                let keep = if state.picker().kind == PickerKind::Jump {
                    0.7
                } else {
                    1.0
                };
                over(
                    wash(floating, (f32::from(floating.a) * keep) as u8),
                    t().dialog_surface,
                )
            } else {
                over(t().panel_border, t().panel_surface)
            },
            1.0,
        )
        .radius(if picker_is_dialog(state) {
            RADIUS_LG
        } else {
            10.0
        })
        .padding(Edges::xy(SPACE_XL_PLUS, SPACE_XL))
        .gap(SPACE_2XS)
        .then_if(picker_is_dialog(state), |el| {
            el.shadow(crate::view::theme::Elevation::Dialog.shadow())
        })
}
