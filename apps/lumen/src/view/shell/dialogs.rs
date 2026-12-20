//! The workspace dialogs: new workspace, cleanup and quick commands. They use a modal
//! surface (`rounded-lg border p-6 gap-4`, `sm:max-w-lg`) over the same dim
//! scrim as the pickers, with a title, a muted description, fields and a footer of buttons.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    CLEANUP_IDLE_DAYS, CleanupFilter, CleanupPhase, CleanupRowView, CleanupView, EvidenceTone,
    FieldBox, NavOverlay, NewWorkspaceView, QuickField, QuickManageView,
};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, RADIUS_MD, RADIUS_SM, SCRIM_ALPHA,
    cyan, dim, edges, fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_svg_button,
    hairline, is_hovered, modal_overlay, scrim, spacer, switch_control,
};

pub(super) const DIALOG_PAD: f32 = 24.0;
pub(super) const DIALOG_GAP: f32 = 16.0;
pub(super) const FIELD_H: f32 = 36.0;
pub(super) const LABEL_H: f32 = 16.0;
pub(super) const BUTTON_H: f32 = 32.0;
/// Dialog title: 18px semibold on a 22px line above an 18px description (`ui/dialog.tsx`).
const TITLE_FS_PX: f32 = 18.0;
const TITLE_LINE_H_PX: f32 = 24.0;
const TITLE_BLOCK_H_PX: f32 = 46.0;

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
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let scrim_el = scrim(
        scrim_key,
        &tr("common.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.close_nav_overlay(),
    );
    let highlight = Color::rgba(255, 255, 255, if t().dark { 15 } else { 20 });
    let panel = body
        .role("dialog")
        .label(label.to_owned())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .shadow(lumen_framework::Shadow::dialog(t().dark))
        .child(
            row()
                .size(Size::Fixed(panel_w - 2.0), Size::Fixed(1.0))
                .absolute(1.0, 1.0)
                .fill(highlight),
        );
    modal_overlay(width, height, scrim_el, panel)
}

/// The panel surface: `rounded-lg border border-floating-border` with `p-6` and `gap-4`.
pub(super) fn panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
}

pub(super) fn title_block(title: &str, description: &str, width: f32) -> (El, f32) {
    let description = fit_text(description, FS_BODY, width, false);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(TITLE_BLOCK_H_PX))
            .gap(4.0)
            .child(El::text(title, TITLE_FS_PX, fg_text()).semibold().size(
                Size::Fixed(text_width_px(title, TITLE_FS_PX, true) + 1.0),
                Size::Fixed(TITLE_LINE_H_PX),
            ))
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

/// A labelled input box: 16px label, 36px bordered field (`h-9 rounded-md border`).
pub(super) fn labelled_field(
    label: &str,
    key: &str,
    body: El,
    focused: bool,
    height: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let border = if focused { t().ring } else { t().input };
    let field = row()
        .button(key, label.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(border, t().background), 1.0)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .on_press(press)
        .child(body);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(LABEL_H + 6.0 + height))
            .gap(6.0)
            .child(fixed_label_medium(label, FS_SMALL, fg_body(), LABEL_H))
            .child(field),
        LABEL_H + 6.0 + height,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonKind {
    Primary,
    Destructive,
    Ghost,
}

/// `ui/button.tsx` `size="sm"`: `h-8 px-3 text-xs`.
pub(super) fn dialog_button(
    state: &State,
    key: &str,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && enabled;
    let (fill, text) = match kind {
        ButtonKind::Primary => (
            if hovered {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            },
            t().primary_foreground,
        ),
        ButtonKind::Destructive => (
            if hovered {
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 230),
                    t().panel_surface,
                )
            } else if t().dark {
                // `dark:bg-destructive/60`.
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 153),
                    t().panel_surface,
                )
            } else {
                t().destructive
            },
            Color::rgb(255, 255, 255),
        ),
        ButtonKind::Ghost => (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            },
            muted(),
        ),
    };
    let text = if enabled {
        text
    } else {
        Color::rgba(text.r, text.g, text.b, (f32::from(text.a) * 0.5) as u8)
    };
    let width = (text_width_px(label, FS_SMALL, false) + 24.0).ceil();
    let mut button = row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .radius(RADIUS_MD)
        .fill(if enabled || kind == ButtonKind::Ghost {
            fill
        } else {
            Color::rgba(fill.r, fill.g, fill.b, (f32::from(fill.a) * 0.5) as u8)
        })
        .center()
        .child(fixed_label_medium(label, FS_SMALL, text, 16.0));
    if enabled {
        button = button.on_press(press);
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}

