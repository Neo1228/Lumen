//! The form that starts a run in the open project, and the plan it is read back as.

use super::results::{button_row, card};
use super::{button_width, decision_button, section_title};
use crate::state::OrchestrationRun as Run;
use crate::state::approval_reading::approval_rows;
use crate::state::{ORCHESTRATION_GOAL_KEY, OrchestrationStart, PlanTaskReview};
use crate::state::{ORCHESTRATION_TASK_KEY, orchestration_usd as usd};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialog_kit::{FIELD_BLOCK_H, field};
use crate::view::text::{fit_text, mono_width, text_width_px};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, SPACE_LG, SPACE_MD,
    SPACE_XS, edges, fg_text, muted, over, red,
};
use crate::view::widgets::text_area::text_area;
use crate::view::widgets::{
    fixed_label, fixed_label_semibold, paragraph, segment_group, segment_group_height, spacer,
};
use lumen_core::textfield::TextField;
use lumen_core::visible::reveal;
use lumen_i18n::Arg;
use lumen_provider::approval_risk::{ApprovalRisk, classify};

const ROW_H: f32 = CONTROL;

/// The card's blocks and their height.
struct Blocks {
    rows: Vec<El>,
    height: f32,
}

impl Blocks {
    fn push(&mut self, row: El, height: f32) {
        self.rows.push(row);
        self.height += height + SPACE_MD;
    }
}

/// A labelled value with a step down and a step up.
fn stepper(
    state: &State,
    key: &str,
    label: &str,
    value: &str,
    width: f32,
    step: fn(&mut State, i32),
) -> El {
    let button = |suffix: &str, sign: &str, delta: i32| {
        decision_button(
            state,
            &format!("{key}.{suffix}"),
            sign,
            false,
            ROW_H,
            move |s: &mut State| step(s, delta),
        )
        .label(format!("{label} {sign}"))
    };
    row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label(label, FS_SMALL, fg_text(), LINE_H_SMALL))
        .child(spacer())
        .child(button("down", "\u{2212}", -1))
        .child(fixed_label(value, FS_SMALL, muted(), LINE_H_SMALL))
        .child(button("up", "+", 1))
}

fn settings_rows(state: &State, form: &OrchestrationStart<'_>, width: f32, blocks: &mut Blocks) {
    let command = tr("surfaces.kind.command");
    let provider = tr("surfaces.kind.provider");
    let options = [
        (command.as_str(), "command", !form.gated, false),
        (provider.as_str(), "provider", form.gated, true),
    ];
    let name = tr("orchestration.start.kind");
    let kind_h = segment_group_height(&options, width, true).max(24.0);
    blocks.push(fixed_label(&name, FS_SMALL, muted(), LINE_H_SMALL), 16.0);
    let kind = segment_group(
        state,
        &name,
        &options,
        width,
        "orchestration.start.kind.",
        true,
        |s: &mut State, gated| s.orchestration_set_start_gated(gated),
    );
    blocks.push(kind, kind_h);
    let help = tr(if form.gated {
        "orchestration.start.kind_provider"
    } else {
        "orchestration.start.kind_command"
    });
    let (help, help_h) = paragraph(&help, FS_SMALL, muted(), width, LINE_H_SMALL);
    blocks.push(help, help_h);
    let budget = match form.budget_microusd {
        0 => tr("orchestration.settings.budget_off"),
        amount => usd(amount),
    };
    blocks.push(
        stepper(
            state,
            "orchestration.start.budget",
            &tr("orchestration.settings.budget"),
            &budget,
            width,
            State::orchestration_step_start_budget,
        ),
        ROW_H,
    );
    blocks.push(
        stepper(
            state,
            "orchestration.start.agents",
            &tr("settings.orchestration_concurrency"),
            &form.agents.to_string(),
            width,
            State::orchestration_step_start_agents,
        ),
        ROW_H,
    );
}

