//! What the run's results ask of a person: a held result to accept, what each finished task
//! changed and what to doubt about it, and applying the work to their files.

use crate::view::theme::LINE_H_BODY;
use super::{button_width, decision_button};
use crate::state::{
    ORCHESTRATION_BUDGET_STEP, OrchestrationRun as Run, OrchestrationSpend as Spend,
    OrchestrationTask as Task, orchestration_holds, orchestration_out_of_budget,
    orchestration_usd as usd,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::text_width_px;
use crate::view::theme::{FS_SMALL, RADIUS_MD, SPACE_MD, SPACE_LG, edges, fg_text, muted, over, red, yellow};
use crate::view::widgets::{fixed_label, paragraph, spacer};
use lumen_i18n::Arg;
use crate::view::theme::{CONTROL};

/// Paths named on one line.
const NAMED: usize = 5;
const LINE_H: f32 = LINE_H_BODY;
const BUTTON_ROW_H: f32 = CONTROL;

fn listed(paths: &[String]) -> String {
    let mut text = paths
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if paths.len() > NAMED {
        text.push_str(&format!(", +{}", paths.len() - NAMED));
    }
    text
}

/// Why a result holds its dependents: each kind with its paths.
fn hold_lines(task: &Task) -> Vec<(String, Color)> {
    let Some(result) = &task.result else {
        return Vec::new();
    };
    [
        (
            "orchestration.result.checks_changed",
            &result.checks_changed,
        ),
        ("orchestration.result.left_out", &result.left_out),
        ("orchestration.result.incomplete", &result.incomplete),
    ]
    .into_iter()
    .filter(|(_, paths)| !paths.is_empty())
    .map(|(key, paths)| {
        (
            tr_args(key, &[("files", Arg::Str(&listed(paths)))]),
            fg_text(),
        )
    })
    .collect()
}

/// The files of a result and what to doubt about it. `held` leaves out what the held card says.
fn result_lines(task: &Task, held: bool) -> Vec<(String, Color)> {
    let mut lines = Vec::new();
    if let Some(result) = &task.result {
        if result.file_count > 0 {
            let n = usize::try_from(result.file_count).unwrap_or(usize::MAX);
            lines.push((
                tr_args(
                    "orchestration.result.files",
                    &[
                        ("n", Arg::Usize(n)),
                        ("files", Arg::Str(&listed(&result.files))),
                    ],
                ),
                muted(),
            ));
        }
        if !held {
            lines.extend(hold_lines(task));
        }
        for (key, paths, color) in [
            ("orchestration.result.ignored", &result.ignored, muted()),
            (
                "orchestration.result.conflicts_base",
                &result.conflicts_with_base,
                red(),
            ),
            (
                "orchestration.result.conflicts_with",
                &result.conflicts_with,
                red(),
            ),
            (
                "orchestration.result.unchecked",
                &result.conflicts_unknown,
                yellow(),
            ),
        ] {
            if !paths.is_empty() {
                lines.push((tr_args(key, &[("files", Arg::Str(&listed(paths)))]), color));
            }
        }
        if result.tests_prove_nothing {
            lines.push((tr("orchestration.result.proves_nothing"), yellow()));
        }
    }
    if task.flaky {
        lines.push((tr("orchestration.result.flaky"), yellow()));
    }
    lines
}

/// Each of `lines` as a paragraph of `width`, and their height together.
fn wrapped(lines: &[(String, Color)], width: f32) -> (Vec<El>, f32) {
    let mut height = 0.0;
    let blocks = lines
        .iter()
        .map(|(text, color)| {
            let (block, h) = paragraph(text, FS_SMALL, *color, width, LINE_H);
            height += h;
            block
        })
        .collect();
    (blocks, height)
}

pub(super) fn card(
    key: String,
    rows: Vec<El>,
    height: f32,
    width: f32,
    border: Color,
) -> (El, f32) {
    let height = height + 2.0 * SPACE_MD;
    let card = col()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .fill(t().surface_raised)
        .border(over(border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .children(rows);
    (card, height)
}

/// The commits to compare for `task`, when it changed something.
fn task_range(task: &Task) -> Option<(String, String)> {
    let result = task.result.as_ref()?;
    (!result.commit.is_empty() && result.commit != result.start)
        .then(|| (result.start.clone(), result.commit.clone()))
}

/// A button that opens the diff of `range`.
fn review_button(
    state: &State,
    key: &str,
    label_key: &str,
    (from, to): (String, String),
    max: f32,
) -> (El, f32) {
    let label = tr(label_key);
    let width = button_width(&label, 72.0, max);
    let button = decision_button(state, key, &label, false, width, move |s: &mut State| {
        s.orchestration_review(&from, &to)
    });
    (button, width)
}

/// Buttons at the end of a card.
pub(super) fn button_row(inner: f32, buttons: Vec<El>) -> El {
    row()
        .size(Size::Fixed(inner), Size::Fixed(BUTTON_ROW_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .children(buttons)
}

/// The files and doubts of one task's result, below its card, with its diff. `None` without
/// a result worth a line.
pub(super) fn result_card(state: &State, run: &Run, task: &Task, width: f32) -> Option<(El, f32)> {
    let inner = width - 2.0 * SPACE_LG;
    let lines = result_lines(task, orchestration_holds(run, task));
    let range = task_range(task);
    if lines.is_empty() && range.is_none() {
        return None;
    }
    let (mut rows, mut height) = wrapped(&lines, inner);
    if let Some(range) = range {
        let key = format!("orchestration.result.{}.review", task.id);
        let (button, _) = review_button(state, &key, "orchestration.review.task", range, inner);
        rows.push(button_row(inner, vec![spacer(), button]));
        height += BUTTON_ROW_H;
    }
    let key = format!("orchestration.result.{}", task.id);
    Some(card(key, rows, height, width, t().border))
}

/// A passed task whose result keeps others waiting, with the one way to let them start.
pub(super) fn held_card(state: &State, run: &Run, task: &Task, width: f32) -> (El, f32) {
    let inner = width - 2.0 * SPACE_LG;
    let waiting = run
        .tasks
        .iter()
        .filter(|next| !next.state.is_terminal() && next.deps.contains(&task.id))
        .count();
    let title = tr_args(
        "orchestration.held.title",
        &[("task", Arg::Str(&task.id)), ("n", Arg::Usize(waiting))],
    );
    let mut lines = vec![(title, fg_text())];
    lines.extend(hold_lines(task));
    let (mut rows, mut height) = wrapped(&lines, inner);
    let accept = tr("orchestration.held.accept");
    let armed = state.orchestration_dependents_armed(&task.id);
    let cancel = tr(if armed {
        "orchestration.held.cancel_confirm"
    } else {
        "orchestration.held.cancel"
    });
    let accept_w = button_width(&accept, 72.0, inner / 2.0);
    let cancel_w = button_width(&cancel, 72.0, inner - accept_w - SPACE_MD);
    let (yes, no) = (task.id.clone(), task.id.clone());
    let mut buttons = Vec::new();
    let mut used = accept_w + cancel_w + SPACE_MD;
    if let Some(range) = task_range(task) {
        let key = format!("orchestration.held.{}.review", task.id);
        let (button, w) = review_button(state, &key, "orchestration.review.task", range, inner);
        used += w + SPACE_MD;
        buttons.push(button);
    }
    // Too narrow for all three: reading gets a row of its own, above the answers.
    if used > inner && !buttons.is_empty() {
        let mut first = vec![spacer()];
        first.append(&mut buttons);
        rows.push(button_row(inner, first));
        height += BUTTON_ROW_H;
    }
    let mut line = vec![spacer()];
    line.append(&mut buttons);
    line.push(decision_button(
        state,
        &format!("orchestration.held.{}.cancel", task.id),
        &cancel,
        false,
        cancel_w,
        move |s: &mut State| s.orchestration_cancel_dependents(&no),
    ));
    line.push(decision_button(
        state,
        &format!("orchestration.held.{}.accept", task.id),
        &accept,
        true,
        accept_w,
        move |s: &mut State| s.orchestration_decide_gate(&yes, true),
    ));
    rows.push(button_row(inner, line));
    height += BUTTON_ROW_H;
    let key = format!("orchestration.held.{}", task.id);
    card(key, rows, height, width, yellow())
}

/// A note with its one action: on the same line when both fit, else below. Outline, so only a
/// decision's answer is solid.
fn action_card(
    state: &State,
    key: &str,
    lines: &[(String, Color)],
    label: &str,
    button_key: &str,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let inner = width - 2.0 * SPACE_LG;
    let button_w = button_width(label, 72.0, inner);
    let button = decision_button(state, button_key, label, false, button_w, press);
    if let [(text, color)] = lines
        && text_width_px(text, FS_SMALL, false) + SPACE_MD + button_w + 4.0 <= inner
    {
        let line = button_row(
            inner,
            vec![
                fixed_label(text, FS_SMALL, *color, LINE_H),
                spacer(),
                button,
            ],
        );
        return card(key.to_owned(), vec![line], BUTTON_ROW_H, width, t().border);
    }
    let (mut rows, height) = wrapped(lines, inner);
    rows.push(button_row(inner, vec![spacer(), button]));
    card(
        key.to_owned(),
        rows,
        height + BUTTON_ROW_H,
        width,
        t().border,
    )
}

/// A task whose dependencies' results conflict, with the way to let its agent resolve them.
pub(super) fn conflict_card(state: &State, task: &Task, width: f32) -> (El, f32) {
    let line = tr_args(
        "orchestration.conflicts.title",
        &[
            ("task", Arg::Str(&task.id)),
            ("files", Arg::Str(&listed(&task.conflicts))),
        ],
    );
    let id = task.id.clone();
    action_card(
        state,
        &format!("orchestration.conflicts.{}", task.id),
        &[(line, fg_text())],
        &tr("orchestration.conflicts.resolve"),
        &format!("orchestration.conflicts.{}.resolve", task.id),
        width,
        move |s: &mut State| s.orchestration_retry_task(&id),
    )
}

/// The combined preview, with apply or undo. `None` while there is nothing to apply.
pub(super) fn apply_card(state: &State, width: f32) -> Option<(El, f32)> {
    let applied = state.orchestration_applied();
    let preview = state.orchestration_preview();
    if !applied && preview.is_none() {
        return None;
    }
    let mut lines = vec![(tr("orchestration.apply.title"), fg_text())];
    let mut blocked = false;
    match preview {
        Some(Ok(combined)) => {
            if let Some((task, files)) = &combined.conflict {
                blocked = true;
                let line = tr_args(
                    "orchestration.apply.preview_conflict",
                    &[
                        ("task", Arg::Str(task)),
                        ("files", Arg::Str(&listed(files))),
                    ],
                );
                lines.push((line, red()));
            } else if !combined.tested {
                lines.push((tr("orchestration.apply.untested"), yellow()));
            }
        }
        Some(Err(why)) => {
            blocked = true;
            let line = tr_args("orchestration.apply.failed", &[("why", Arg::Str(why))]);
            lines.push((line, red()));
        }
        None => {}
    }
    if blocked && !applied {
        let (rows, height) = wrapped(&lines, width - 2.0 * SPACE_LG);
        let key = "orchestration.apply".to_owned();
        return Some(card(key, rows, height, width, t().border));
    }
    let label = tr(if state.orchestration_applying() {
        "orchestration.apply.running"
    } else if applied {
        "orchestration.apply.undo"
    } else {
        "orchestration.apply.apply"
    });
    let inner = width - 2.0 * SPACE_LG;
    let (mut rows, mut height) = wrapped(&lines, inner);
    let mut buttons = vec![spacer()];
    if let Some(range) = state.orchestration_preview_range() {
        let key = "orchestration.apply.review";
        let (button, _) = review_button(
            state,
            key,
            "orchestration.review.combined",
            range,
            inner / 2.0,
        );
        buttons.push(button);
    }
    buttons.push(decision_button(
        state,
        "orchestration.apply.button",
        &label,
        true,
        button_width(&label, 72.0, inner / 2.0),
        move |s: &mut State| s.orchestration_apply(applied),
    ));
    rows.push(button_row(inner, buttons));
    height += BUTTON_ROW_H;
    let key = "orchestration.apply".to_owned();
    Some(card(key, rows, height, width, t().border))
}

/// The run stopped for money: how much waits, and the one way to add to it.
pub(super) fn budget_card(state: &State, run: &Run, width: f32) -> Option<(El, f32)> {
    let waiting = run
        .tasks
        .iter()
        .filter(|task| orchestration_out_of_budget(task))
        .count();
    if waiting == 0 {
        return None;
    }
    let amount = usd(ORCHESTRATION_BUDGET_STEP);
    let line = tr_args("orchestration.budget.title", &[("n", Arg::Usize(waiting))]);
    Some(action_card(
        state,
        "orchestration.budget",
        &[(line, fg_text())],
        &tr_args("orchestration.budget.add", &[("amount", Arg::Str(&amount))]),
        "orchestration.budget.add",
        width,
        |s: &mut State| s.orchestration_add_budget(),
    ))
}

/// A row's or card's cost: the figure alone, explained once in the page's header.
pub(super) fn cost_short(spend: Spend) -> Option<String> {
    if spend.measured == 0 {
        return (spend.not_measured > 0).then(|| tr("orchestration.cost.unknown"));
    }
    let sign = if spend.not_measured > 0 || spend.incomplete > 0 {
        '\u{2265}'
    } else {
        '\u{2248}'
    };
    Some(format!("{sign} {}", usd(spend.cost_microusd)))
}

/// What the dispatches cost, claiming no more than is known. `None` while nothing has ended.
pub(super) fn cost_text(spend: Spend) -> Option<String> {
    let assumed = (spend.assumed_microusd > 0).then(|| {
        let amount = usd(spend.assumed_microusd);
        tr_args("orchestration.cost.assumed", &[("cost", Arg::Str(&amount))])
    });
    let with = |text: String| match &assumed {
        Some(assumed) => format!("{text} · {assumed}"),
        None => text,
    };
    if spend.measured == 0 {
        return (spend.not_measured > 0).then(|| with(tr("orchestration.cost.unknown")));
    }
    let amount = usd(spend.cost_microusd);
    let cost = ("cost", Arg::Str(&amount));
    Some(with(if spend.not_measured > 0 {
        let n = Arg::Usize(spend.not_measured as usize);
        tr_args("orchestration.cost.at_least_missing", &[cost, ("n", n)])
    } else if spend.incomplete > 0 {
        tr_args("orchestration.cost.at_least_stopped", &[cost])
    } else {
        tr_args("orchestration.cost", &[cost])
    }))
}

/// Resume for a run with work left that nothing carries on.
pub(super) fn interrupted_card(state: &State, width: f32) -> Option<(El, f32)> {
    state.orchestration_interrupted().then(|| {
        action_card(
            state,
            "orchestration.interrupted",
            &[(tr("orchestration.interrupted"), yellow())],
            &tr("orchestration.resume"),
            "orchestration.resume",
            width,
            |s: &mut State| s.orchestration_recover(),
        )
    })
}

/// The run title of a group of tasks.
pub(super) fn group_title(key: &str, count: usize) -> String {
    format!("{} ({count})", tr(key))
}
