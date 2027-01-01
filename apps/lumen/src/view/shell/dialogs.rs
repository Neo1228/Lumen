//! The workspace dialogs: new workspace, cleanup and quick commands. They use a modal surface (24px
//! padding, 16px gaps) over the same dim scrim as the pickers, with a title, a muted description,
//! fields and a footer of buttons.

use crate::icons::{self, AppIcon};
use crate::state::{
    CLEANUP_IDLE_DAYS, CleanupFilter, CleanupOutcome, CleanupPhase, CleanupResult, CleanupRowView,
    CleanupView, EvidenceTone, FieldBox, NavOverlay, NewWorkspaceView, QuickField, QuickManageView,
};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_LG, SPACE_XS};
use crate::view::dialog_scroll::{DIALOG_MARGIN, Fitted, fit_panel, scroll_body};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_HOVER, FS_BODY, FS_SMALL, FS_TITLE, LINE_H_BODY, RADIUS_MD, RADIUS_SM, cyan, dim, edges, fg_body, fg_text, green, muted, over, red, wash, yellow};
use crate::view::theme::{ALPHA_TINT, RADIUS_LG, RADIUS_XS};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::checkbox;
pub(super) use crate::view::widgets::controls::ButtonVariant;
use crate::view::widgets::controls::DialogFooter;
pub(super) use crate::view::widgets::controls::footer_button;
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_svg_button,
    hairline, is_hovered, spacer, switch_control,
};
use lumen_i18n::Arg;

pub(super) use crate::view::widgets::controls::{DIALOG_GAP, DIALOG_PAD};

mod cleanup;
mod quick;
mod workspace_creating;
use cleanup::cleanup_dialog;
use quick::quick_manage_dialog;
use crate::view::theme::{LINE_H_TITLE};
use crate::view::theme::{CONTROL_LARGE, LINE_H_SMALL, ROW_DETAIL_H};
pub(super) use workspace_creating::{NEW_PAD, NEW_W, new_workspace_creating};
pub(super) const FIELD_H: f32 = CONTROL_LARGE;
pub(super) const LABEL_H: f32 = LINE_H_SMALL;
pub(super) const BUTTON_H: f32 = CONTROL_LARGE;
/// Dialog title: 18px semibold on a 22px line above an 18px description.
const TITLE_FS_PX: f32 = FS_TITLE;
const TITLE_LINE_H_PX: f32 = LINE_H_TITLE;
const TITLE_BLOCK_H_PX: f32 = ROW_DETAIL_H;