pub(super) fn footer(buttons: Vec<El>) -> (El, f32) {
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
        .gap(8.0)
        .align(Align::Center)
        .child(spacer());
    for button in buttons {
        line = line.child(button);
    }
    (line, BUTTON_H)
}

pub(super) fn error_block(message: &str, width: f32) -> (El, f32) {
    let text = fit_text(message, FS_SMALL, width - 24.0, false);
    (
        row()
            .size(Size::Grow(1.0), Size::Fixed(32.0))
            .radius(RADIUS_MD)
            .fill(over(
                Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 26),
                t().panel_surface,
            ))
            .border(
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 77),
                    t().panel_surface,
                ),
                1.0,
            )
            .padding(Edges::xy(12.0, 0.0))
            .align(Align::Center)
            .role("alert")
            .label(message.to_owned())
            .child(fixed_label(&text, FS_SMALL, t().destructive, 16.0)),
        32.0,
    )
}

// ---- new workspace ---------------------------------------------------------------------------

pub(super) const NEW_W: f32 = 512.0;
pub(super) const NEW_PAD: f32 = 24.0;
const NEW_GAP: f32 = 12.0;
fn compact_panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(NEW_PAD))
        .gap(NEW_GAP)
}

/// Stack `blocks` (element, height) into a panel with `gap` and `pad`, returning it and its total
/// height.
fn stack_with_gap(mut panel_el: El, blocks: Vec<(El, f32)>, gap: f32, pad: f32) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * pad + content + gap * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

