//! Tool rows of a turn that delegated work: a subagent's words and calls are listed under the call
//! that runs it, never mixed into the main agent's rows. A running subagent shows its latest step
//! and can be stopped by itself.

use std::borrow::Cow;

use lumen_provider::SUBAGENT_MESSAGE;

use crate::state::ToolNote;
use crate::view::chat::tool_card::{tool_card, tool_card_height};
use crate::view::chat::tools::{ToolPhase, activity_row_from_note, tool_phase};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::text_width_px;
use crate::view::theme::{FS_SMALL, RADIUS_MD, control_border, dim, edges, fg_text};
use crate::view::widgets::is_hovered;

/// Height of one tool row.
const ROW_H: f32 = 26.0;
/// How far a subagent's rows sit under the call that runs it.
const INDENT: f32 = 20.0;

/// Whether `tool` ran under a subagent call of the same message.
fn is_nested(tools: &[ToolNote], tool: &ToolNote) -> bool {
    !tool.parent.is_empty() && tools.iter().any(|other| other.id == tool.parent)
}

/// The main agent's calls: what a run's header counts and lists.
pub(in crate::view) fn top_level(tools: &[ToolNote]) -> Cow<'_, [ToolNote]> {
    if tools.iter().all(|tool| tool.parent.is_empty()) {
        return Cow::Borrowed(tools);
    }
    Cow::Owned(
        tools
            .iter()
            .filter(|tool| !is_nested(tools, tool))
            .cloned()
            .collect(),
    )
}

/// Everything that ran under `call`, nested subagents included, in the order it happened.
fn descendants<'a>(tools: &'a [ToolNote], call: &str) -> Vec<(usize, &'a ToolNote)> {
    if call.is_empty() {
        return Vec::new();
    }
    let mut calls = vec![call];
    let mut found = Vec::new();
    for (index, tool) in tools.iter().enumerate() {
        if calls.contains(&tool.parent.as_str()) {
            found.push((index, tool));
            if !tool.id.is_empty() {
                calls.push(&tool.id);
            }
        }
    }
    found
}

fn indented(row_el: El, chat_w: f32) -> El {
    row()
        .size(Size::Fixed(chat_w), Size::Fixed(ROW_H))
        .padding(edges(INDENT, 0.0, 0.0, 0.0))
        .child(row_el)
}

fn stop_row(state: &State, call: &str, key: &str, chat_w: f32) -> El {
    let button_key = format!("thread.subagent.stop.{key}");
    let label = tr("chat_agents.subagent.stop");
    let width = text_width_px(&label, FS_SMALL, false).ceil() + 18.0;
    let ink = if is_hovered(state, &button_key) {
        fg_text()
    } else {
        dim()
    };
    let call = call.to_owned();
    let button = crate::view::widgets::press::Pressable::new(button_key, label.clone()).build(
        row()
            .size(Size::Fixed(width), Size::Fixed(22.0))
            .radius(RADIUS_MD)
            .border(control_border(), 1.0)
            .center()
            .child(El::text(label, FS_SMALL, ink).fit_content()),
        move |s: &mut State| s.stop_subagent(&call),
    );
    indented(button, chat_w)
}

/// The rows of one assistant message's expanded tool run, with their total height.
pub(in crate::view) fn tool_rows(
    state: &State,
    key: &str,
    tools: &[ToolNote],
    streaming: bool,
    chat_w: f32,
) -> (f32, Vec<El>) {
    let mut height = 0.0;
    let mut rows = Vec::new();
    let mut push = |h: f32, el: El| {
        height += h;
        rows.push(el);
    };
    let one = |index: usize, tool: &ToolNote, width: f32, has_children: bool| {
        let card_key = format!("{key}.{index}");
        let detail_key = format!("tool.{card_key}");
        let row_key = format!("thread.tool.{card_key}");
        let has_detail = has_children || tool_card_height(tool) > 0.0;
        let open = has_detail && state.is_detail_expanded(&detail_key);
        let row_el =
            activity_row_from_note(state, tool, width, &row_key, &detail_key, has_detail, open);
        (row_el, card_key, open)
    };
    for (index, tool) in tools.iter().enumerate() {
        if is_nested(tools, tool) {
            continue;
        }
        let children = descendants(tools, &tool.id);
        let (row_el, card_key, open) = one(index, tool, chat_w, !children.is_empty());
        push(ROW_H, row_el);
        let running = streaming && tool_phase(&tool.status) == ToolPhase::Running;
        if running && !children.is_empty() && !open {
            // The latest step, so a long task is visibly moving.
            if let Some((at, last)) = children.last() {
                let (row_el, ..) = one(*at, last, chat_w - INDENT, false);
                push(ROW_H, indented(row_el, chat_w));
            }
        }
        if open {
            for (at, child) in &children {
                let (row_el, child_key, child_open) = one(*at, child, chat_w - INDENT, false);
                push(ROW_H, indented(row_el, chat_w));
                if child_open
                    && let Some((h, card)) = tool_card(state, child, &child_key, chat_w - INDENT)
                {
                    push(
                        h,
                        row()
                            .size(Size::Fixed(chat_w), Size::Fixed(h))
                            .padding(edges(INDENT, 0.0, 0.0, 0.0))
                            .child(card),
                    );
                }
            }
            if let Some((h, card)) = tool_card(state, tool, &card_key, chat_w) {
                push(h, card);
            }
        }
        if running && matches!(tool.name.as_str(), "Task" | "Agent") && state.can_stop_subagent() {
            push(ROW_H, stop_row(state, &tool.id, &card_key, chat_w));
        }
    }
    (height, rows)
}

/// Height a collapsed transcript estimate gives the expanded run.
pub(in crate::view) fn estimated_rows_height(tools: &[ToolNote]) -> f32 {
    top_level(tools)
        .iter()
        .filter(|tool| tool.name != SUBAGENT_MESSAGE)
        .map(|tool| ROW_H + tool_card_height(tool))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, parent: &str, name: &str) -> ToolNote {
        ToolNote {
            id: id.to_owned(),
            parent: parent.to_owned(),
            name: name.to_owned(),
            detail: String::new(),
            status: "done".to_owned(),
            result: String::new(),
        }
    }

    #[test]
    fn subagent_calls_are_listed_under_their_task_not_beside_it() {
        let tools = [
            note("a", "", "Task"),
            note("b", "a", "Read"),
            note("c", "", "Bash"),
            note("d", "a", "Task"),
            note("e", "d", "Read"),
            // A parent that is not in this message leaves the call on its own.
            note("f", "gone", "Read"),
        ];
        let top: Vec<String> = top_level(&tools)
            .iter()
            .map(|tool| tool.id.clone())
            .collect();
        assert_eq!(top, ["a", "c", "f"]);
        let under: Vec<&str> = descendants(&tools, "a")
            .iter()
            .map(|(_, tool)| tool.id.as_str())
            .collect();
        assert_eq!(under, ["b", "d", "e"]);
        assert!(matches!(top_level(&tools[2..3]), Cow::Borrowed(_)));
    }
}
