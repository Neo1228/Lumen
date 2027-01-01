//! Worker permission requests: the waiting cards and the answered history.

use super::{button_width, decision_button};
use crate::state::approval_reading::permission_subject;
use crate::state::attention_list::BY_PHONE;
use crate::state::{
    OrchestrationDecider as Decider, OrchestrationPermission as Permission,
    OrchestrationPermissionStatus as PermissionStatus,
};
use crate::view::approval::{Excerpt, excerpt};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px_weight};
use crate::view::theme::{FS_BODY, FS_SMALL, RADIUS_MD, SPACE_MD, SPACE_LG, edges, fg_text, muted, over};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{fixed_label, fixed_label_semibold, spacer};
use lumen_framework::FontWeight;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{SPACE_XS};
use crate::view::theme::LINE_H_BODY;

/// How an answered request reads: who answered it, or that nobody did in time.
pub(super) fn decided_line(request: &Permission) -> String {
    let allowed = request.status == PermissionStatus::Allowed;
    let phone = request.decision_reason == BY_PHONE;
    let id = match request.decided_by {
        Some(Decider::Timeout) => return tr("surfaces.orchestration.timed_out"),
        Some(Decider::Coordinator) if allowed => "orchestration.allowed_by_coordinator",
        Some(Decider::Coordinator) => "orchestration.denied_by_coordinator",
        Some(Decider::User) if phone && allowed => "surfaces.orchestration.allowed_phone",
        Some(Decider::User) if phone => "surfaces.orchestration.denied_phone",
        Some(Decider::User) if allowed => "orchestration.allowed_by_user",
        Some(Decider::User) => "orchestration.denied_by_user",
        Some(Decider::Other) | None if allowed => "surfaces.orchestration.allowed",
        Some(Decider::Other) | None => "surfaces.orchestration.denied",
    };
    if phone || request.decision_reason.is_empty() {
        tr(id)
    } else {
        format!("{}: {}", tr(id), request.decision_reason)
    }
}

/// One permission request: what the worker asked and why, then Allow / Deny while it waits or
/// who answered it. Returns the card and its height.
pub(super) fn permission_card(
    state: &State,
    request: &Permission,
    place: usize,
    width: f32,
) -> (El, f32) {
    let pending = request.status == PermissionStatus::Pending;
    let (allow, deny) = (tr("orchestration.allow"), tr("orchestration.deny"));
    let allow_w = button_width(&allow, 72.0, width / 3.0);
    let deny_w = button_width(&deny, 72.0, width / 3.0);
    let text_w = if pending {
        // The card's padding and its three gaps, so the buttons stay inside it.
        width - allow_w - deny_w - 24.0 - 24.0
    } else {
        width - 24.0
    }
    .max(120.0);
    let title = format!("{} · {}: {}", request.id, request.task_id, request.action);
    // The action is what Allow runs: when its one line cannot hold it, it gets rows of its own.
    let elided = pending
        && (request.action.contains('\n')
            || text_width_px_weight(&title, FS_BODY, FontWeight::SemiBold) > text_w
            || lumen_core::visible::reveal(&request.action) != request.action.as_str());
    let action = elided.then(|| excerpt(state, &request.action, FS_SMALL, text_w));
    // A card that moves up takes the last one's Allow: it stays off for a moment.
    let armed = !pending
        || state.place_answers(
            &format!("orchestration.{place}"),
            permission_subject(&request.run_id, &request.id),
        );
    let unread = pending && state.approval_text_unread(&request.action);
    let title = if elided {
        format!("{} · {}", request.id, request.task_id)
    } else {
        title
    };
    let height = 56.0 + action.as_ref().map_or(0.0, Excerpt::height);
    let detail = if pending {
        request.reason.clone()
    } else {
        decided_line(request)
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(height - 16.0))
        .gap(SPACE_XS)
        .child(fixed_label_semibold(
            &fit_text(&title, FS_BODY, text_w, true),
            FS_BODY,
            fg_text(),
            LINE_H_BODY,
        ));
    if let Some(action) = &action {
        let rows = col()
            .size(Size::Fixed(text_w), Size::Fixed(action.height()))
            .gap(0.0)
            .children(action.elements(state, FS_SMALL, fg_text(), 0.0));
        text = text.child(rows);
    }
    text = text.child(fixed_label(
        &fit_text(&detail, FS_SMALL, text_w, false),
        FS_SMALL,
        muted(),
        LINE_H_SMALL,
    ));
    let mut card = row()
        .key(format!("orchestration.permission.{}", request.id))
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(text);
    if pending {
        let id = request.id.clone();
        let deny_id = request.id.clone();
        card = card
            .child(spacer())
            .child(allow_button(
                state,
                &format!("orchestration.permission.{}.allow", request.id),
                &allow,
                allow_w,
                !unread && armed,
                move |s: &mut State| s.orchestration_answer_permission(&id, true),
            ))
            .child(decision_button(
                state,
                &format!("orchestration.permission.{}.deny", request.id),
                &deny,
                false,
                deny_w,
                move |s: &mut State| s.orchestration_answer_permission(&deny_id, false),
            ));
    }
    (card, height)
}

/// Allow of a permission request: off while part of the action has not been on screen.
fn allow_button(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(
        ButtonSpec::new(key, label)
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Sm24)
            .width(width)
            .enabled(enabled),
    )
    .on_press(press)
    .build(state)
}

/// Most answered permission requests the page keeps in view.
const ANSWERS_SHOWN: usize = 8;

/// The newest answers, a time-out among them; the run lists requests in the order asked.
pub(super) fn newest_answers(permissions: &[Permission]) -> Vec<&Permission> {
    let mut answered: Vec<&Permission> = permissions
        .iter()
        .filter(|request| request.status != PermissionStatus::Pending)
        .collect();
    answered.sort_by_key(|request| std::cmp::Reverse(request.decided_at));
    answered.truncate(ANSWERS_SHOWN);
    answered
}