pub(super) fn new_workspace_creating(
    state: &State,
    view: &NewWorkspaceView,
    panel_w: f32,
    inner: f32,
    width: f32,
    height: f32,
) -> El {
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let target = format!("{} · {}", view.repo_name, view.name.text());
    blocks.push((
        title_block(&tr("newws.creating_title"), &target, inner).0,
        TITLE_BLOCK_H_PX,
    ));
    let progress = fit_text(&view.progress, FS_BODY, inner - 24.0, false);
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(8.0)
            .child(crate::view::widgets::loading_spinner(14.0, cyan()))
            .child(fixed_label(&progress, FS_BODY, fg_body(), 18.0)),
        28.0,
    ));
    let log_h = 18.0 * view.log.len().max(1) as f32 + 16.0;
    let mut output = col()
        .key("newws.output")
        .role("log")
        .label(tr("newws.setup_output"))
        .size(Size::Grow(1.0), Size::Fixed(log_h))
        .gap(0.0)
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(t().input, t().panel_surface), 1.0)
        .padding(Edges::all(8.0));
    if view.log.is_empty() {
        output = output.child(fixed_label(
            &tr("newws.waiting_output"),
            FS_CAPTION,
            dim(),
            18.0,
        ));
    }
    for line in &view.log {
        let shown = fit_text(line, FS_CAPTION, inner - 18.0, false);
        output = output.child(fixed_label(&shown, FS_CAPTION, muted(), 18.0));
    }
    blocks.push((output, log_h));
    let cancel_label = if view.cancelling {
        tr("newws.cancelling")
    } else {
        tr("newws.cancel_setup")
    };
    let (line, h) = footer(vec![
        dialog_button(
            state,
            "newws.cancel",
            &cancel_label,
            ButtonKind::Ghost,
            !view.cancelling,
            |s: &mut State| s.cancel_new_workspace_setup(),
        ),
        dialog_button(
            state,
            "newws.create",
            &tr("newws.creating"),
            ButtonKind::Primary,
            false,
            |_s: &mut State| {},
        ),
    ]);
    blocks.push((line, h));
    let (body, panel_h) = stack_with_gap(compact_panel("newws.panel"), blocks, NEW_GAP, NEW_PAD);
    dialog_frame(
        "newws.scrim",
        &tr("newws.creating_title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

// ---- cleanup ---------------------------------------------------------------------------------

const CLEANUP_W: f32 = 640.0;
const CLEANUP_ROW_H: f32 = 52.0;
/// `Review workspaces`: 720px tall like the reference's panel dialog, header `px-4 py-3`.
const CLEANUP_PANEL_H: f32 = 720.0;
const CLEANUP_HEADER_H: f32 = 52.0;
/// `px-4 pb-2` pill row of 28px pills and the 28px search row under it (`h-7`).
const CLEANUP_PILLS_H: f32 = 44.0;
const CLEANUP_SEARCH_H: f32 = 36.0;
const CLEANUP_FIELD_H: f32 = 28.0;
const CLEANUP_FOOTER_H: f32 = 56.0;

fn tone_color(tone: EvidenceTone) -> Color {
    match tone {
        EvidenceTone::Good => green(),
        EvidenceTone::Warn => yellow(),
        EvidenceTone::Neutral => muted(),
    }
}

/// A tick box (`ui/checkbox.tsx`: 16px, `rounded-[4px]`, primary when checked).
pub(super) fn checkbox(checked: bool, disabled: bool) -> El {
    let opacity = |c: Color| -> Color {
        if disabled {
            Color::rgba(c.r, c.g, c.b, (f32::from(c.a) * 0.5).round() as u8)
        } else {
            c
        }
    };
    let mut boxed = row()
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .radius(4.0)
        .shadow(lumen_framework::Shadow::xs())
        .center();
    if checked {
        boxed = boxed
            .fill(opacity(t().primary))
            .border(opacity(t().primary), 1.0)
            .child(El::icon(
                icons::svg(AppIcon::Check),
                14.0,
                opacity(t().primary_foreground),
            ));
    } else {
        let border = Color::rgba(
            t().muted_foreground.r,
            t().muted_foreground.g,
            t().muted_foreground.b,
            153,
        );
        boxed = boxed
            .fill(opacity(t().background))
            .border(opacity(over(border, t().background)), 1.0);
    }
    boxed
}

fn cleanup_row(
    state: &State,
    index: usize,
    row_view: &CleanupRowView,
    inner: f32,
    pick: bool,
) -> El {
    let key = format!("cleanup.row.{index}");
    let hovered = is_hovered(state, &key);
    let name = fit_text(&row_view.name, FS_BODY, inner * 0.35, true);
    let detail = if row_view.project.is_empty() {
        row_view.branch.clone()
    } else if row_view.branch.is_empty() {
        row_view.project.clone()
    } else {
        format!("{} · {}", row_view.project, row_view.branch)
    };
    let branch = fit_text(&detail, FS_CAPTION, inner * 0.4, false);
    let mut tags = row().size(Size::Grow(1.0), Size::Fixed(15.0)).gap(0.0);
    let mut used = 0.0;
    let budget = inner - 16.0 - 16.0 - 12.0;
    for (i, tag) in row_view.tags.iter().enumerate() {
        let text = if i == 0 {
            tag.text.clone()
        } else {
            format!(" · {}", tag.text)
        };
        let w = (text_width_px(&text, FS_CAPTION, false) + 1.0).ceil();
        if used + w > budget {
            break;
        }
        used += w;
        tags = tags.child(fixed_label(&text, FS_CAPTION, tone_color(tag.tone), 15.0));
    }
    let checked = row_view.selected;
    let path = row_view.path.clone();
    let mut line = row()
        .key(key)
        .role(if pick { "button" } else { "listitem" })
        .label(format!("{}, {}", row_view.name, row_view.branch))
        .focusable(pick)
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .gap(12.0)
        .align(Align::Center)
        .fill(if row_view.cursor {
            fg_u8(23)
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        });
    if pick {
        line = line
            .checked(checked)
            .child(checkbox(checked, row_view.blocked.is_some()));
    }
    line = line.child(
        col()
            .size(Size::Grow(1.0), Size::Fixed(36.0))
            .gap(3.0)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(18.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(fixed_label_semibold(&name, FS_BODY, fg_text(), 18.0))
                    .child(fixed_label(&branch, FS_CAPTION, muted(), 16.0))
                    .then_if(row_view.blocked.is_some(), |r| {
                        r.child(fixed_label(
                            row_view.blocked.as_deref().unwrap_or(""),
                            FS_CAPTION,
                            red(),
                            16.0,
                        ))
                    })
                    .child(spacer())
                    .child(fixed_label(&row_view.age, FS_CAPTION, muted(), 16.0)),
            )
            .child(tags),
    );
    if pick {
        line = line.on_press(move |s: &mut State| s.cleanup_toggle_path(&path));
    }
    line
}

fn cleanup_dialog(state: &State, view: &CleanupView, width: f32, height: f32) -> El {
    if view.phase == CleanupPhase::Pick {
        let (body, panel_w, panel_h) = cleanup_review_panel(state, view, width, height);
        return dialog_frame(
            "cleanup.scrim",
            &tr("cleanup.title"),
            body,
            panel_w,
            panel_h,
            width,
            height,
        );
    }
    let panel_w = CLEANUP_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    match view.phase {
        CleanupPhase::Pick | CleanupPhase::Confirm => {
            cleanup_confirm(state, view, inner, &mut blocks);
        }
        CleanupPhase::Removing => {
            blocks.push(title_block(
                &tr("cleanup.removing_title"),
                &tr("cleanup.removing_desc"),
                inner,
            ));
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(40.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(crate::view::widgets::loading_spinner(14.0, cyan()))
                    .child(fixed_label(
                        &fit_text(&view.progress, FS_BODY, inner - 24.0, false),
                        FS_BODY,
                        fg_body(),
                        18.0,
                    )),
                40.0,
            ));
        }
        CleanupPhase::Done => cleanup_done(state, view, inner, &mut blocks),
    }
    let (body, panel_h) = stack(panel("cleanup.panel"), blocks);
    dialog_frame(
        "cleanup.scrim",
        &tr("cleanup.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

/// The "Review workspaces" dialog (picking phase): a header with the select-all box, preset
/// pills with counts, a search field with a sort toggle, the rows and a footer with the
/// destructive action.
fn cleanup_review_panel(
    state: &State,
    view: &CleanupView,
    width: f32,
    height: f32,
) -> (El, f32, f32) {
    let panel_w = CLEANUP_W.min(width - 32.0);
    let panel_h = CLEANUP_PANEL_H.min(height - 64.0).max(360.0);
    let inner = panel_w - 2.0;
    let meta = if view.scanning {
        tr("cleanup.scanning_short")
    } else if let Some(secs) = view.scanned_secs_ago {
        tr_args("cleanup.scanned_ago", &[("n", Arg::Usize(secs as usize))])
    } else {
        String::new()
    };
    let shown = tr_args("cleanup.n_shown", &[("n", Arg::Usize(view.total))]);
    let all_key = "cleanup.all";
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_HEADER_H))
        .padding(Edges::xy(16.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .child(
            row()
                .button(all_key, tr("cleanup.select_all"))
                .checked(view.all_selected)
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .center()
                .on_press(|s: &mut State| s.cleanup_toggle_all())
                .child(checkbox(view.all_selected, view.total == 0)),
        )
        .child(
            El::text(tr("cleanup.title"), FS_BODY + 1.0, fg_text())
                .semibold()
                .size(
                    Size::Fixed(text_width_px(&tr("cleanup.title"), FS_BODY + 1.0, true) + 2.0),
                    Size::Fixed(20.0),
                ),
        )
        .child(fixed_label(
            &fit_text(&meta, FS_SMALL, 220.0, false),
            FS_SMALL,
            dim(),
            16.0,
        ))
        .child(spacer())
        .child(fixed_label(&shown, FS_SMALL, muted(), 16.0))
        .child(cleanup_refresh_button(state, view.scanning))
        .child(ghost_svg_button(
            state,
            icons::svg(AppIcon::Close),
            "cleanup.close.x",
            tr("cleanup.close"),
            16.0,
            false,
            |s: &mut State| s.close_nav_overlay(),
        ));
    let mut pills = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_PILLS_H))
        .padding(Edges::xy(16.0, 8.0))
        .gap(6.0)
        .align(Align::Center);
    for (index, filter) in CleanupFilter::ALL.into_iter().enumerate() {
        pills = pills.child(cleanup_pill(
            state,
            filter,
            view.counts[index],
            view.filter == filter,
        ));
    }
    let query_empty = view.query.is_empty();
    let query_text = if query_empty {
        tr("cleanup.search")
    } else {
        view.query.clone()
    };
    let sort_label = if view.newest_first {
        tr("cleanup.newest_first")
    } else {
        tr("cleanup.oldest_first")
    };
    let sort_w = (text_width_px(&sort_label, FS_SMALL, false) + 44.0).ceil();
    let search_border = if view.searching { t().ring } else { t().input };
    let mut search = row()
        .button("cleanup.search", tr("cleanup.search"))
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_FIELD_H))
        .radius(RADIUS_MD)
        .border(over(search_border, t().dialog_surface), 1.0)
        .padding(Edges::xy(10.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.cleanup_focus_search(true))
        .child(fixed_label(
            &fit_text(&query_text, FS_SMALL, inner - sort_w - 80.0, false),
            FS_SMALL,
            if query_empty { dim() } else { fg_text() },
            16.0,
        ));
    if view.searching {
        search = search.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .radius(0.75),
        );
    }
    let sort_hover = is_hovered(state, "cleanup.sort");
    let sort = row()
        .button("cleanup.sort", sort_label.clone())
        .size(Size::Fixed(sort_w), Size::Fixed(CLEANUP_FIELD_H))
        .radius(RADIUS_MD)
        .border(over(t().input, t().dialog_surface), 1.0)
        .fill(if sort_hover {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .padding(Edges::xy(10.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.cleanup_toggle_sort())
        .child(fixed_label(&sort_label, FS_SMALL, fg_body(), 16.0))
        .child(spacer())
        .child(El::icon(icons::svg(AppIcon::ChevronDown), 12.0, muted()));
    let search_row = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_SEARCH_H))
        .padding(edges(16.0, 0.0, 16.0, 8.0))
        .gap(8.0)
        .align(Align::Center)
        .child(search)
        .child(sort);
    let mut list = col()
        .key("cleanup.list")
        .role("list")
        .label(tr("cleanup.removable_list"))
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .padding(Edges::xy(8.0, 4.0))
        .gap(0.0);
    if view.rows.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(120.0))
                .center()
                .child(fixed_label(
                    &if view.scanning {
                        tr("cleanup.looking")
                    } else {
                        tr("cleanup.none")
                    },
                    FS_BODY,
                    muted(),
                    18.0,
                )),
        );
    }
    for (index, row_view) in view.rows.iter().enumerate() {
        list = list.child(cleanup_row(
            state,
            view.offset + index,
            row_view,
            inner - 16.0,
            true,
        ));
    }
    let summary = if view.selected == 0 {
        String::new()
    } else {
        tr_args(
            "cleanup.selected_summary",
            &[("selected", Arg::Usize(view.selected))],
        )
    };
    let remove_label = if view.selected == 0 {
        tr("cleanup.remove")
    } else {
        tr_args("cleanup.remove_n", &[("n", Arg::Usize(view.selected))])
    };
    let footer_row = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_FOOTER_H))
        .padding(Edges::xy(16.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(&summary, FS_SMALL, inner - 300.0, false),
            FS_SMALL,
            muted(),
            16.0,
        ))
        .child(spacer())
        .child(dialog_button(
            state,
            "cleanup.close",
            &tr("cleanup.close"),
            ButtonKind::Ghost,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ))
        .child(dialog_button(
            state,
            "cleanup.review",
            &remove_label,
            ButtonKind::Destructive,
            view.selected > 0,
            |s: &mut State| s.cleanup_review(),
        ));
    let body = dialog_surface("cleanup.panel")
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(hairline(
            // `border-b border-border/60`.
            Color::rgba(
                t().border.r,
                t().border.g,
                t().border.b,
                (f32::from(t().border.a) * 0.6).round() as u8,
            ),
            1.0,
        ))
        .child(pills)
        .child(search_row)
        .child(list)
        .child(footer_row);
    (body, panel_w, panel_h)
}

