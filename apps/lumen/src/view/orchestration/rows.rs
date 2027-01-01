//! A task as one row, two when the page is narrow. The row opens into the task's card.

use super::results::cost_short;
use super::{button_width, pill, state_color, state_label};
use crate::state::{OrchestrationSpend as Spend, OrchestrationTask as Task};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_SMALL, RADIUS_MD, SPACE_MD, SPACE_SM, edges, fg_text, muted, over};
use crate::view::widgets::{fixed_label, fixed_label_semibold, small_button, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL, LINE_H_TITLE};
use crate::view::theme::LINE_H_BODY;

/// Below this width a row takes two lines.
const ONE_LINE_W: f32 = 720.0;
const LINE_H: f32 = LINE_H_TITLE;

/// A span of seconds in the language's own units.
fn duration_text(secs: u64) -> String {
    let part = |n: u64| Arg::Usize(usize::try_from(n).unwrap_or(usize::MAX));
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 {
        tr_args(
            "orchestration.duration.hours",
            &[("h", part(h)), ("m", part(m))],
        )
    } else if m > 0 {
        tr_args(
            "orchestration.duration.minutes",
            &[("m", part(m)), ("s", part(s))],
        )
    } else {
        tr_args("orchestration.duration.seconds", &[("s", part(s))])
    }
}

/// The task's facts after its title: why it waits, what it changed, how long and what it cost.
fn facts(state: &State, task: &Task, reason: Option<String>) -> String {
    let mut spend = Spend::default();
    for dispatch in &task.dispatches {
        spend.add(dispatch);
    }
    let lines = task
        .result
        .as_ref()
        .filter(|result| result.lines_added + result.lines_removed > 0)
        .map(|result| format!("+{} \u{2212}{}", result.lines_added, result.lines_removed));
    let silent = state.orchestration_silent_minutes(task).map(|minutes| {
        let n = usize::try_from(minutes).unwrap_or(usize::MAX);
        tr_args("orchestration.row.silent", &[("n", Arg::Usize(n))])
    });
    // The words behind these are on the card the row opens into.
    let result = task.result.as_ref();
    let conflicts = result
        .is_some_and(|r| !r.conflicts_with.is_empty() || !r.conflicts_with_base.is_empty())
        .then(|| tr("orchestration.row.conflicts"));
    let warnings = (task.flaky || result.is_some_and(|r| r.tests_prove_nothing))
        .then(|| tr("orchestration.row.warnings"));
    [
        reason,
        conflicts,
        warnings,
        silent,
        lines,
        state.orchestration_age(task).map(duration_text),
        cost_short(spend),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub(super) fn task_row(
    state: &State,
    task: &Task,
    reason: Option<String>,
    retry: bool,
    width: f32,
) -> (El, f32) {
    let narrow = width < ONE_LINE_W;
    let retry_label = tr("fixup.orchestration.retry");
    let retry_w = if retry {
        button_width(&retry_label, 64.0, width / 3.0)
    } else {
        0.0
    };
    // The retry button sits inside the row's box, beside what opens it.
    let main_w = width - if retry { retry_w + SPACE_MD } else { 0.0 };
    let inner = main_w - 2.0 * SPACE_MD;
    let status = state_label(task.state);
    let pill_w = button_width(&status, 92.0, (inner / 3.0).max(92.0));
    let facts = facts(state, task, reason);
    let id_w = (text_width_px(&task.id, FS_SMALL, true) + 4.0).min(inner * 0.3);
    let rest = inner - pill_w - id_w - 2.0 * SPACE_MD;
    let facts_w = if narrow {
        0.0
    } else {
        (text_width_px(&facts, FS_SMALL, false) + 16.0).min(rest * 0.6)
    };
    let title_w = (rest - facts_w - SPACE_MD).max(40.0);
    let mut head = row()
        .size(Size::Fixed(inner), Size::Fixed(LINE_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(pill(&status, state_color(task.state), pill_w))
        .child(fixed_label_semibold(
            &fit_text(&task.id, FS_SMALL, id_w, true),
            FS_SMALL,
            fg_text(),
            LINE_H_BODY,
        ))
        .child(fixed_label(
            &fit_text(&task.title, FS_SMALL, title_w, false),
            FS_SMALL,
            fg_text(),
            LINE_H_SMALL,
        ))
        .child(spacer());
    if !narrow && !facts.is_empty() {
        let line = fit_text(&facts, FS_SMALL, facts_w, false);
        head = head.child(fixed_label(&line, FS_SMALL, muted(), LINE_H_SMALL));
    }
    let lines = if narrow && !facts.is_empty() {
        2.0
    } else {
        1.0
    };
    let height = lines * LINE_H + 2.0 * SPACE_SM;
    let mut main = col()
        .key(format!("orchestration.task.{}", task.id))
        .role("button")
        .label(format!("{} {} {status} {facts}", task.id, task.title))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .radius(RADIUS_MD)
        .child(head);
    if lines > 1.0 {
        let line = fit_text(&facts, FS_SMALL, inner, false);
        main = main.child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(LINE_H))
                .align(Align::Center)
                .child(fixed_label(&line, FS_SMALL, muted(), LINE_H_SMALL)),
        );
    }
    let id = task.id.clone();
    let main = main.on_press(move |s: &mut State| s.orchestration_toggle_task(&id));
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(SPACE_MD)
        .align(Align::Center)
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .child(main);
    if retry {
        let id = task.id.clone();
        line = line.child(
            small_button(
                state,
                &retry_label,
                &format!("orchestration.task.{}.retry", task.id),
                retry_w,
            )
            .size(Size::Fixed(retry_w), Size::Fixed(LINE_H))
            .on_press(move |s: &mut State| s.orchestration_retry_task(&id)),
        );
    }
    (line, height)
}
