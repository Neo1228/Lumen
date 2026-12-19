//! The workspace dialogs: new workspace, cleanup and quick commands. They use a modal
//! surface (`rounded-lg border p-6 gap-4`, `sm:max-w-lg`) over the same dim
//! scrim as the pickers, with a title, a muted description, fields and a footer of buttons.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    CleanupPhase, CleanupRowView, CleanupView, CreateField, EvidenceTone, FieldBox, NavOverlay,
    NewWorkspaceView, QuickField, QuickManageView,
};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, LINE_H_BODY, RADIUS_MD, RADIUS_SM,
    SCRIM_ALPHA, cyan, dim, edges, fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_svg_button,
    is_hovered, modal_overlay, scrim, spacer, switch_control,
};

const DIALOG_PAD: f32 = 24.0;
const DIALOG_GAP: f32 = 16.0;
const FIELD_H: f32 = 36.0;
const LABEL_H: f32 = 16.0;
const BUTTON_H: f32 = 32.0;
/// Dialog title: 18px semibold on a 22px line above an 18px description (`ui/dialog.tsx`).
const TITLE_FS_PX: f32 = 18.0;
const TITLE_LINE_H_PX: f32 = 24.0;
const TITLE_BLOCK_H_PX: f32 = 46.0;

/// The open workspace dialog, as an overlay over the whole window.
pub(in crate::view) fn nav_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::NewWorkspace => {
            let view = state.new_workspace_view()?;
            Some(new_workspace_dialog(state, &view, width, height))
        }
        NavOverlay::Cleanup => {
            let view = state.cleanup_view()?;
            Some(cleanup_dialog(state, &view, width, height))
        }
        NavOverlay::QuickManage => {
            let view = state.quick_manage_view()?;
            Some(quick_manage_dialog(state, &view, width, height))
        }
        NavOverlay::Board => crate::view::shell::board::board_dialog(state, width, height),
        NavOverlay::None | NavOverlay::QuickMenu | NavOverlay::Ports => None,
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
    let panel = body
        .role("dialog")
        .label(label.to_owned())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top);
    modal_overlay(width, height, scrim_el, panel)
}

/// The panel surface: `rounded-lg border border-floating-border` with `p-6` and `gap-4`.
fn panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
}

