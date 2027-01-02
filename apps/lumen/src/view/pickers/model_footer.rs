//! What sits under the model popover's list: the line about an agent's list still loading or
//! failed, the effort slider and, for an agent with a speed option, the fast switch.

use crate::state::AgentOptionsLine;
use crate::theme_tokens::{SPACE_LG, SPACE_MD};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    CONTROL, CONTROL_INNER, CONTROL_LARGE, FS_EMPHASIS, FS_SMALL, LINE_H_SMALL, RADIUS_PILL,
    RADIUS_XS, edges, fg_text, wash, yellow,
};
use crate::view::widgets::{fixed_label, hairline, is_hovered, loading_row, switch_control};
use lumen_framework::AccessInfo;
use lumen_i18n::Arg;
use lumen_provider::Effort;

pub(super) const FOOTER_H: f32 = CONTROL_LARGE;
/// Effort slider: 28px hit area, 16px track, 20px thumb.
const SLIDER_H: f32 = CONTROL;
const TRACK_H: f32 = LINE_H_SMALL;
const THUMB: f32 = CONTROL_INNER;
const STOP_PITCH: f32 = 48.0;
const OPTIONS_H: f32 = CONTROL;

/// The footer's height, its top rules included.
pub(super) fn height(state: &State, stops: &[Effort]) -> f32 {
    let rows = u8::from(stops.len() > 1) + u8::from(state.fast_switch().is_some());
    let line = state.agent_options_line().map_or(0.0, |_| OPTIONS_H);
    f32::from(rows) * FOOTER_H + line
}

/// `panel` with a ruled row for each control the selected model has.
pub(super) fn append(mut panel: El, state: &State, stops: &[Effort], w: f32) -> El {
    let rule = || hairline(t().border_raised, 1.0);
    if let Some(line) = state.agent_options_line() {
        panel = panel
            .child(rule())
            .child(options_line(&line, w, OPTIONS_H - 1.0));
    }
    if stops.len() > 1 {
        panel = panel
            .child(rule())
            .child(effort_footer(state, stops, w, FOOTER_H - 1.0));
    }
    if let Some(fast) = state.fast_switch() {
        panel = panel
            .child(rule())
            .child(fast_footer(state, fast, w, FOOTER_H - 1.0));
    }
    panel
}

/// One line about the agent's list; what the picker already had stays above it.
fn options_line(line: &AgentOptionsLine, w: f32, h: f32) -> El {
    let named = |id, agent: &str| tr_args(id, &[("agent", Arg::Str(agent))]);
    let line = match line {
        AgentOptionsLine::Loading(agent) => {
            return loading_row(&named("ui_polish.agent_models_loading", agent), w, h);
        }
        AgentOptionsLine::Failed(agent) => named("ui_polish.agent_models_failed", agent),
    };
    let text = fit_text(&line, FS_SMALL, w - 2.0 * SPACE_LG, false);
    row()
        .key("agent.options.failed")
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
        .align(Align::Center)
        .child(fixed_label(&text, FS_SMALL, yellow(), LINE_H_SMALL))
}

/// Label column, then the switch.
fn fast_footer(state: &State, fast: bool, w: f32, h: f32) -> El {
    let label = tr("ui_polish.fast_switch");
    let switch = switch_control(state, "model.fast", &label, fast, |s, on| {
        s.set_fast_switch(on);
    });
    row()
        .key("fast.footer")
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(label, FS_EMPHASIS, fg_text())
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER)),
        )
        .child(switch)
}

