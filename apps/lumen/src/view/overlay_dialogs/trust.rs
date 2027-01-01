//! The folder trust dialog.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::theme::{
    CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_SM,
    ROW_DETAIL_H, yellow,
};

// ---- workspace trust ---------------------------------------------------------------

pub(super) const TRUST_ROW_H: f32 = ROW_DETAIL_H;

pub(super) const TRUST_LINE_H: f32 = LINE_H_SMALL;

/// Lines of one file shown on the trust screen; the rest is named, not drawn.
pub(super) const TRUST_MAX_LINES: usize = 40;

pub(super) fn trust_kind_label(kind: TrustKind) -> String {
    match kind {
        TrustKind::Hooks => tr("overlay.trust.hooks"),
        TrustKind::Mcp => tr("overlay.trust.mcp"),
        TrustKind::RepoSettings => tr("chat_agents.ux.trust.kind_repo"),
        TrustKind::Plugin => tr("chat_agents.ux.trust.kind_plugin"),
        TrustKind::Tasks => tr("chat_agents.ux.trust.kind_tasks"),
        TrustKind::Launch => tr("chat_agents.ux.trust.kind_launch"),
        TrustKind::GitHook => tr("chat_agents.ux.trust.kind_githook"),
        TrustKind::Envrc => tr("chat_agents.ux.trust.kind_envrc"),
        TrustKind::Devcontainer => tr("chat_agents.ux.trust.kind_devcontainer"),
        TrustKind::AgentConfig => tr("chat_agents.ux.trust.kind_agent"),
        TrustKind::Endpoint => tr("chat_agents.ux.trust.kind_endpoint"),
    }
}

pub(super) fn trust_gate_label(gate: TrustGate) -> String {
    match gate {
        TrustGate::AsksFirst => tr("chat_agents.ux.trust.gate_trust"),
        TrustGate::PluginSettings => tr("chat_agents.ux.trust.gate_plugins"),
        TrustGate::OnDemand => tr("chat_agents.ux.trust.gate_on_demand"),
        TrustGate::Git => tr("chat_agents.ux.trust.gate_git"),
        TrustGate::OtherTools => tr("chat_agents.ux.trust.gate_other"),
    }
}

/// One row (kind, path, who decides, change badge) with its contents below when open.
pub(super) fn trust_row(index: usize, item: &TrustItem, width: f32) -> (El, f32) {
    let badge = match item.change {
        TrustChange::New => Some((tr("chat_agents.ux.trust.change_new"), yellow())),
        TrustChange::Changed => Some((tr("chat_agents.ux.trust.change_changed"), yellow())),
        TrustChange::Removed => Some((tr("chat_agents.ux.trust.change_removed"), muted())),
        TrustChange::Unchanged => None,
    };
    let badge_w = badge.as_ref().map_or(0.0, |(text, _)| {
        text_width_px(text, FS_CAPTION, true).ceil() + 2.0
    });
    let text_w = width - 16.0 - badge_w - 8.0;
    let kind = trust_kind_label(item.kind);
    let heading = fit_text(&format!("{kind} · {}", item.path), FS_SMALL, text_w, true);
    let gate = fit_text(
        &trust_gate_label(item.kind.gate()),
        FS_CAPTION,
        text_w,
        false,
    );
    let mut header = row()
        .key(format!("trust.item.{index}"))
        .role("button")
        .label(heading.clone())
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(TRUST_ROW_H))
        .radius(RADIUS_SM)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.trust_toggle_item(index))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(2.0 * LINE_H_SMALL))
                .child(fixed_label_medium(
                    &heading,
                    FS_SMALL,
                    fg_text(),
                    LINE_H_SMALL,
                ))
                .child(fixed_label(&gate, FS_CAPTION, muted(), TRUST_LINE_H)),
        );
    if let Some((text, color)) = badge {
        header = header.child(fixed_label_semibold(&text, FS_CAPTION, color, TRUST_LINE_H));
    }
    let mut block = col().gap(SPACE_XS).child(header);
    let mut height = TRUST_ROW_H;
    if item.open && !item.preview.is_empty() {
        let mut lines = wrap_mono(&item.preview, FS_CAPTION, width - 24.0);
        if lines.len() > TRUST_MAX_LINES {
            lines.truncate(TRUST_MAX_LINES);
            lines.push("…".to_owned());
        }
        let box_h = lines.len() as f32 * TRUST_LINE_H + 8.0;
        let mut preview = col()
            .size(Size::Fixed(width), Size::Fixed(box_h))
            .fill(t().surface)
            .border(over(t().border_raised, t().surface), 1.0)
            .radius(RADIUS_SM)
            .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
            .gap(0.0);
        for line in lines {
            preview = preview.child(
                El::mono(line, FS_CAPTION, muted())
                    .size(Size::Fixed(width - 24.0), Size::Fixed(TRUST_LINE_H)),
            );
        }
        block = block.child(preview);
        height += 4.0 + box_h;
    }
    (block.size(Size::Fixed(width), Size::Fixed(height)), height)
}

