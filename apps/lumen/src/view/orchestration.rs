//! Orchestration page: the task graph with each task's state, dispatches, gates and the mailbox.
//!
//! Tasks are laid out in dependency order (insertion order, which the scheduler preserves) with
//! their dependencies named on each card. A state pill marks pending/ready/running/verifying/
//! review/passed/failed/cancelled; the summary row gives run totals and active dispatches.

mod announce;
mod body;
mod cards;
mod gates;
mod list;
mod permission;
mod results;
mod rows;
mod start;

pub(super) use announce::announcements;
pub(super) use body::orchestration_body;

use crate::state::OrchestrationTaskState as TaskState;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::text_width_px;
use crate::view::theme::{FS_SMALL, cyan, fg_text, green, muted, red, yellow};
use crate::view::widgets::chip::{Chip, ChipTone};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::fixed_label_semibold;
use crate::view::theme::{CONTROL_COMPACT};
use crate::view::theme::LINE_H_BODY;

fn state_color(state: TaskState) -> Color {
    match state {
        TaskState::Passed => green(),
        TaskState::Failed => red(),
        TaskState::Running | TaskState::Verifying | TaskState::Review => cyan(),
        TaskState::Ready => yellow(),
        TaskState::Pending | TaskState::Cancelled => muted(),
    }
}

fn state_label(state: TaskState) -> String {
    match state {
        TaskState::Pending => tr("orchestration.state.pending"),
        TaskState::Ready => tr("orchestration.state.ready"),
        TaskState::Running => tr("orchestration.state.running"),
        TaskState::Verifying => tr("orchestration.state.verifying"),
        TaskState::Review => tr("orchestration.state.review"),
        TaskState::Passed => tr("orchestration.state.passed"),
        TaskState::Failed => tr("orchestration.state.failed"),
        TaskState::Cancelled => tr("orchestration.state.cancelled"),
    }
}

fn pill(text: &str, color: Color, width: f32) -> El {
    Chip::new(text)
        .tone(ChipTone::Tint(color))
        .width(width)
        .view()
}

fn section_title(text: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .child(fixed_label_semibold(text, FS_SMALL, fg_text(), LINE_H_BODY))
}

/// The width a button label asks for, never under `min` and never past `max`.
fn button_width(label: &str, min: f32, max: f32) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 28.0)
        .max(min)
        .min(max)
}

/// A decision button: `primary` for the answer that unblocks the run.
fn decision_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(
        ButtonSpec::new(key, label)
            .variant(if primary {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Outline
            })
            .size(ButtonSize::Sm24)
            .width(width),
    )
    .on_press(press)
    .build(state)
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;
    use lumen_framework::{Env, Runtime};

    use super::permission::{decided_line, newest_answers};
    use super::*;
    use crate::state::attention_list::BY_PHONE;
    use crate::state::{
        OrchestrationDecider as Decider, OrchestrationPermission as Permission,
        OrchestrationPermissionStatus as PermissionStatus, OrchestrationRole,
    };
    use crate::view::view;

    fn answered(by: Option<Decider>, status: PermissionStatus, reason: &str) -> Permission {
        Permission {
            id: "p1".into(),
            run_id: "r".into(),
            task_id: "t".into(),
            action: "ls".into(),
            reason: String::new(),
            status,
            decided_by: by,
            decision_reason: reason.into(),
            created_at: 0,
            decided_at: Some(1),
        }
    }

    #[test]
    fn an_answer_nobody_gave_is_not_put_down_to_the_user() {
        let denied = PermissionStatus::Denied;
        let timed_out = decided_line(&answered(Some(Decider::Timeout), denied, "no answer"));
        assert_eq!(timed_out, tr("surfaces.orchestration.timed_out"));
        for by in [Some(Decider::Other), None] {
            let line = decided_line(&answered(by, denied, ""));
            assert_eq!(line, tr("surfaces.orchestration.denied"), "{by:?}");
        }
        let phone = decided_line(&answered(
            Some(Decider::User),
            PermissionStatus::Allowed,
            BY_PHONE,
        ));
        assert_eq!(phone, tr("surfaces.orchestration.allowed_phone"));
    }

    #[test]
    fn the_history_shows_the_newest_answers_not_the_first_eight() {
        let permissions: Vec<Permission> = (1..=10)
            .map(|n| {
                let mut request = answered(Some(Decider::User), PermissionStatus::Allowed, "");
                request.id = format!("p{n}");
                request.decided_at = Some(n);
                request
            })
            .collect();
        let shown: Vec<&str> = newest_answers(&permissions)
            .iter()
            .map(|request| request.id.as_str())
            .collect();
        assert_eq!(shown, ["p10", "p9", "p8", "p7", "p6", "p5", "p4", "p3"]);
    }

    #[test]
    fn what_waits_for_a_person_comes_before_the_task_graph() {
        let dir = TestDir::with_prefix("lumen-view-orchestration", "needs-you");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene("orchestration"));
        lumen_framework::install_renderer_measure();
        let mut runtime = Runtime::new(state, view, (1568.0, 1005.0), Env::default());
        runtime.frame(0.0);
        let drawn = runtime.tree_text();
        let at = |needle: &str| {
            drawn
                .find(needle)
                .unwrap_or_else(|| panic!("missing {needle}: {drawn}"))
        };
        let needs = at("key=orchestration.needs_you ");
        assert!(needs < at("key=orchestration.permission.p1.allow "));
        assert!(
            at("key=orchestration.permission.p1.allow ") < at(&tr("orchestration.group.waiting"))
        );
    }

    #[test]
    fn the_agent_kind_control_turns_checks_on_and_off() {
        let dir = TestDir::with_prefix("lumen-view-orchestration", "kind");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        // A computer without settings screens its agents.
        assert!(state.orchestration_gated(OrchestrationRole::Worker));
        state.orchestration_set_gated(OrchestrationRole::Worker, false);
        assert!(!state.orchestration_gated(OrchestrationRole::Worker));
        state.orchestration_set_gated(OrchestrationRole::Worker, true);
        assert!(state.orchestration_gated(OrchestrationRole::Worker));
        assert!(state.orchestration_gated(OrchestrationRole::Reviewer));
        state.orchestration_set_gated(OrchestrationRole::Worker, false);
        assert!(!state.orchestration_gated(OrchestrationRole::Worker));
    }
}