/// Each planned task: its title, what it waits for, its instructions to edit and Remove.
fn plan_rows(state: &State, form: &OrchestrationStart<'_>, width: f32, blocks: &mut Blocks) {
    let Some(tasks) = form.plan else {
        return;
    };
    blocks.push(section_title(&tr("orchestration.start.plan"), width), 26.0);
    let remove = tr("orchestration.start.remove");
    let remove_w = button_width(&remove, 64.0, width / 3.0);
    let instructions = tr("orchestration.start.instructions");
    for (index, (task, prompt)) in tasks.iter().zip(form.prompts).enumerate() {
        let id = reveal(&task.id);
        let mut title = reveal(&task.title).into_owned();
        if !task.deps.is_empty() {
            let deps = reveal(&task.deps.join(", ")).into_owned();
            let after = tr_args("orchestration.start.after", &[("tasks", Arg::Str(&deps))]);
            title = format!("{title} · {after}");
        }
        let id_w = (text_width_px(&id, FS_SMALL, true) + 4.0).min(width * 0.3);
        let title_w = (width - id_w - remove_w - 2.0 * SPACE_MD).max(40.0);
        let button = decision_button(
            state,
            &format!("orchestration.start.remove.{index}"),
            &remove,
            false,
            remove_w,
            move |s: &mut State| s.orchestration_remove_task(index),
        );
        let head = row()
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(fixed_label_semibold(&id, FS_SMALL, fg_text(), LINE_H_SMALL))
            .child(fixed_label(
                &fit_text(&title, FS_SMALL, title_w, false),
                FS_SMALL,
                fg_text(),
                LINE_H_SMALL,
            ))
            .child(spacer())
            .child(button);
        blocks.push(head, ROW_H);
        let review = form.reviews.get(index);
        if let Some(review) = review {
            agent_row(review, width, blocks);
        }
        let (input, h) = multiline(
            state,
            &format!("{ORCHESTRATION_TASK_KEY}{index}"),
            &format!("{id} {instructions}"),
            Some(&instructions),
            "",
            prompt,
            width,
            2,
        );
        blocks.push(input, h);
        if let Some(review) = review {
            check_rows(state, index, review, width, blocks);
        }
    }
}

/// One command in full, hidden characters spelled out, with the warning the approval card
/// gives it.
fn command_block(line: &str, risk: Option<ApprovalRisk>, width: f32) -> (El, f32) {
    let cells = (width / mono_width("0", FS_SMALL).max(1.0))
        .floor()
        .max(8.0);
    let shown = reveal(line);
    let rows = approval_rows(&shown, cells as usize);
    let mut height = LINE_H_SMALL * rows.len() as f32;
    let mut block = col();
    for (_, line) in rows {
        block = block.child(
            El::mono(line, FS_SMALL, fg_text()).size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL)),
        );
    }
    if let Some(risk) = risk {
        let (warning, h) = paragraph(
            &tr(risk.message_key()),
            FS_SMALL,
            red(),
            width,
            LINE_H_SMALL,
        );
        height += h;
        block = block.child(warning.role("alert"));
    }
    (block.size(Size::Fixed(width), Size::Fixed(height)), height)
}

