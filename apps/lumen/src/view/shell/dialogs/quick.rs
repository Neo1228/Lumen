//! The quick commands manager.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_TINT, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_SMALL, ICON_MD, ICON_SM,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, edges,
};
use crate::view::widgets::inline_empty;

// ---- quick commands --------------------------------------------------------------------------

pub(super) const QUICK_ROW_H: f32 = CONTROL_LARGE;

pub(super) const QUICK_VISIBLE: usize = 5;

pub(super) fn quick_manage_dialog(
    state: &State,
    view: &QuickManageView,
    width: f32,
    height: f32,
) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    blocks.push(title_block(
        &tr("quick.title"),
        &tr("quick.description"),
        inner,
    ));
    blocks.push(saved_command_list(state, view, inner));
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
        crate::view::widgets::press::Pressable::new(key, label.clone())
            .frame(row())
            .checked(on)
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .radius(RADIUS_SM)
            .fill(if on {
                t().selected
            } else if active {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .border(over(t().border, t().surface_raised), 1.0)
            .center()
            .child(fixed_label(
                &label,
                FS_SMALL,
                if on { t().text } else { fg_body() },
                LINE_H_SMALL,
            ))
    };
    use crate::state::QuickAction;
    blocks.push(scope_and_kind_row(state, view, inner));
    let half = (inner - 6.0) / 2.0;
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .gap(SPACE_SM)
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
                .hover_wash(state)
                .on_press(|s: &mut State| s.quick_manage_toggle_new_tab()),
            )
            .then_if(view.action == QuickAction::AgentPrompt, |row_el| {
                let agent = if view.agent.is_empty() {
                    tr("quick.agent_default")
                } else {
                    view.agent.clone()
                };
                let label = tr_args("quick.agent_value", &[("agent", Arg::Str(&agent))]);
                row_el.child(crate::view::settings::select::menu_button(
                    state,
                    "quick.agent",
                    &label,
                    &label,
                    half,
                ))
            }),
        CONTROL_COMPACT,
    ));
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .gap(SPACE_LG)
            .align(Align::Center)
            .radius(RADIUS_SM)
            .border(
                if view.focus == QuickField::Enter {
                    over(t().ring, t().surface_raised)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .padding(Edges::xy(SPACE_XS, 0.0))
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
                LINE_H_SMALL,
            )),
        24.0,
    ));
    if let Some(message) = view.error.as_deref() {
        blocks.push(nav_error(message, inner));
    }
    blocks.push(footer(vec![
        footer_button(
            state,
            "quick.close",
            &tr("cleanup.close"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ),
        footer_button(
            state,
            "quick.add",
            &tr("quick.add"),
            ButtonVariant::Primary,
            true,
            |s: &mut State| s.add_quick_command(),
        ),
    ]));
    let (body, panel_h) = stack(panel("quick.panel"), blocks);
    let Fitted {
        panel: body,
        panel_h,
        offset,
    } = fit_panel(state, "quick", body, panel_w, panel_h, height, (1, 1));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let list_h = QUICK_ROW_H * view.commands.len().max(1) as f32;
    let mut heights = vec![
        TITLE_BLOCK_H_PX,
        list_h,
        LABEL_H + SPACE_XS + FIELD_H,
        LABEL_H + SPACE_XS + FIELD_H,
        CONTROL_COMPACT,
        CONTROL_COMPACT,
        24.0,
    ];
    if view.error.is_some() {
        heights.push(32.0);
    }
    heights.push(BUTTON_H);
    let w = inner - 26.0;
    let field_top = top - offset;
    report_dialog_field(
        state,
        "quick.label",
        left,
        field_top,
        block_y(&heights, 2),
        w,
    );
    report_dialog_field(
        state,
        "quick.command",
        left,
        field_top,
        block_y(&heights, 3),
        w,
    );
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

/// The saved commands around the cursor, with the block height.
fn saved_command_list(state: &State, view: &QuickManageView, inner: f32) -> (El, f32) {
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
                .child(inline_empty(&tr("quick.empty"), "", inner)),
        );
    }
    for &(index, saved) in &shown {
        list = list.child(quick_row(state, view, index, saved, inner));
    }
    (list, list_h)
}

/// The two segmented controls: where the command is saved and what it runs.
fn scope_and_kind_row(state: &State, view: &QuickManageView, inner: f32) -> (El, f32) {
    use crate::state::{QuickAction, QuickScope};
    let workspace = view.scope != QuickScope::Global;
    let agent = view.action == QuickAction::AgentPrompt;
    let half = (inner - 6.0) / 2.0;
    let scope_global = tr("quick.scope_global");
    let scope_workspace = tr("quick.scope_workspace");
    let kind_command = tr("quick.action_command");
    let kind_agent = tr("quick.action_agent");
    let scopes = [
        (scope_global.as_str(), "global", !workspace, false),
        (scope_workspace.as_str(), "workspace", workspace, true),
    ];
    let kinds = [
        (kind_command.as_str(), "command", !agent, false),
        (kind_agent.as_str(), "agent", agent, true),
    ];
    let segments_h = crate::view::widgets::segment_group_height(&scopes, half, true).max(
        crate::view::widgets::segment_group_height(&kinds, half, true),
    );
    (
        row()
            .size(Size::Grow(1.0), Size::Fixed(segments_h))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(crate::view::widgets::segment_group(
                state,
                &tr("ui_polish.quick_scope"),
                &scopes,
                half,
                "quick.scope.",
                true,
                |s: &mut State, workspace| {
                    let now = s
                        .quick_manage_view()
                        .is_some_and(|v| v.scope != QuickScope::Global);
                    if now != workspace {
                        s.quick_manage_toggle_scope();
                    }
                },
            ))
            .child(crate::view::widgets::segment_group(
                state,
                &tr("ui_polish.quick_type"),
                &kinds,
                half,
                "quick.action.",
                true,
                |s: &mut State, agent| {
                    let now = s
                        .quick_manage_view()
                        .is_some_and(|v| v.action == QuickAction::AgentPrompt);
                    if now != agent {
                        s.quick_manage_toggle_action();
                    }
                },
            )),
        segments_h,
    )
}

pub(super) fn quick_row(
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
            FS_SMALL,
            inner * 0.5,
            false,
        )
    } else {
        fit_text(&saved.command, FS_SMALL, inner * 0.5, false)
    };
    row()
        .role("listitem")
        .label(format!("{} — {}", saved.label, saved.command))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_XS, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .fill(if selected {
            fg_u8(ALPHA_TINT)
        } else {
            Color::TRANSPARENT
        })
        .child(El::icon(nav_icons::ZAP, ICON_MD, muted()))
        .child(fixed_label_semibold(
            &label,
            FS_BODY,
            fg_text(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(&command, FS_SMALL, muted(), LINE_H_SMALL))
        .child(spacer())
        .then_if(saved.enter, |r| {
            r.child(fixed_label("↵", FS_SMALL, dim(), LINE_H_SMALL))
        })
        .child(ghost_svg_button(
            state,
            icons::svg(AppIcon::Close),
            key,
            tr_args("quick.remove_aria", &[("label", Arg::Str(&saved.label))]),
            ICON_SM,
            false,
            move |s: &mut State| s.remove_quick_command(index),
        ))
}