/// A preset pill: label and count; the active one is filled with the foreground colour.
fn cleanup_pill(state: &State, filter: CleanupFilter, count: usize, active: bool) -> El {
    let key = format!("cleanup.filter.{}", filter.slug());
    let label = tr(&format!("cleanup.filter.{}", filter.slug()));
    let label = if filter == CleanupFilter::Idle {
        tr_args(
            "cleanup.filter.idle_days",
            &[("n", Arg::Usize(CLEANUP_IDLE_DAYS as usize))],
        )
    } else {
        label
    };
    let count_text = count.to_string();
    let label_w = text_width_px(&label, FS_SMALL, true) + 1.0;
    let count_w = text_width_px(&count_text, FS_SMALL, false) + 1.0;
    let width = (label_w + count_w + 6.0 + 24.0).ceil();
    let hovered = is_hovered(state, &key);
    let (fill, text, count_color) = if active {
        (
            t().foreground,
            t().background,
            Color::rgba(t().background.r, t().background.g, t().background.b, 150),
        )
    } else {
        (
            if hovered { fg_u8(26) } else { fg_u8(16) },
            fg_text(),
            muted(),
        )
    };
    row()
        .button(key, label.clone())
        .checked(active)
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .radius(14.0)
        .fill(fill)
        .padding(Edges::xy(12.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.cleanup_set_filter(filter))
        .child(fixed_label_medium(&label, FS_SMALL, text, 16.0))
        .child(fixed_label(&count_text, FS_SMALL, count_color, 16.0))
}

fn cleanup_refresh_button(state: &State, scanning: bool) -> El {
    let label = tr("cleanup.refresh");
    let hovered = is_hovered(state, "cleanup.refresh");
    let width = (text_width_px(&label, FS_SMALL, false) + 16.0 + 6.0 + 16.0).ceil();
    row()
        .button("cleanup.refresh", label.clone())
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .radius(RADIUS_MD)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .padding(Edges::xy(8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.cleanup_refresh())
        .child(if scanning {
            crate::view::widgets::loading_spinner(14.0, cyan())
        } else {
            El::icon(icons::svg(AppIcon::Refresh), 14.0, muted())
        })
        .child(fixed_label(&label, FS_SMALL, fg_body(), 16.0))
}

fn cleanup_confirm(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let confirm_title = tr_args(
        "cleanup.remove_confirm_title",
        &[("n", Arg::Usize(view.selected))],
    );
    blocks.push(title_block(
        &confirm_title,
        &tr("cleanup.remove_confirm_desc"),
        inner,
    ));
    let rows_h = CLEANUP_ROW_H * view.rows.len().max(1) as f32;
    let mut list = col()
        .key("cleanup.confirm")
        .role("list")
        .label(tr("cleanup.workspaces_to_remove"))
        .size(Size::Grow(1.0), Size::Fixed(rows_h))
        .gap(0.0);
    for (index, row_view) in view.rows.iter().enumerate() {
        list = list.child(cleanup_row(state, index, row_view, inner, false));
    }
    blocks.push((list, rows_h));
    if view.selected > view.rows.len() {
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .child(fixed_label(
                    &tr_args(
                        "cleanup.and_more",
                        &[("n", Arg::Usize(view.selected - view.rows.len()))],
                    ),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
            16.0,
        ));
    }
    if view.discarding > 0 {
        blocks.push(error_block(
            &tr_args("cleanup.discarding", &[("n", Arg::Usize(view.discarding))]),
            inner,
        ));
    }
    blocks.push(footer(vec![
        dialog_button(
            state,
            "cleanup.back",
            &tr("cleanup.back"),
            ButtonKind::Ghost,
            true,
            |s: &mut State| s.cleanup_back(),
        ),
        dialog_button(
            state,
            "cleanup.confirm.remove",
            &remove_count_label(view.selected),
            ButtonKind::Destructive,
            true,
            |s: &mut State| s.cleanup_confirm(),
        ),
    ]));
}

fn remove_count_label(count: usize) -> String {
    tr_args("cleanup.remove_n", &[("n", Arg::Usize(count))])
}

fn cleanup_done(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    blocks.push(title_block(
        &tr("cleanup.done_title"),
        &tr("cleanup.done_desc"),
        inner,
    ));
    let shown: Vec<&String> = view.results.iter().take(8).collect();
    let height = 20.0 * shown.len().max(1) as f32;
    let mut list = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for line in shown {
        let failed = line.starts_with("Failed");
        list = list.child(fixed_label(
            &fit_text(line, FS_BODY, inner, false),
            FS_BODY,
            if failed { red() } else { fg_body() },
            20.0,
        ));
    }
    blocks.push((list, height));
    blocks.push(footer(vec![dialog_button(
        state,
        "cleanup.done",
        &tr("cleanup.close"),
        ButtonKind::Primary,
        true,
        |s: &mut State| s.close_nav_overlay(),
    )]));
}

// ---- quick commands --------------------------------------------------------------------------

const QUICK_ROW_H: f32 = 32.0;
const QUICK_VISIBLE: usize = 5;

fn quick_manage_dialog(state: &State, view: &QuickManageView, width: f32, height: f32) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    blocks.push(title_block(
        &tr("quick.title"),
        &tr("quick.description"),
        inner,
    ));
    let first = view.cursor.saturating_sub(QUICK_VISIBLE - 1);
    let shown: Vec<(usize, &crate::state::QuickCommand)> = view
        .commands
        .iter()
        .enumerate()
        .skip(first)
        .take(QUICK_VISIBLE)
        .collect();
    let list_h = QUICK_ROW_H * shown.len().max(1) as f32;
    let mut list = col()
        .key("quick.list")
        .role("list")
        .label(tr("quick.saved_list"))
        .size(Size::Grow(1.0), Size::Fixed(list_h))
        .gap(0.0);
    if shown.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
                .align(Align::Center)
                .padding(Edges::xy(8.0, 0.0))
                .child(fixed_label(&tr("quick.empty"), FS_BODY, muted(), 18.0)),
        );
    }
    for &(index, saved) in &shown {
        list = list.child(quick_row(state, view, index, saved, inner));
    }
    blocks.push((list, list_h));
    let label_focus = view.focus == QuickField::Label;
    let label_label = tr("quick.label");
    blocks.push(labelled_field(
        &label_label,
        "quick.label",
        field_text(
            state,
            "quick.label",
            &tr("quick.label_placeholder"),
            label_focus,
            inner - 26.0,
        ),
        label_focus,
        FIELD_H,
        |s: &mut State| s.quick_manage_focus(QuickField::Label),
    ));
    let command_focus = view.focus == QuickField::Command;
    let command_label = tr("quick.command");
    blocks.push(labelled_field(
        &command_label,
        "quick.command",
        field_text(
            state,
            "quick.command",
            &tr("quick.command_placeholder"),
            command_focus,
            inner - 26.0,
        ),
        command_focus,
        FIELD_H,
        |s: &mut State| s.quick_manage_focus(QuickField::Command),
    ));
    let option_button = |key: &str, label: String, active: bool, on: bool| {
        row()
            .button(key, label.clone())
            .checked(on)
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .radius(RADIUS_SM)
            .fill(if on {
                t().accent
            } else if active {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .border(over(t().border, t().panel_surface), 1.0)
            .center()
            .child(
                El::text(
                    label,
                    FS_SMALL,
                    if on { t().accent_foreground } else { fg_body() },
                )
                .size(Size::Grow(1.0), Size::Fixed(16.0)),
            )
    };
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .gap(6.0)
            .align(Align::Center)
            .child(
                option_button(
                    "quick.scope",
                    {
                        let scope = if view.scope == crate::state::QuickScope::Global {
                            tr("quick.scope_global")
                        } else {
                            tr("quick.scope_workspace")
                        };
                        tr("quick.scope_value").replace("{scope}", &scope)
                    },
                    view.focus == QuickField::Label,
                    false,
                )
                .on_press(|s: &mut State| s.quick_manage_toggle_scope()),
            )
            .child(
                option_button(
                    "quick.action",
                    if view.action == crate::state::QuickAction::AgentPrompt {
                        tr("quick.action_agent")
                    } else {
                        tr("quick.action_command")
                    },
                    view.focus == QuickField::Label,
                    false,
                )
                .on_press(|s: &mut State| s.quick_manage_toggle_action()),
            ),
        26.0,
    ));
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .gap(6.0)
            .align(Align::Center)
            .child(
                option_button(
                    "quick.newtab",
                    if view.new_tab {
                        tr("quick.run_new_tab")
                    } else {
                        tr("quick.run_current")
                    },
                    view.focus == QuickField::Label,
                    view.new_tab,
                )
                .on_press(|s: &mut State| s.quick_manage_toggle_new_tab()),
            )
            .then_if(
                view.action == crate::state::QuickAction::AgentPrompt,
                |row_el| {
                    let agent = if view.agent.is_empty() {
                        tr("quick.agent_default")
                    } else {
                        view.agent.clone()
                    };
                    row_el.child(
                        option_button(
                            "quick.agent",
                            tr("quick.agent_value").replace("{agent}", &agent),
                            view.focus == QuickField::Label,
                            false,
                        )
                        .on_press(|s: &mut State| {
                            s.quick_manage_set_agent(
                                if s.quick_manage_view().is_some_and(|view| {
                                    view.agent.is_empty() || view.agent == "claude"
                                }) {
                                    "codex"
                                } else {
                                    ""
                                },
                            );
                        }),
                    )
                },
            ),
        26.0,
    ));
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(24.0))
            .gap(12.0)
            .align(Align::Center)
            .radius(RADIUS_SM)
            .border(
                if view.focus == QuickField::Enter {
                    over(t().ring, t().panel_surface)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .padding(Edges::xy(4.0, 0.0))
            .child(switch_control(
                state,
                "quick.enter",
                &tr("quick.enter"),
                view.enter,
                |s: &mut State, _on| s.quick_manage_toggle_enter(),
            ))
            .child(fixed_label_medium(
                &tr("quick.enter"),
                FS_SMALL,
                fg_body(),
                16.0,
            )),
        24.0,
    ));
    if let Some(message) = view.error.as_deref() {
        blocks.push(error_block(message, inner));
    }
    blocks.push(footer(vec![
        dialog_button(
            state,
            "quick.close",
            &tr("cleanup.close"),
            ButtonKind::Ghost,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ),
        dialog_button(
            state,
            "quick.add",
            &tr("quick.add"),
            ButtonKind::Primary,
            true,
            |s: &mut State| s.add_quick_command(),
        ),
    ]));
    let (body, panel_h) = stack(panel("quick.panel"), blocks);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let list_h = QUICK_ROW_H * view.commands.len().max(1) as f32;
    let mut heights = vec![
        44.0,
        list_h,
        LABEL_H + 6.0 + FIELD_H,
        LABEL_H + 6.0 + FIELD_H,
        26.0,
        26.0,
        24.0,
    ];
    if view.error.is_some() {
        heights.push(32.0);
    }
    heights.push(BUTTON_H);
    let w = inner - 26.0;
    report_dialog_field(state, "quick.label", left, top, block_y(&heights, 2), w);
    report_dialog_field(state, "quick.command", left, top, block_y(&heights, 3), w);
    dialog_frame(
        "quick.scrim",
        &tr("quick.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

fn quick_row(
    state: &State,
    view: &QuickManageView,
    index: usize,
    saved: &crate::state::QuickCommand,
    inner: f32,
) -> El {
    let selected = view.focus == QuickField::List && view.cursor == index;
    let key = format!("quick.remove.{index}");
    let label = fit_text(&saved.label, FS_BODY, inner * 0.3, true);
    let command = if saved.command.contains('\n') {
        fit_text(
            &saved.command.replace('\n', " ↵ "),
            FS_CAPTION,
            inner * 0.5,
            false,
        )
    } else {
        fit_text(&saved.command, FS_CAPTION, inner * 0.5, false)
    };
    row()
        .role("listitem")
        .label(format!("{} — {}", saved.label, saved.command))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 4.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .fill(if selected {
            fg_u8(23)
        } else {
            Color::TRANSPARENT
        })
        .child(El::icon(nav_icons::ZAP, 13.0, muted()))
        .child(fixed_label_semibold(&label, FS_BODY, fg_text(), 18.0))
        .child(fixed_label(&command, FS_CAPTION, muted(), 16.0))
        .child(spacer())
        .then_if(saved.enter, |r| {
            r.child(fixed_label("↵", FS_CAPTION, dim(), 16.0))
        })
        .child(ghost_svg_button(
            state,
            icons::svg(AppIcon::Close),
            key,
            tr_args("quick.remove_aria", &[("label", Arg::Str(&saved.label))]),
            12.0,
            false,
            move |s: &mut State| s.remove_quick_command(index),
        ))
}