/// Label column, then the slider: `[High] (====o---)`.
fn effort_footer(state: &State, stops: &[Effort], w: f32, h: f32) -> El {
    let current = state.settings().effort;
    // The word alone ("High") did not say what the slider sets.
    let named = |effort: Effort| {
        tr_args(
            "ui_polish.effort_value",
            &[("level", Arg::Str(&lumen_i18n::tr_source(effort.label())))],
        )
    };
    let label_w = stops
        .iter()
        .map(|&e| text_width_px(&named(e), FS_EMPHASIS, true))
        .fold(0.0_f32, f32::max)
        .ceil()
        + 1.0;
    let room = (w - 12.0 - label_w - 8.0 - 12.0).max(THUMB * 2.0);
    let spacing = STOP_PITCH.min((room - THUMB) / (stops.len() - 1).max(1) as f32);
    let track_w = THUMB + spacing * (stops.len() - 1) as f32;
    row()
        .key("effort.footer")
        .size(Size::Fixed(w), Size::Fixed(h))
        .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(named(current), FS_EMPHASIS, fg_text())
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(CONTROL_INNER)),
        )
        .child(slider(state, stops, current, track_w, spacing))
}

fn slider(state: &State, stops: &[Effort], current: Effort, track_w: f32, spacing: f32) -> El {
    let at = stops.iter().position(|e| *e == current).unwrap_or(0);
    let thumb_x = spacing * at as f32;
    let primary = t().accent;
    let a = |alpha: f32| wash(primary, (alpha * 255.0) as u8);
    let hovered = stops
        .iter()
        .any(|effort| is_hovered(state, &format!("effort.{effort:?}")));
    let track_top = (SLIDER_H - TRACK_H) / 2.0;
    let mut slider = row()
        .key("effort.slider")
        .role("slider")
        .label(tr("picker.title.efforts"))
        .focusable(true)
        .access(
            AccessInfo::default()
                .with_value(current.label())
                .with_numeric(at as f64, 0.0, stops.len().saturating_sub(1) as f64, 1.0),
        )
        .size(Size::Fixed(track_w), Size::Fixed(SLIDER_H))
        .child(
            row()
                .size(Size::Fixed(track_w), Size::Fixed(TRACK_H))
                .fill(a(if hovered { 0.28 } else { 0.20 }))
                .radius(TRACK_H / 2.0)
                .absolute(0.0, track_top),
        )
        .child(
            row()
                .size(
                    Size::Fixed(thumb_x + THUMB / 2.0 + 1.0),
                    Size::Fixed(TRACK_H),
                )
                .fill(primary)
                .radius(TRACK_H / 2.0)
                .absolute(0.0, track_top),
        );
    for index in 0..stops.len() {
        if index == at {
            continue;
        }
        let on = index < at;
        let dot = if on {
            let f = t().on_accent;
            wash(f, 178)
        } else {
            a(0.45)
        };
        slider = slider.child(
            row()
                .size(Size::Fixed(4.0), Size::Fixed(4.0))
                .radius(RADIUS_XS)
                .fill(dot)
                .absolute(
                    spacing * index as f32 + THUMB / 2.0 - 2.0,
                    SLIDER_H / 2.0 - 2.0,
                ),
        );
    }
    slider = slider.child(
        row()
            .size(Size::Fixed(THUMB), Size::Fixed(THUMB))
            .radius(RADIUS_PILL)
            .fill(t().on_accent)
            .border(a(0.40), 1.0)
            .absolute(thumb_x, (SLIDER_H - THUMB) / 2.0),
    );
    // Hit areas centred on each stop (a press jumps to it).
    let hit_w = spacing.max(24.0);
    for (index, effort) in stops.iter().copied().enumerate() {
        let centre = THUMB / 2.0 + spacing * index as f32;
        let left = (centre - hit_w / 2.0).max(0.0);
        let right = (centre + hit_w / 2.0).min(track_w);
        slider = slider.child(
            row()
                .key(format!("effort.{effort:?}"))
                .role("radio")
                .control()
                .label(lumen_i18n::tr_source(effort.label()))
                .checked(effort == current)
                .size(Size::Fixed(right - left), Size::Fixed(SLIDER_H))
                .absolute(left, 0.0)
                .on_press(move |s: &mut State| s.set_effort_stop(effort)),
        );
    }
    slider
}