pub(super) fn trust_overlay(
    state: &State,
    trust_state: &TrustState,
    width: f32,
    height: f32,
) -> El {
    let panel_w = (width - 48.0).clamp(360.0, 600.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD - 2.0;
    let granting = trust_state.needs_grant();
    let label = if granting {
        tr("overlay.trust.title")
    } else {
        tr("chat_agents.ux.trust.title_review")
    };
    let (intro_el, intro_h) = wrapped_lines(
        &tr("chat_agents.ux.trust.body"),
        FS_BODY,
        muted(),
        inner_w,
        LINE_H_BODY,
    );
    let workspace = fit_text(&trust_state.workspace, FS_CAPTION, inner_w - 16.0, false);
    let mut panel = dialog_surface("trust.dialog")
        .padding(Edges::all(PANEL_PAD))
        .gap(SPACE_MD)
        .child(title_line(&label, inner_w))
        .child(intro_el)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
                .radius(RADIUS_SM)
                .fill(t().surface)
                .border(over(t().border_raised, t().surface), 1.0)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .child(fixed_label(&workspace, FS_CAPTION, muted(), LINE_H_SMALL)),
        );
    let mut panel_h = 2.0 * PANEL_PAD + 2.0 + 24.0 + 8.0 + intro_h + 8.0 + 24.0 + 8.0 + BUTTON_H;
    for (index, item) in trust_state.items.iter().enumerate() {
        let (block, block_h) = trust_row(index, item, inner_w);
        panel = panel.child(block);
        panel_h += block_h + 8.0;
    }
    let cancel_focus = trust_state.focus == 0;
    let trust_focus = trust_state.focus == 1;
    let hint = if granting {
        fit_text(
            &tr("overlay.trust.hint"),
            FS_CAPTION,
            inner_w - 260.0,
            false,
        )
    } else {
        String::new()
    };
    let accept = if granting {
        tr("overlay.trust.trust")
    } else {
        tr("chat_agents.ux.trust.mark_reviewed")
    };
    panel = panel.child(footer_row(
        inner_w,
        vec![
            fixed_label(&hint, FS_CAPTION, dim(), LINE_H_SMALL),
            spacer(),
            dialog_button(
                state,
                "trust.cancel",
                &tr("overlay.trust.cancel"),
                ButtonTone::Outline,
                cancel_focus,
                |s: &mut State| s.trust_cancel(),
            ),
            dialog_button(
                state,
                "trust.accept",
                &accept,
                ButtonTone::Primary,
                trust_focus,
                |s: &mut State| s.trust_accept(),
            ),
        ],
    ));
    let fitted = fit_panel(state, "trust", panel, panel_w, panel_h, height, (3, 1));
    modal_frame(
        "trust.scrim",
        &label,
        fitted.panel,
        panel_w,
        fitted.panel_h,
        width,
        height,
        |s: &mut State| s.trust_cancel(),
    )
}
