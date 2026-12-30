//! The form that starts a run in the open project, and the plan it is read back as.

use super::results::dollars;
use super::{button_width, decision_button, section_title};
use crate::state::{ORCHESTRATION_GOAL_KEY, OrchestrationStart};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialog_kit::{FIELD_BLOCK_H, field};
use crate::view::theme::{
    FS_SMALL, RADIUS_LG, RADIUS_MD, SPACE_LG, SPACE_MD, SPACE_XL, edges, fg_text, muted, over, red,
};
use crate::view::widgets::{fixed_label, paragraph, segment_group, segment_group_height, spacer};
use lumen_i18n::Arg;

const ROW_H: f32 = 28.0;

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
        .child(fixed_label(label, FS_SMALL, fg_text(), 18.0))
        .child(spacer())
        .child(button("down", "\u{2212}", -1))
        .child(fixed_label(value, FS_SMALL, muted(), 18.0))
        .child(button("up", "+", 1))
}

fn settings_rows(state: &State, form: &OrchestrationStart<'_>, width: f32, blocks: &mut Blocks) {
    let command = tr("surfaces.kind.command");
    let provider = tr("surfaces.kind.provider");
    let options = [
        (command.as_str(), "command", !form.gated, false),
        (provider.as_str(), "provider", form.gated, true),
    ];
    let name = tr("surfaces.kind.title");
    let kind_h = segment_group_height(&options, width, true).max(24.0);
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
    let budget = match form.budget_microusd {
        0 => tr("orchestration.settings.budget_off"),
        amount => dollars(amount),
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
    for (index, task) in tasks.iter().enumerate() {
        let mut title = format!("{} {}", task.id, task.title);
        if !task.deps.is_empty() {
            let deps = task.deps.join(", ");
            let waits = tr_args("orchestration.reason.waits", &[("tasks", Arg::Str(&deps))]);
            title = format!("{title} · {waits}");
        }
        let (text, text_h) = paragraph(&title, FS_SMALL, fg_text(), width, 18.0);
        blocks.push(text, text_h);
        let input = El::text_input(
            format!("orchestration.start.task.{index}"),
            task.prompt.clone(),
            FS_SMALL,
            fg_text(),
        )
        .label(title)
        .fill(t().background)
        .border(over(t().border, t().background), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .size(Size::Fixed(width - remove_w - SPACE_MD), Size::Fixed(ROW_H))
        .on_input(move |s: &mut State, text: &str| s.orchestration_edit_task(index, text));
        let button = decision_button(
            state,
            &format!("orchestration.start.remove.{index}"),
            &remove,
            false,
            remove_w,
            move |s: &mut State| s.orchestration_remove_task(index),
        );
        let line = row()
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(input)
            .child(button);
        blocks.push(line, ROW_H);
    }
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
        .child(spacer())
        .child(button(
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
    let inner = width - 2.0 * SPACE_XL;
    let mut blocks = Blocks {
        rows: Vec::new(),
        height: 2.0 * SPACE_LG - SPACE_MD,
    };
    blocks.push(section_title(&tr("orchestration.start.title"), inner), 26.0);
    blocks.push(
        field(
            state,
            ORCHESTRATION_GOAL_KEY,
            &tr("orchestration.start.goal"),
            form.goal,
            &tr("orchestration.start.goal_hint"),
            inner,
            |s: &mut State, text| s.orchestration_set_goal(text),
            State::orchestration_plan,
        ),
        FIELD_BLOCK_H,
    );
    if let Some(error) = form.error {
        let (text, h) = paragraph(error, FS_SMALL, red(), inner, 18.0);
        blocks.push(text.role("alert").label(error), h);
    }
    blocks.push(
        field(
            state,
            "orchestration.start.base",
            &tr("orchestration.start.base"),
            form.base,
            "HEAD",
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
            fixed_label(&line, FS_SMALL, muted(), 18.0).role("status"),
            18.0,
        );
    }
    plan_rows(state, &form, inner, &mut blocks);
    blocks.push(actions(state, &form, inner), ROW_H);
    let card = col()
        .key("orchestration.start")
        .role("group")
        .label(tr("orchestration.start.title"))
        .size(Size::Fixed(width), Size::Fixed(blocks.height))
        .padding(edges(SPACE_XL, SPACE_LG, SPACE_XL, SPACE_LG))
        .gap(SPACE_MD)
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(RADIUS_LG)
        .children(blocks.rows);
    Some((card, blocks.height))
}
