//! The card shown when an agent's command fails.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_INNER, FS_CAPTION, FS_EMPHASIS, FS_SMALL, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, RADIUS_SM, SPACE_MD, SPACE_XL, over, red,
};
use crate::view::widgets::line_label;

/// Catalog id of the label for a failure kind.
fn kind_key(kind: crate::state::AgentFailureKind) -> &'static str {
    use crate::state::AgentFailureKind as K;
    match kind {
        K::CommandNotFound => "agents.failure.kind.command_not_found",
        K::PermissionDenied => "agents.failure.kind.permission_denied",
        K::MissingRuntime => "agents.failure.kind.missing_runtime",
        K::TrustPrompt => "agents.failure.kind.trust_prompt",
        K::Auth => "agents.failure.kind.auth",
        K::UsageLimit => "agents.failure.kind.usage_limit",
        K::Network => "agents.failure.kind.network",
        K::Crash => "agents.failure.kind.crash",
        K::Exited => "agents.failure.kind.exited",
    }
}

/// Label id and button width of a failure follow-up; `None` for actions the card shows
/// elsewhere (Retry has its own button, the homepage link lives in the catalog).
fn action_label(action: &crate::state::AgentFailureAction) -> Option<(&'static str, f32)> {
    use crate::state::AgentFailureAction as A;
    match action {
        A::Install(_) => Some(("agents.failure.action.install", 150.0)),
        A::SignIn(_) => Some(("agents.failure.action.sign_in", 74.0)),
        A::SignInSlash(_) => Some(("agents.failure.action.sign_in_slash", 110.0)),
        A::EnableFolderTrust => Some(("agents.failure.action.enable_trust", 100.0)),
        A::CopyOutput => Some(("agents.failure.action.copy_output", 100.0)),
        A::Retry | A::OpenHomepage(_) => None,
    }
}

pub(super) fn failure_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let failure = state.agent_failure()?;
    let card_w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
    let inner_w = (card_w - 32.0).max(100.0);
    let output_count = failure
        .output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(4)
        .count();
    let output_h = if output_count == 0 {
        0.0
    } else {
        output_count as f32 * LINE_H_SMALL + 2.0 * SPACE_MD
    };
    let gaps = if output_h > 0.0 { 3.0 } else { 2.0 };
    let card_h = 2.0 * SPACE_XL + LINE_H_BODY + 2.0 * CONTROL + output_h + SPACE_MD * gaps;
    let left = ((width - card_w) / 2.0).round().max(8.0);
    let top = ((height - card_h - 36.0).max(12.0)).round();
    let title_text = tr_args("agents.failed", &[("name", Arg::Str(&failure.name))]);
    let mut card = col()
        .key("agent.failure")
        .role("alert")
        .label(title_text.clone())
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .fill(t().surface_raised)
        .border(over(red(), t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_XL))
        .gap(SPACE_MD)
        .absolute(left, top)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_INNER))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(dot(red()))
                .child(El::text(title_text, FS_EMPHASIS, red()).semibold().size(
                    Size::Fixed(text_width_px(&failure.name, FS_EMPHASIS, true) + 60.0),
                    Size::Fixed(LINE_H_BODY),
                ))
                .child(spacer())
                .child(line_label(
                    &format!("{} · {}", tr(kind_key(failure.kind)), failure.summary),
                    FS_SMALL,
                    muted(),
                )),
        )
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL))
                .fill(t().surface)
                .border(divider(), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .clip()
                .child(
                    El::mono(
                        fit_text(&failure.command, FS_SMALL, inner_w - 16.0, false),
                        FS_SMALL,
                        fg_body(),
                    )
                    .size(
                        Size::Fixed((inner_w - 16.0).max(20.0)),
                        Size::Fixed(LINE_H_SMALL),
                    ),
                ),
        );
    if output_h > 0.0 {
        let mut output = col()
            .size(Size::Fixed(inner_w), Size::Fixed(output_h))
            .fill(t().surface)
            .border(divider(), 1.0)
            .radius(RADIUS_SM)
            .padding(Edges::xy(SPACE_MD, SPACE_MD))
            .gap(0.0);
        for line in failure
            .output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(4)
        {
            output = output.child(
                El::mono(
                    fit_text(line.trim_end(), FS_CAPTION, inner_w - 20.0, false),
                    FS_CAPTION,
                    muted(),
                )
                .size(
                    Size::Fixed((inner_w - 20.0).max(20.0)),
                    Size::Fixed(LINE_H_SMALL),
                ),
            );
        }
        card = card.child(output);
    }
    let mut buttons = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL))
        .gap(SPACE_MD)
        .justify(Justify::End)
        .align(Align::Center);
    // Up to two follow-ups the classification suggests (install, sign in, trust the folder, copy
    // the output), then Dismiss and Retry.
    // Dismiss, Retry and the gaps always fit; follow-ups are added while the card has room.
    let mut used = 74.0 + 68.0 + 8.0 * 2.0;
    for (index, action) in failure.actions.iter().enumerate() {
        let Some((label, width)) = action_label(action) else {
            continue;
        };
        if used + width + 8.0 > inner_w {
            continue;
        }
        used += width + 8.0;
        buttons = buttons.child(
            small_button(
                state,
                &tr(label),
                &format!("agent.failure.action.{index}"),
                width,
            )
            .on_press(move |s: &mut State| s.agent_failure_act(index)),
        );
    }
    card = card.child(
        buttons
            .child(
                small_button(state, &tr("agents.dismiss"), "agent.failure.dismiss", 74.0)
                    .on_press(|s: &mut State| s.dismiss_agent_failure()),
            )
            .child(primary_button(
                state,
                &tr("agents.retry"),
                "agent.failure.retry",
                68.0,
                |s: &mut State| {
                    s.retry_agent_launch();
                },
            )),
    );
    Some(overlay_root(width, height).child(card))
}
