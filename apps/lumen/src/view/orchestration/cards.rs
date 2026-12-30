//! A task's card and the card of its acceptance criteria.

use super::{button_width, pill, state_color, state_label};
use crate::state::{OrchestrationTask as Task, localized_error};
use crate::theme_tokens::{SPACE_2XS_PLUS, SPACE_XL_PLUS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, SPACE_LG, SPACE_MD, dim, edges, fg_text, green, muted,
    over, red,
};
use crate::view::widgets::{fixed_label, fixed_label_semibold, spacer};
use lumen_i18n::Arg;

pub(super) fn task_card(state: &State, task: &Task, retry: bool, width: f32) -> (El, f32) {
    let pill_w = 92.0;
    let inner_w = (width - 28.0 - pill_w - 12.0).max(120.0);
    let deps = if task.deps.is_empty() {
        tr("orchestration.no_dependencies")
    } else {
        tr_args(
            "orchestration.depends_on",
            &[("deps", Arg::Str(&task.deps.join(", ")))],
        )
    };
    let meta = format!(
        "{} · {} · {}",
        deps,
        tr_args(
            "orchestration.attempts",
            &[("n", Arg::Usize(task.attempts as usize))]
        ),
        if task.agent.is_empty() {
            tr("orchestration.configured_agent")
        } else {
            task.agent.clone()
        }
    );
    let detail = task
        .error
        .as_deref()
        .map(localized_error)
        .or_else(|| task.summary.clone())
        .or_else(|| task.gate_output.clone())
        .unwrap_or_default();
    let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    let detail_text = fit_text(&detail, FS_TINY, inner_w, false);
    let title = fit_text(&task.title, FS_BODY, inner_w, false);
    let meta_text = fit_text(&meta, FS_SMALL, inner_w, false);
    let gates = if task.gates.is_empty() {
        String::new()
    } else {
        task.gates
            .iter()
            .map(|gate| match gate {
                crate::state::OrchestrationGate::Tests { .. } => tr("orchestration.gate.tests"),
                crate::state::OrchestrationGate::Review { .. } => tr("orchestration.gate.review"),
                crate::state::OrchestrationGate::Spec(_) => tr("chat_agents.spec.gate"),
            })
            .collect::<Vec<_>>()
            .join(" → ")
    };
    let mut col = col()
        .size(
            Size::Fixed(width),
            Size::Fixed(if detail.is_empty() { 66.0 } else { 84.0 }),
        )
        .padding(edges(SPACE_XL_PLUS, SPACE_LG, SPACE_XL_PLUS, SPACE_LG))
        .gap(SPACE_2XS_PLUS)
        .fill(t().card)
        .border(over(state_color(task.state), t().border), 1.0)
        .radius(RADIUS_LG);
    let id_w = (text_width_px(&task.id, FS_BODY, true) + 4.0).min(inner_w * 0.35);
    let gates_w = if gates.is_empty() {
        0.0
    } else {
        (text_width_px(&gates, FS_TINY, false) + 12.0).min(inner_w * 0.3)
    };
    let retry_label = tr("fixup.orchestration.retry");
    let retry_w = if retry {
        button_width(&retry_label, 64.0, width / 3.0)
    } else {
        0.0
    };
    let taken = id_w + gates_w + retry_w + if retry { 8.0 } else { 0.0 };
    let title_w = (inner_w - taken - if gates.is_empty() { 8.0 } else { 16.0 }).max(40.0);
    let mut header_children = vec![
        fixed_label_semibold(
            &fit_text(&task.id, FS_BODY, id_w, true),
            FS_BODY,
            fg_text(),
            20.0,
        ),
        fixed_label(
            &fit_text(&title, FS_BODY, title_w, false),
            FS_BODY,
            fg_text(),
            20.0,
        ),
    ];
    if !gates.is_empty() {
        header_children.push(fixed_label(
            &fit_text(&gates, FS_TINY, gates_w, false),
            FS_TINY,
            dim(),
            18.0,
        ));
    }
    col = col.child(
        row()
            // The Retry button needs the full 24px target.
            .size(
                Size::Fixed(width - 28.0),
                Size::Fixed(if retry { 24.0 } else { 22.0 }),
            )
            .gap(SPACE_MD)
            .align(Align::Center)
            .children(header_children)
            .child(spacer())
            .child(pill(
                &state_label(task.state),
                state_color(task.state),
                pill_w,
            ))
            .children(retry.then(|| {
                let id = task.id.clone();
                crate::view::widgets::small_button(
                    state,
                    &retry_label,
                    &format!("orchestration.task.{}.retry", task.id),
                    retry_w,
                )
                .size(Size::Fixed(retry_w), Size::Fixed(24.0))
                .on_press(move |s: &mut State| s.orchestration_retry_task(&id))
            })),
    );
    col = col.child(fixed_label(&meta_text, FS_SMALL, muted(), 18.0));
    if !detail.is_empty() {
        col = col.child(fixed_label(&detail_text, FS_TINY, muted(), 16.0));
    }
    (col, if detail.is_empty() { 66.0 } else { 84.0 })
}

