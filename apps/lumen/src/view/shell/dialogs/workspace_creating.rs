//! The progress of a workspace being created.

use super::*;
use crate::theme_tokens::SPACE_MD;
use crate::view::theme::ICON_MD;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL, SPACE_3XL, SPACE_LG};
use crate::view::theme::{CONTROL};

// ---- new workspace ---------------------------------------------------------------------------

pub(in super::super) const NEW_W: f32 = 512.0;

pub(in super::super) const NEW_PAD: f32 = SPACE_3XL;

pub(super) const NEW_GAP: f32 = SPACE_LG;

pub(super) fn compact_panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(NEW_PAD))
        .gap(NEW_GAP)
}

/// Stack `blocks` (element, height) into a panel with `gap` and `pad`, returning it and its total
/// height.
pub(super) fn stack_with_gap(
    mut panel_el: El,
    blocks: Vec<(El, f32)>,
    gap: f32,
    pad: f32,
) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * pad + content + gap * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

pub(in super::super) fn new_workspace_creating(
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
            .size(Size::Grow(1.0), Size::Fixed(CONTROL))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(crate::view::widgets::loading_spinner(ICON_MD, cyan()))
            .child(fixed_label(&progress, FS_BODY, fg_body(), LINE_H_BODY)),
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
        .fill(t().surface)
        .border(over(t().border_raised, t().surface_raised), 1.0)
        .padding(Edges::all(SPACE_MD));
    if view.log.is_empty() {
        output = output.child(fixed_label(
            &tr("newws.waiting_output"),
            FS_SMALL,
            dim(),
            LINE_H_SMALL,
        ));
    }
    for line in &view.log {
        let shown = fit_text(line, FS_SMALL, inner - 18.0, false);
        output = output.child(fixed_label(&shown, FS_SMALL, muted(), LINE_H_SMALL));
    }
    blocks.push((output, log_h));
    let cancel_label = if view.cancelling {
        tr("newws.cancelling")
    } else {
        tr("newws.cancel_setup")
    };
    let (line, h) = footer(vec![
        footer_button(
            state,
            "newws.cancel",
            &cancel_label,
            ButtonVariant::Outline,
            !view.cancelling,
            |s: &mut State| s.cancel_new_workspace_setup(),
        ),
        footer_button(
            state,
            "newws.create",
            &tr("newws.creating"),
            ButtonVariant::Primary,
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