/// The commands of the run's tasks that wait for a person's yes, to allow or remove together.
pub(super) fn commands_card(state: &State, run: &Run, width: f32) -> Option<(El, f32)> {
    let waiting = run.unapproved_commands();
    if waiting.is_empty() {
        return None;
    }
    let inner = width - 2.0 * SPACE_LG;
    let title = tr("orchestration.commands.title");
    let (title, mut height) = paragraph(&title, FS_SMALL, fg_text(), inner, LINE_H_SMALL);
    let mut rows = vec![title];
    let mut shown: Vec<String> = Vec::new();
    for (task, line) in waiting {
        if !shown.contains(&task) {
            rows.push(fixed_label_semibold(
                &reveal(&task),
                FS_SMALL,
                fg_text(),
                LINE_H_BODY,
            ));
            height += LINE_H_BODY;
            shown.push(task);
        }
        let (block, h) = command_block(&line, classify("run_command", &line), inner);
        rows.push(block);
        height += h;
    }
    let button = |key: &str, press: fn(&mut State, &[String]), tasks: Vec<String>| {
        let label = tr(key);
        let w = button_width(&label, 72.0, inner / 2.0);
        decision_button(state, key, &label, false, w, move |s: &mut State| {
            press(s, &tasks)
        })
    };
    let buttons = vec![
        spacer(),
        button(
            "orchestration.commands.remove",
            State::orchestration_refuse_commands,
            shown.clone(),
        ),
        button(
            "orchestration.commands.allow",
            State::orchestration_allow_commands,
            shown,
        ),
    ];
    rows.push(button_row(inner, buttons));
    height += ROW_H;
    let key = "orchestration.commands".to_owned();
    Some(card(key, rows, height, width, t().border))
}

/// The agent a task names, when it is not the default.
fn agent_row(review: &PlanTaskReview, width: f32, blocks: &mut Blocks) {
    if let Some(agent) = &review.agent {
        let agent = reveal(agent);
        let text = tr_args("orchestration.start.agent", &[("agent", Arg::Str(&agent))]);
        let (text, h) = paragraph(&text, FS_SMALL, fg_text(), width, LINE_H_SMALL);
        blocks.push(text, h);
    }
}

/// Every command a planned task's checks would run; the planner's can be removed one by one.
fn check_rows(
    state: &State,
    task: usize,
    review: &PlanTaskReview,
    width: f32,
    blocks: &mut Blocks,
) {
    if review.commands.is_empty() {
        return;
    }
    let checks = tr("orchestration.start.checks");
    blocks.push(fixed_label(&checks, FS_SMALL, muted(), LINE_H_SMALL), 16.0);
    let remove = tr("orchestration.start.remove_command");
    let remove_w = button_width(&remove, 64.0, width / 2.0);
    for (at, command) in review.commands.iter().enumerate() {
        let (block, h) = command_block(&command.line, command.risk, width);
        blocks.push(block, h);
        if !command.planner {
            continue;
        }
        let button = decision_button(
            state,
            &format!("orchestration.start.remove_command.{task}.{at}"),
            &remove,
            false,
            remove_w,
            move |s: &mut State| s.orchestration_remove_command(task, at),
        );
        let origin = tr("orchestration.start.from_planner");
        let line = row()
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .align(Align::Center)
            .child(fixed_label(&origin, FS_SMALL, muted(), LINE_H_SMALL))
            .child(spacer())
            .child(button);
        blocks.push(line, ROW_H);
    }
}

/// A multi-line field of the form, growing to eight lines, in the colours of its other fields.
/// `label` is its spoken name; `shown` is drawn above it.
#[allow(
    clippy::too_many_arguments,
    reason = "one call for both of the form's fields"
)]
fn multiline(
    state: &State,
    key: &str,
    label: &str,
    shown: Option<&str>,
    placeholder: &str,
    value: &TextField,
    width: f32,
    rows: usize,
) -> (El, f32) {
    let focused = state.tb_focused(key);
    let (field, h) = text_area(
        value,
        focused,
        false,
        width,
        (rows, 8),
        placeholder,
        label,
        key.to_owned(),
    );
    let edge = if focused { t().ring } else { t().border };
    // The press gives it the keyboard.
    let field = field
        .fill(t().surface)
        .border(over(edge, t().surface), 1.0)
        .on_press(|_: &mut State| {});
    let Some(shown) = shown else {
        return (field, h);
    };
    let block = col()
        .size(Size::Fixed(width), Size::Fixed(h + 16.0 + SPACE_XS))
        .gap(SPACE_XS)
        .child(fixed_label(shown, FS_SMALL, muted(), LINE_H_SMALL))
        .child(field);
    (block, h + 16.0 + SPACE_XS)
}

