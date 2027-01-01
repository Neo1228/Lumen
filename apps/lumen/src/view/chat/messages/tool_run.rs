//! The header of a folded run of tool calls.

use super::*;
use crate::theme_tokens::{SPACE_2XS, SPACE_SM};
use crate::view::theme::{
    CONTROL_INNER, FS_BODY, FS_SMALL, ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL,
};

/// The seconds a settled turn's process folds under, `None` while it runs or without tool calls.
pub(in crate::view) fn worked_fold(msg: &Msg, streaming: bool) -> Option<u32> {
    let running = msg
        .tools
        .iter()
        .any(|tool| tool_phase(&tool.status) == ToolPhase::Running);
    msg.worked_secs
        .filter(|_| !streaming && !running && !msg.tools.is_empty())
}

/// What a tool-run header shows and toggles.
pub(super) struct ToolRunHeader<'a> {
    pub(super) icon: AppIcon,
    pub(super) sentence: &'a str,
    /// The run's key inside the thread; the toggle is `thread.tools.<key>`.
    pub(super) key: String,
    /// The details id the toggle opens.
    pub(super) detail_key: String,
    pub(super) expanded: bool,
    /// Every tool of the run completed: a check mark follows the sentence.
    pub(super) succeeded: bool,
    /// Failed and interrupted call counts shown after the sentence.
    pub(super) failed: usize,
    pub(super) interrupted: usize,
    /// Target of the latest call, shown truncated after a settled run of several calls.
    pub(super) latest: Option<&'a str>,
}

/// The tool-run header: one line while the sentence fits, otherwise it wraps under its glyph so no
/// word is ever cut off at a narrow lane.
pub(super) fn tool_run_header(state: &State, run: ToolRunHeader<'_>, chat_w: f32) -> (f32, El) {
    let ToolRunHeader {
        icon,
        sentence,
        key,
        detail_key,
        expanded,
        succeeded,
        failed,
        interrupted,
        latest,
    } = run;
    let toggle_key = format!("thread.tools.{key}");
    let hovered = is_hovered(state, &toggle_key);
    let text_w = (chat_w - 14.0 - 6.0 - 4.0).max(80.0);
    let mut marks: Vec<String> = Vec::new();
    if failed > 0 {
        marks.push(tr_args(
            "chat_agents.tool.failed_count",
            &[("n", Arg::Usize(failed))],
        ));
    }
    if interrupted > 0 {
        marks.push(tr_args(
            "chat_agents.tool.interrupted_count",
            &[("n", Arg::Usize(interrupted))],
        ));
    }
    // A failure must not be as faint as the rest of the summary.
    let counts_ink = if failed > 0 { red() } else { dim() };
    let count_label = |text: String| {
        let w = (text_width_px(&text, FS_SMALL, false) + 1.0).ceil();
        El::text(text, FS_SMALL, counts_ink).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
    };
    let counts = (!marks.is_empty()).then(|| count_label(format!("· {}", marks.join(", "))));
    let counts_w = counts.as_ref().map_or(0.0, |_| {
        text_width_px(&format!("· {}", marks.join(", ")), FS_SMALL, false) + 12.0
    });
    // Text room left after the counts stay on the first line.
    let line_w = (text_w - counts_w).max(80.0);
    let single_line = text_width_px(sentence, FS_BODY, false) + 1.0 <= line_w;
    let wrapped = if single_line {
        vec![sentence.to_owned()]
    } else {
        wrap_to_width(sentence, FS_BODY, line_w, false)
    };
    // The header clamps its sentence to two lines; every line is fitted so no word width ever
    // exceeds the box at narrow lanes.
    let lines: Vec<String> = if wrapped.len() <= 2 {
        wrapped
            .into_iter()
            .map(|line| fit_text(&line, FS_BODY, line_w, false))
            .collect()
    } else {
        let rest = wrapped[1..].join(" ");
        vec![
            fit_text(&wrapped[0], FS_BODY, line_w, false),
            fit_text(&rest, FS_BODY, line_w, false),
        ]
    };
    let latest_room = if single_line {
        (line_w
            - text_width_px(sentence, FS_BODY, false)
            - if succeeded { 18.0 } else { 0.0 }
            - 8.0)
            .floor()
    } else {
        0.0
    };
    let latest_text = latest
        .filter(|_| latest_room >= 32.0)
        .map(|text| fit_text(text, FS_SMALL, latest_room, false));
    let latest_w = latest_text.as_ref().map_or(0.0, |text| {
        (text_width_px(text, FS_SMALL, false) + 1.0).ceil()
    });
    if single_line && counts.is_none() && latest_text.is_none() {
        let mut toggle = meta_toggle(
            icon,
            sentence,
            &toggle_key,
            detail_key,
            expanded,
            hovered,
            false,
        );
        if succeeded && text_width_px(sentence, FS_BODY, false) + 1.0 + 18.0 <= text_w {
            toggle = toggle.child(El::icon(icons::svg(AppIcon::Check), ICON_SM, dim()));
        }
        return (META_TOGGLE_H, toggle);
    }
    if single_line {
        let color = if hovered { fg_text() } else { dim() };
        let budget = (line_w - if succeeded { 18.0 } else { 0.0 } - latest_w - 4.0).max(40.0);
        let label = fit_text(sentence, FS_BODY, budget, false);
        let label_w = (text_width_px(&label, FS_BODY, false) + 1.0).ceil();
        let mut toggle = row()
            .key(toggle_key)
            .role("button")
            .label(sentence)
            .checked(expanded)
            .focusable(true)
            .size(Size::Grow(1.0), Size::Fixed(META_TOGGLE_H))
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
            .gap(SPACE_SM)
            .align(Align::Center)
            .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
            .child(El::icon(icons::svg(icon), ICON_MD, dim()))
            .child(
                El::text(label, FS_BODY, color)
                    .size(Size::Fixed(label_w), Size::Fixed(LINE_H_BODY)),
            );
        if let Some(counts) = counts {
            toggle = toggle.child(counts);
        }
        if succeeded && latest_text.is_none() && label_w + counts_w + 22.0 <= text_w {
            toggle = toggle.child(El::icon(icons::svg(AppIcon::Check), ICON_SM, dim()));
        }
        if let Some(latest) = latest_text {
            toggle = toggle.child(
                El::text(latest, FS_SMALL, dim())
                    .size(Size::Fixed(latest_w), Size::Fixed(LINE_H_SMALL)),
            );
        }
        return (META_TOGGLE_H, toggle);
    }
    let height = META_TOGGLE_H + (lines.len().saturating_sub(1)) as f32 * 20.0;
    let color = if hovered { fg_text() } else { dim() };
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(height - 4.0))
        .gap(0.0);
    for line in &lines {
        text = text.child(fixed_label(line, FS_BODY, color, LINE_H_BODY));
    }
    let mut toggle = row()
        .key(toggle_key)
        .role("button")
        .label(sentence)
        .checked(expanded)
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(height))
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .gap(SPACE_SM)
        .padding(edges(0.0, SPACE_2XS, 0.0, 0.0))
        .align(Align::Start)
        .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
        .child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(CONTROL_INNER))
                .align(Align::Center)
                .child(El::icon(icons::svg(icon), ICON_MD, color)),
        )
        .child(text);
    if !marks.is_empty() {
        // Beside a wrapped sentence the counts stand alone: on its first line's centre, with no
        // separator to a word they no longer follow.
        toggle = toggle.child(
            row()
                .fit_content()
                .height(Size::Fixed(20.0))
                .align(Align::Center)
                .child(count_label(marks.join(", "))),
        );
    }
    (height, toggle)
}