fn title_block(title: &str, description: &str, width: f32) -> (El, f32) {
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
fn stack(mut panel_el: El, blocks: Vec<(El, f32)>) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * DIALOG_PAD + content + DIALOG_GAP * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

/// Shared single-line field body. The dialog reports its box once the panel origin is known.
fn field_text(state: &State, key: &str, placeholder: &str, focused: bool, max_w: f32) -> El {
    let Some(field) = state.field_by_key(key) else {
        return row().size(Size::Grow(1.0), Size::Fixed(18.0));
    };
    single_line_body(
        state,
        key,
        field,
        focused,
        placeholder,
        max_w,
        FieldLook::body(if field.is_empty() { dim() } else { fg_text() }),
        None,
    )
}

/// Report the text origin of a labelled dialog field at `block_y` inside the panel.
fn report_dialog_field(state: &State, key: &str, left: f32, top: f32, block_y: f32, width: f32) {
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

fn block_y(heights: &[f32], index: usize) -> f32 {
    let content: f32 = heights.iter().take(index).sum();
    DIALOG_PAD + 1.0 + content + DIALOG_GAP * index as f32
}

/// A labelled input box: 16px label, 36px bordered field (`h-9 rounded-md border`).
fn labelled_field(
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
enum ButtonKind {
    Primary,
    Destructive,
    Ghost,
}

/// `ui/button.tsx` `size="sm"`: `h-8 px-3 text-xs`.
fn dialog_button(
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

fn footer(buttons: Vec<El>) -> (El, f32) {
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

fn error_block(message: &str, width: f32) -> (El, f32) {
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

const NEW_W: f32 = 560.0;
const NEW_PAD: f32 = 20.0;
const NEW_GAP: f32 = 10.0;
const COMPACT_ROW_H: f32 = 36.0;
const COMPACT_FIELD_H: f32 = 32.0;
const COMPACT_LABEL_W: f32 = 112.0;

fn compact_block_y(heights: &[f32], index: usize) -> f32 {
    let content: f32 = heights.iter().take(index).sum();
    NEW_PAD + 1.0 + content + NEW_GAP * index as f32
}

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

/// A 36px row with a 112px label on the left and a 32px field on the right.
fn compact_field_row(
    label: &str,
    key: &str,
    body: El,
    focused: bool,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let border = if focused { t().ring } else { t().input };
    let field = row()
        .button(key, label.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(COMPACT_FIELD_H))
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(border, t().background), 1.0)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(1.0)
        .on_press(press)
        .child(body);
    (
        row()
            .size(Size::Grow(1.0), Size::Fixed(COMPACT_ROW_H))
            .gap(8.0)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(COMPACT_LABEL_W), Size::Fixed(16.0))
                    .align(Align::Center)
                    .child(fixed_label_medium(label, FS_SMALL, fg_body(), 16.0)),
            )
            .child(field),
        COMPACT_ROW_H,
    )
}

/// Report the text origin of a compact dialog field at `block_y` inside the panel.
fn report_compact_field(state: &State, key: &str, left: f32, top: f32, block_y: f32, width: f32) {
    state.report_field_box(
        key,
        FieldBox {
            x: left + NEW_PAD + COMPACT_LABEL_W + 8.0 + 1.0 + 10.0,
            y: top + block_y + (COMPACT_ROW_H - 18.0) / 2.0,
            w: width,
            h: 18.0,
            font: FS_BODY,
        },
    );
}

fn small_inline_button(
    state: &State,
    key: &str,
    label: &str,
    enabled: bool,
    checked: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && enabled;
    let width = (text_width_px(label, FS_TINY, false) + 20.0).ceil();
    let mut button = row()
        .button(key, label.to_owned())
        .checked(checked)
        .size(Size::Fixed(width), Size::Fixed(COMPACT_FIELD_H))
        .radius(RADIUS_SM)
        .fill(if checked {
            over(
                Color::rgba(t().primary.r, t().primary.g, t().primary.b, 34),
                t().background,
            )
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .border(
            over(
                if checked { t().primary } else { t().input },
                t().background,
            ),
            1.0,
        )
        .center()
        .child(fixed_label(
            label,
            FS_TINY,
            if !enabled {
                dim()
            } else if checked {
                fg_text()
            } else {
                muted()
            },
            16.0,
        ));
    if enabled {
        button = button.on_press(press);
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}

fn new_workspace_dialog(state: &State, view: &NewWorkspaceView, width: f32, height: f32) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    let inner = panel_w - 2.0 * NEW_PAD - 2.0;
    if view.creating {
        return new_workspace_creating(state, view, panel_w, inner, width, height);
    }
    let body_w = (inner - COMPACT_LABEL_W - 8.0 - 22.0).max(80.0);
    let base_w = (body_w - 88.0).max(60.0);
    let link_w = (body_w - 78.0).max(60.0);
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let mut heights: Vec<f32> = Vec::new();
    let push = |blocks: &mut Vec<(El, f32)>, heights: &mut Vec<f32>, el: El, h: f32| {
        blocks.push((el, h));
        heights.push(h);
    };
    push(
        &mut blocks,
        &mut heights,
        title_block(&tr("newws.title"), &tr("newws.description"), inner).0,
        TITLE_BLOCK_H_PX,
    );
    // Repository
    push(
        &mut blocks,
        &mut heights,
        repo_field(view, inner),
        COMPACT_ROW_H,
    );
    // Link issue or PR
    let link_focus = view.focus == CreateField::Link;
    let fetch_label = if view.linking {
        "…".to_owned()
    } else {
        tr("newws.fetch")
    };
    let link_field = field_text(
        state,
        "newws.link",
        &tr("newws.link_placeholder"),
        link_focus,
        link_w,
    );
    let link_body = row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(8.0)
        .align(Align::Center)
        .child(link_field)
        .child(small_inline_button(
            state,
            "newws.link.fetch",
            &fetch_label,
            !view.linking && !view.link.is_empty(),
            view.link_status.is_some(),
            |s: &mut State| s.new_workspace_lookup_link(),
        ));
    push(
        &mut blocks,
        &mut heights,
        compact_field_row(
            &tr("newws.link_label"),
            "newws.link",
            link_body,
            link_focus,
            |s: &mut State| s.new_workspace_focus(CreateField::Link),
        )
        .0,
        COMPACT_ROW_H,
    );
    let link_idx = heights.len() - 1;
    let mut link_note = view.link_status.clone().or_else(|| view.link_error.clone());
    if view.linking {
        link_note = Some(tr("newws.looking_up"));
    }
    if let Some(note) = link_note {
        let failed = view.link_error.is_some();
        let text = fit_text(&note, FS_CAPTION, inner - 120.0, false);
        push(
            &mut blocks,
            &mut heights,
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .padding(edges(COMPACT_LABEL_W + 8.0, 0.0, 0.0, 0.0))
                .child(fixed_label(
                    &text,
                    FS_CAPTION,
                    if failed { red() } else { green() },
                    16.0,
                )),
            16.0,
        );
    }
    // Name
    let name_focus = view.focus == CreateField::Name;
    push(
        &mut blocks,
        &mut heights,
        compact_field_row(
            &tr("newws.name"),
            "newws.name",
            field_text(
                state,
                "newws.name",
                &tr("newws.name_placeholder"),
                name_focus,
                body_w,
            ),
            name_focus,
            |s: &mut State| s.new_workspace_focus(CreateField::Name),
        )
        .0,
        COMPACT_ROW_H,
    );
    let name_idx = heights.len() - 1;
    // Base branch with a fetch toggle
    let base_focus = view.focus == CreateField::Base;
    let base_label = if view.branch_count > 1 {
        tr_args(
            "newws.base_choose_short",
            &[("count", Arg::Usize(view.branch_count))],
        )
    } else {
        tr("newws.base")
    };
    let base_body = row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(6.0)
        .align(Align::Center)
        .child(field_text(state, "newws.base", "main", base_focus, base_w))
        .child(small_inline_button(
            state,
            "newws.fetch",
            &tr("newws.fetch"),
            true,
            view.fetch_base,
            |s: &mut State| s.new_workspace_toggle_fetch(),
        ));
    push(
        &mut blocks,
        &mut heights,
        compact_field_row(
            &base_label,
            "newws.base",
            base_body,
            base_focus,
            |s: &mut State| s.new_workspace_focus(CreateField::Base),
        )
        .0,
        COMPACT_ROW_H,
    );
    let base_idx = heights.len() - 1;
    // Prompt
    let prompt_focus = view.focus == CreateField::Prompt;
    push(
        &mut blocks,
        &mut heights,
        compact_field_row(
            &tr("newws.prompt_short"),
            "newws.prompt",
            field_text(
                state,
                "newws.prompt",
                &tr("newws.prompt_placeholder"),
                prompt_focus,
                body_w,
            ),
            prompt_focus,
            |s: &mut State| s.new_workspace_focus(CreateField::Prompt),
        )
        .0,
        COMPACT_ROW_H,
    );
    let prompt_idx = heights.len() - 1;
    // Prompt queue
    let queue_focus = view.focus == CreateField::Queue;
    let queue_body = row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(8.0)
        .align(Align::Center)
        .child(field_text(
            state,
            "newws.queue",
            &tr("newws.queue_placeholder"),
            queue_focus,
            body_w,
        ));
    push(
        &mut blocks,
        &mut heights,
        compact_field_row(
            &tr("newws.queue_label"),
            "newws.queue",
            queue_body,
            queue_focus,
            |s: &mut State| s.new_workspace_focus(CreateField::Queue),
        )
        .0,
        COMPACT_ROW_H,
    );
    let queue_idx = heights.len() - 1;
    let queue_text = if view.queued.is_empty() {
        tr("newws.queue_empty")
    } else {
        let listed: Vec<String> = view
            .queued
            .iter()
            .enumerate()
            .map(|(i, prompt)| format!("{}. {}", i + 1, prompt.replace('\n', " ")))
            .collect();
        tr_args(
            "newws.queue_summary",
            &[
                ("n", Arg::Usize(view.queued.len())),
                ("list", Arg::Str(&listed.join("  "))),
            ],
        )
    };
    let queue_text = fit_text(
        &queue_text,
        FS_CAPTION,
        inner - COMPACT_LABEL_W - 8.0,
        false,
    );
    push(
        &mut blocks,
        &mut heights,
        row()
            .size(Size::Grow(1.0), Size::Fixed(16.0))
            .padding(edges(COMPACT_LABEL_W + 8.0, 0.0, 0.0, 0.0))
            .child(fixed_label(&queue_text, FS_CAPTION, muted(), 16.0)),
        16.0,
    );
    // Sparse checkout preset
    let sparse_focus = view.focus == CreateField::Sparse;
    let preset_detail = if view.preset_count > 0 {
        tr_args(
            "newws.sparse_choose",
            &[("name", Arg::Str(&view.preset_label))],
        )
    } else {
        tr_args("newws.sparse", &[("name", Arg::Str(&view.preset_label))])
    };
    let preset_detail = fit_text(&preset_detail, FS_CAPTION, inner - 24.0, false);
    push(
        &mut blocks,
        &mut heights,
        row()
            .button("newws.sparse", tr("newws.sparse_preset"))
            .size(Size::Grow(1.0), Size::Fixed(30.0))
            .radius(RADIUS_SM)
            .border(
                if sparse_focus {
                    over(t().ring, t().panel_surface)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .padding(Edges::xy(4.0, 0.0))
            .align(Align::Center)
            .on_press(|s: &mut State| {
                s.new_workspace_focus(CreateField::Sparse);
                s.new_workspace_cycle_sparse(1);
            })
            .child(fixed_label(&preset_detail, FS_CAPTION, muted(), 16.0)),
        30.0,
    );
    // Setup switch
    push(
        &mut blocks,
        &mut heights,
        setup_row(state, view, inner),
        COMPACT_ROW_H,
    );
    // Preview line
    push(&mut blocks, &mut heights, preview_line(view, inner), 16.0);
    if let Some(message) = view.error.as_deref() {
        let (block, h) = error_block(message, inner);
        push(&mut blocks, &mut heights, block, h);
    }
    let can_create = view.problem.is_none();
    let buttons = vec![
        dialog_button(
            state,
            "newws.cancel",
            &tr("common.cancel"),
            ButtonKind::Ghost,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ),
        dialog_button(
            state,
            "newws.create",
            &tr("newws.create"),
            ButtonKind::Primary,
            can_create,
            |s: &mut State| s.submit_new_workspace(),
        ),
    ];
    let (line, h) = footer(buttons);
    push(&mut blocks, &mut heights, line, h);
    let (body, panel_h) = stack_with_gap(compact_panel("newws.panel"), blocks, NEW_GAP, NEW_PAD);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    report_compact_field(
        state,
        "newws.link",
        left,
        top,
        compact_block_y(&heights, link_idx),
        link_w,
    );
    report_compact_field(
        state,
        "newws.name",
        left,
        top,
        compact_block_y(&heights, name_idx),
        body_w,
    );
    report_compact_field(
        state,
        "newws.base",
        left,
        top,
        compact_block_y(&heights, base_idx),
        base_w,
    );
    report_compact_field(
        state,
        "newws.prompt",
        left,
        top,
        compact_block_y(&heights, prompt_idx),
        body_w,
    );
    report_compact_field(
        state,
        "newws.queue",
        left,
        top,
        compact_block_y(&heights, queue_idx),
        body_w,
    );
    dialog_frame(
        "newws.scrim",
        &tr("newws.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

fn new_workspace_creating(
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
            .child(El::icon(nav_icons::LOADER, 14.0, cyan()))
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

fn repo_field(view: &NewWorkspaceView, inner: f32) -> El {
    let focused = view.focus == CreateField::Repo;
    let name = view.repo_name.clone();
    let path = fit_text(&view.repo_path, FS_CAPTION, (inner * 0.5).max(80.0), false);
    let mut body = row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Folder), 14.0, muted()))
        .child(fixed_label_medium(&name, FS_BODY, fg_text(), 18.0))
        .child(fixed_label(&path, FS_CAPTION, dim(), 16.0))
        .child(spacer());
    if view.repo_count > 1 {
        body = body.child(fixed_label(
            &tr_args(
                "newws.repositories",
                &[("count", Arg::Usize(view.repo_count))],
            ),
            FS_TINY,
            muted(),
            16.0,
        ));
    }
    compact_field_row(
        &tr("newws.repository"),
        "newws.repo",
        body,
        focused,
        |s: &mut State| {
            s.new_workspace_focus(CreateField::Repo);
            s.new_workspace_cycle_repo(1);
        },
    )
    .0
}

fn setup_row(state: &State, view: &NewWorkspaceView, inner: f32) -> El {
    let mut parts = Vec::new();
    if view.include_entries > 0 {
        parts.push(tr_args(
            "newws.setup_include",
            &[("n", Arg::Usize(view.include_entries))],
        ));
    }
    if view.include_globs > 0 {
        parts.push(tr_args(
            "newws.setup_globs",
            &[("n", Arg::Usize(view.include_globs))],
        ));
    }
    if view.hook_commands > 0 {
        parts.push(tr_args(
            "newws.setup_hooks",
            &[("hooks", Arg::Usize(view.hook_commands))],
        ));
    }
    if view.setup_script {
        parts.push(if view.script_trusted {
            tr("newws.setup_script_trusted")
        } else {
            tr("newws.setup_script_untrusted")
        });
    }
    let detail = if parts.is_empty() {
        tr("newws.setup_none_all")
    } else {
        parts.join(" · ")
    };
    let detail = fit_text(&detail, FS_CAPTION, inner - 32.0 - 12.0, false);
    let enabled = view.include_entries
        + view.include_globs
        + view.hook_commands
        + usize::from(view.setup_script && view.script_trusted)
        > 0;
    let focused = view.focus == CreateField::Setup;
    row()
        .size(Size::Grow(1.0), Size::Fixed(COMPACT_ROW_H))
        .gap(12.0)
        .align(Align::Center)
        .radius(RADIUS_SM)
        .border(
            if focused {
                over(t().ring, t().panel_surface)
            } else {
                Color::TRANSPARENT
            },
            1.0,
        )
        .padding(Edges::xy(4.0, 0.0))
        .child(switch_control(
            state,
            "newws.setup",
            &tr("newws.run_setup"),
            view.run_setup && enabled,
            |s: &mut State, _on| s.new_workspace_toggle_setup(),
        ))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .gap(0.0)
                .child(fixed_label_medium(
                    &tr("newws.run_setup"),
                    FS_SMALL,
                    fg_body(),
                    16.0,
                ))
                .child(fixed_label(&detail, FS_CAPTION, muted(), 16.0)),
        )
}

fn preview_line(view: &NewWorkspaceView, inner: f32) -> El {
    let text = if view.destination.is_empty() {
        tr("newws.preview_prompt")
    } else {
        tr_args(
            "newws.preview_branch",
            &[
                ("branch", Arg::Str(&view.branch)),
                ("destination", Arg::Str(&view.destination)),
            ],
        )
    };
    let text = fit_text(&text, FS_CAPTION, inner, false);
    row()
        .size(Size::Grow(1.0), Size::Fixed(16.0))
        .child(fixed_label(&text, FS_CAPTION, muted(), 16.0))
}

// ---- cleanup ---------------------------------------------------------------------------------

const CLEANUP_W: f32 = 640.0;
const CLEANUP_ROW_H: f32 = 52.0;

fn tone_color(tone: EvidenceTone) -> Color {
    match tone {
        EvidenceTone::Good => green(),
        EvidenceTone::Warn => yellow(),
        EvidenceTone::Neutral => muted(),
    }
}

/// A tick box (`ui/checkbox.tsx`: 16px, `rounded-[4px]`, primary when checked).
fn checkbox(checked: bool, disabled: bool) -> El {
    let mut boxed = row()
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .radius(4.0)
        .center();
    if checked {
        boxed = boxed.fill(t().primary).child(El::icon(
            icons::svg(AppIcon::Check),
            12.0,
            t().primary_foreground,
        ));
    } else {
        boxed = boxed.border(
            over(if disabled { dim() } else { muted() }, t().panel_surface),
            1.0,
        );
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
    let name = fit_text(&row_view.name, FS_BODY, inner * 0.4, true);
    let branch = fit_text(&row_view.branch, FS_CAPTION, inner * 0.4, false);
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
                    }),
            )
            .child(tags),
    );
    if pick {
        line = line.on_press(move |s: &mut State| s.cleanup_toggle_path(&path));
    }
    line
}

fn cleanup_dialog(state: &State, view: &CleanupView, width: f32, height: f32) -> El {
    let panel_w = CLEANUP_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    match view.phase {
        CleanupPhase::Pick => cleanup_pick(state, view, inner, &mut blocks),
        CleanupPhase::Confirm => cleanup_confirm(state, view, inner, &mut blocks),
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
                    .child(El::icon(nav_icons::LOADER, 14.0, cyan()))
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

fn cleanup_pick(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let description = if view.scanning {
        tr("cleanup.scanning")
    } else {
        tr("cleanup.description")
    };
    blocks.push(title_block(&tr("cleanup.title"), &description, inner));
    let mut list = col()
        .key("cleanup.list")
        .role("list")
        .label(tr("cleanup.removable_list"))
        .size(
            Size::Grow(1.0),
            Size::Fixed(CLEANUP_ROW_H * view.rows.len().max(1) as f32),
        )
        .gap(0.0);
    if view.rows.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CLEANUP_ROW_H))
                .align(Align::Center)
                .padding(Edges::xy(8.0, 0.0))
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
            inner,
            true,
        ));
    }
    let list_h = CLEANUP_ROW_H * view.rows.len().max(1) as f32;
    blocks.push((list, list_h));
    let summary = if view.selected == 0 {
        tr_args("cleanup.safe_summary", &[("safe", Arg::Usize(view.safe))])
    } else {
        tr_args(
            "cleanup.selected_summary",
            &[
                ("selected", Arg::Usize(view.selected)),
                ("safe", Arg::Usize(view.safe)),
            ],
        )
    };
    let remove_label = if view.selected == 0 {
        tr("cleanup.remove")
    } else {
        tr_args("cleanup.remove_n", &[("n", Arg::Usize(view.selected))])
    };
    let mut buttons = vec![
        row()
            .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(&summary, FS_SMALL, inner - 300.0, false),
                FS_SMALL,
                muted(),
                16.0,
            )),
    ];
    buttons.push(dialog_button(
        state,
        "cleanup.safe",
        &tr("cleanup.select_safe"),
        ButtonKind::Ghost,
        view.safe > 0,
        |s: &mut State| s.cleanup_select_safe(),
    ));
    buttons.push(dialog_button(
        state,
        "cleanup.close",
        &tr("cleanup.close"),
        ButtonKind::Ghost,
        true,
        |s: &mut State| s.close_nav_overlay(),
    ));
    buttons.push(dialog_button(
        state,
        "cleanup.review",
        &remove_label,
        ButtonKind::Destructive,
        view.selected > 0,
        |s: &mut State| s.cleanup_review(),
    ));
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
        .gap(8.0)
        .align(Align::Center);
    for button in buttons {
        line = line.child(button);
    }
    blocks.push((line, BUTTON_H));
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