/// Close, then Plan, Cancel or Go, as the phase asks.
fn actions(state: &State, form: &OrchestrationStart<'_>, width: f32) -> El {
    let button = |key: &str, label: String, primary: bool, press: fn(&mut State)| {
        let w = button_width(&label, 72.0, width / 2.0);
        decision_button(state, key, &label, primary, w, press)
    };
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(spacer());
    let planned = form.plan.map_or(0, |_| {
        form.reviews
            .iter()
            .flat_map(|review| &review.commands)
            .filter(|command| command.planner)
            .count()
    });
    if planned > 0 {
        let count = tr_args(
            "orchestration.start.planner_count",
            &[("n", Arg::Usize(planned))],
        );
        line = line.child(fixed_label(&count, FS_SMALL, fg_text(), LINE_H_SMALL));
    }
    line = line.child(button(
        "orchestration.start.close",
        tr("orchestration.start.close"),
        false,
        State::orchestration_close_start,
    ));
    if form.planning {
        line = line.child(button(
            "orchestration.start.cancel",
            tr("orchestration.start.cancel"),
            true,
            State::orchestration_cancel_plan,
        ));
    } else if form.plan.is_some() {
        let label = tr(if form.starting {
            "orchestration.start.starting"
        } else {
            "orchestration.start.go"
        });
        line = line
            .child(button(
                "orchestration.start.back",
                tr("orchestration.start.back"),
                false,
                State::orchestration_cancel_plan,
            ))
            .child(button(
                "orchestration.start.go",
                label,
                true,
                State::orchestration_go,
            ));
    } else {
        line = line.child(button(
            "orchestration.start.plan",
            tr("orchestration.start.make_plan"),
            true,
            State::orchestration_plan,
        ));
    }
    line
}

/// The open form as one card.
pub(super) fn start_card(state: &State, width: f32) -> Option<(El, f32)> {
    let form = state.orchestration_start_form()?;
    let inner = width - 2.0 * SPACE_LG;
    let mut blocks = Blocks {
        rows: Vec::new(),
        height: 2.0 * SPACE_MD - SPACE_MD,
    };
    blocks.push(
        section_title(&tr("orchestration.start.title"), inner),
        CONTROL_COMPACT,
    );
    let goal = multiline(
        state,
        ORCHESTRATION_GOAL_KEY,
        &tr("orchestration.start.goal"),
        Some(&tr("orchestration.start.goal")),
        &tr("orchestration.start.goal_hint"),
        form.goal,
        inner,
        3,
    );
    blocks.push(goal.0, goal.1);
    if let Some(error) = form.error {
        let (text, h) = paragraph(error, FS_SMALL, red(), inner, LINE_H_SMALL);
        blocks.push(text.role("alert").label(error), h);
    }
    blocks.push(
        field(
            state,
            "orchestration.start.base",
            &tr("orchestration.start.base"),
            form.base,
            &state
                .workspace_branch()
                .unwrap_or_else(|| "HEAD".to_owned()),
            inner,
            |s: &mut State, text| s.orchestration_set_base(text),
            State::orchestration_plan,
        ),
        FIELD_BLOCK_H,
    );
    settings_rows(state, &form, inner, &mut blocks);
    if form.planning {
        let line = tr("orchestration.start.planning");
        blocks.push(
            fixed_label(&line, FS_SMALL, muted(), LINE_H_SMALL).role("status"),
            LINE_H_SMALL,
        );
    }
    plan_rows(state, &form, inner, &mut blocks);
    blocks.push(actions(state, &form, inner), ROW_H);
    let card = col()
        .key("orchestration.start")
        .role("group")
        .label(tr("orchestration.start.title"))
        .size(Size::Fixed(width), Size::Fixed(blocks.height))
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .gap(SPACE_MD)
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(RADIUS_MD)
        .children(blocks.rows);
    Some((card, blocks.height))
}