/// The open workspace dialog, as an overlay over the whole window.
pub(in crate::view) fn nav_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::NewWorkspace => {
            let view = state.new_workspace_view()?;
            Some(super::dialogs_new::new_workspace_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::Cleanup => {
            let view = state.cleanup_view()?;
            Some(cleanup_dialog(state, &view, width, height))
        }
        NavOverlay::AddRepo => {
            let view = state.add_repo_view()?;
            Some(super::dialogs_add::add_repo_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::SetupGuide => {
            let view = state.setup_guide_view()?;
            Some(super::dialogs_setup::setup_guide_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::QuickManage => {
            let view = state.quick_manage_view()?;
            Some(quick_manage_dialog(state, &view, width, height))
        }
        NavOverlay::Board => crate::view::shell::board::board_dialog(state, width, height),
        NavOverlay::TaskGroup => {
            let view = state.task_group_view()?;
            Some(super::dialogs_task::task_group_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::None
        | NavOverlay::QuickMenu
        | NavOverlay::Ports
        | NavOverlay::Usage
        | NavOverlay::NewTab
        | NavOverlay::Caffeinate
        | NavOverlay::Accounts
        | NavOverlay::Attention
        | NavOverlay::Resources
        | NavOverlay::Ssh => None,
    }
}

// ---- shared pieces ---------------------------------------------------------------------------

/// A dialog panel of `panel_w` x `panel_h` centred over a dim scrim that closes it when pressed.
pub(in crate::view) fn dialog_frame(
    scrim_key: &str,
    label: &str,
    body: El,
    panel_w: f32,
    panel_h: f32,
    width: f32,
    height: f32,
) -> El {
    crate::view::widgets::DialogScaffold::new(
        scrim_key, label, body, panel_w, panel_h, width, height,
    )
    .on_scrim(|s: &mut State| s.close_nav_overlay())
    .build()
}

/// The panel surface: floating border, 24px padding and 16px gaps.
pub(super) fn panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
}

pub(super) fn title_block(title: &str, description: &str, width: f32) -> (El, f32) {
    let title = fit_text(title, TITLE_FS_PX, width, true);
    let title_w = text_width_px(&title, TITLE_FS_PX, true) + 1.0;
    let description = fit_text(description, FS_BODY, width, false);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(TITLE_BLOCK_H_PX))
            .gap(SPACE_XS)
            .child(
                El::text(title, TITLE_FS_PX, fg_text())
                    .semibold()
                    .size(Size::Fixed(title_w), Size::Fixed(TITLE_LINE_H_PX)),
            )
            .child(fixed_label(&description, FS_BODY, muted(), LINE_H_BODY)),
        TITLE_BLOCK_H_PX,
    )
}

/// Stack `blocks` (element, height) into a panel and return it with its total height.
pub(super) fn stack(mut panel_el: El, blocks: Vec<(El, f32)>) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * DIALOG_PAD + content + DIALOG_GAP * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

/// Shared single-line field body. The dialog reports its box once the panel origin is known.
pub(super) fn field_text(
    state: &State,
    key: &str,
    placeholder: &str,
    focused: bool,
    max_w: f32,
) -> El {
    field_text_sized(state, key, placeholder, focused, max_w, FS_BODY)
}

/// [`field_text`] at `font` px.
pub(super) fn field_text_sized(
    state: &State,
    key: &str,
    placeholder: &str,
    focused: bool,
    max_w: f32,
    font: f32,
) -> El {
    let Some(field) = state.field_by_key(key) else {
        return row().size(Size::Grow(1.0), Size::Fixed(font + 5.0));
    };
    single_line_body(
        state,
        key,
        field,
        focused,
        placeholder,
        max_w,
        FieldLook::sized(font, if field.is_empty() { dim() } else { fg_text() }),
        None,
    )
}

/// Report the text origin of a labelled dialog field at `block_y` inside the panel.
pub(super) fn report_dialog_field(
    state: &State,
    key: &str,
    left: f32,
    top: f32,
    block_y: f32,
    width: f32,
) {
    state.report_field_box(
        key,
        FieldBox {
            x: left + DIALOG_PAD + 14.0,
            y: top + block_y + LABEL_H + 6.0 + (FIELD_H - 18.0) / 2.0,
            w: width,
            h: 18.0,
            font: FS_BODY,
        },
    );
}

pub(super) fn block_y(heights: &[f32], index: usize) -> f32 {
    let content: f32 = heights.iter().take(index).sum();
    DIALOG_PAD + 1.0 + content + DIALOG_GAP * index as f32
}

/// A labelled input box: 16px label, 36px bordered field.
pub(super) fn labelled_field(
    label: &str,
    key: &str,
    body: El,
    focused: bool,
    height: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let border = if focused { t().ring } else { t().border_strong };
    let field = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Grow(1.0), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(t().surface)
        .border(over(border, t().surface), 1.0)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .align(Align::Center)
        .on_press(press)
        .child(body);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(LABEL_H + 6.0 + height))
            .gap(SPACE_XS)
            .child(fixed_label_medium(label, FS_SMALL, fg_body(), LABEL_H))
            .child(field),
        LABEL_H + 6.0 + height,
    )
}

pub(super) fn footer(buttons: Vec<El>) -> (El, f32) {
    DialogFooter::grow().buttons(buttons).build()
}

pub(in crate::view) fn nav_error(message: &str, width: f32) -> (El, f32) {
    (
        crate::view::widgets::surfaces::Banner::new("nav.error", message, width).build(),
        32.0,
    )
}