/// A task's acceptance criteria, numbered, each with what judges it and how it stands. `None`
/// for a task without a spec gate.
pub(super) fn spec_card(task: &Task, width: f32) -> Option<(El, f32)> {
    let spec = task.gates.iter().find_map(|gate| match gate {
        crate::state::OrchestrationGate::Spec(spec) => Some(spec),
        _ => None,
    })?;
    let inner = width - 28.0;
    let line = |text: &str, color: Color| {
        row()
            .size(Size::Fixed(inner), Size::Fixed(20.0))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(text, FS_SMALL, inner, false),
                FS_SMALL,
                color,
                18.0,
            ))
    };
    let title = tr_args("chat_agents.spec.title", &[("task", Arg::Str(&task.id))]);
    let mut rows = vec![
        row()
            .size(Size::Fixed(inner), Size::Fixed(20.0))
            .align(Align::Center)
            .child(fixed_label_semibold(
                &fit_text(&title, FS_SMALL, inner, true),
                FS_SMALL,
                fg_text(),
                18.0,
            )),
    ];
    let mut height = 20.0;
    let goals = std::iter::once((&spec.goal, "chat_agents.spec.goal")).chain(
        spec.non_goals
            .iter()
            .map(|text| (text, "chat_agents.spec.non_goal")),
    );
    for (text, id) in goals {
        if !text.trim().is_empty() {
            rows.push(line(&tr_args(id, &[("text", Arg::Str(text))]), muted()));
            height += 20.0;
        }
    }
    for (number, criterion) in spec.numbered() {
        let judged = task.judgement(number);
        let (verdict, color) = match judged.map(|result| result.passed) {
            Some(true) => (tr("chat_agents.evidence.passed"), green()),
            Some(false) => (tr("chat_agents.spec.failed"), red()),
            None => (tr("chat_agents.spec.waiting"), dim()),
        };
        let how = if criterion.check.is_empty() {
            tr(match judged.map(|result| result.by.label()) {
                Some("person") => "chat_agents.evidence.by_person",
                Some(_) => "chat_agents.evidence.by_session",
                None => "chat_agents.spec.approval",
            })
        } else {
            criterion.check.join(" ")
        };
        let pill_w = button_width(&verdict, 64.0, inner * 0.25);
        let how_w = (text_width_px(&how, FS_TINY, false) + 8.0).min(inner * 0.35);
        let text_w = (inner - pill_w - how_w - 16.0).max(60.0);
        let text = format!("{number}. {}", criterion.text);
        rows.push(
            row()
                .size(Size::Fixed(inner), Size::Fixed(24.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&text, FS_SMALL, text_w, false),
                    FS_SMALL,
                    fg_text(),
                    18.0,
                ))
                .child(spacer())
                .child(fixed_label(
                    &fit_text(&how, FS_TINY, how_w, false),
                    FS_TINY,
                    muted(),
                    16.0,
                ))
                .child(pill(&verdict, color, pill_w)),
        );
        height += 24.0;
    }
    height += 20.0;
    let card = col()
        .key(format!("orchestration.spec.{}", task.id))
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_XL_PLUS, SPACE_LG, SPACE_XL_PLUS, SPACE_LG))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_LG)
        .children(rows);
    Some((card, height))
}
