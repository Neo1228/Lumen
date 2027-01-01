//! Tasks waiting on a gate: checks still running, and reviews to answer.

use super::{button_width, decision_button};
use crate::state::{OrchestrationTask as Task, OrchestrationTaskState as TaskState};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_SMALL, RADIUS_MD, SPACE_MD, SPACE_LG, cyan, edges, fg_text, over};
use crate::view::widgets::{fixed_label, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL, ROW_DETAIL_H};

/// Height of a task waiting for a review, with its two answers.
pub(super) const REVIEW_H: f32 = ROW_DETAIL_H;

/// What a task waiting on a gate is waiting for.
pub(super) fn gate_line(task: &Task) -> String {
    let review = task.state == TaskState::Review;
    let id = ("task", Arg::Str(&task.id));
    let Some(spec) = task.current_spec() else {
        let key = if review {
            "orchestration.gate_review_line"
        } else {
            "orchestration.gate_tests_line"
        };
        return tr_args(key, &[id]);
    };
    if !review {
        return tr_args("chat_agents.spec.line_checks", &[id]);
    }
    if !task.waits_for_person() {
        return tr_args("chat_agents.spec.line_session", &[id]);
    }
    let numbers: Vec<String> = spec.unbound().iter().map(u32::to_string).collect();
    tr_args(
        "chat_agents.spec.line_person",
        &[id, ("numbers", Arg::Str(&numbers.join(", ")))],
    )
}

/// One task whose tests are running: nothing for a person to answer.
pub(super) fn gate_row(line: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL))
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(line, FS_SMALL, width - 8.0, false),
            FS_SMALL,
            cyan(),
            LINE_H_SMALL,
        ))
}

/// One task that waits for a review, with Approve and Reject.
pub(super) fn review_card(state: &State, task: &str, line: &str, width: f32) -> El {
    let approve = tr("fixup.orchestration.approve");
    let reject = tr("fixup.orchestration.reject");
    let approve_w = button_width(&approve, 72.0, width / 3.0);
    let reject_w = button_width(&reject, 72.0, width / 3.0);
    let text_w = (width - approve_w - reject_w - 24.0 - 24.0).max(60.0);
    let (yes, no) = (task.to_owned(), task.to_owned());
    row()
        .size(Size::Fixed(width), Size::Fixed(REVIEW_H))
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(line, FS_SMALL, text_w, false),
            FS_SMALL,
            fg_text(),
            LINE_H_SMALL,
        ))
        .child(spacer())
        .child(decision_button(
            state,
            &format!("orchestration.gate.{task}.approve"),
            &approve,
            true,
            approve_w,
            move |s: &mut State| s.orchestration_decide_gate(&yes, true),
        ))
        .child(decision_button(
            state,
            &format!("orchestration.gate.{task}.reject"),
            &reject,
            false,
            reject_w,
            move |s: &mut State| s.orchestration_decide_gate(&no, false),
        ))
}
