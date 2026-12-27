//! Tool rows of a turn that delegated work: a subagent's words and calls are listed under the call
//! that runs it, never mixed into the main agent's rows. A running subagent shows its latest step,
//! what it has spent and can be stopped by itself, also while the turn's run is folded.

use std::borrow::Cow;

use lumen_provider::{SUBAGENT_MESSAGE, SUBAGENT_USAGE};

use crate::state::ToolNote;
use crate::state::i18n::Arg;
use crate::view::chat::tool_card::{tool_card, tool_card_height};
use crate::view::chat::tools::{ToolPhase, activity_row_from_note, tool_phase};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{format_tokens, text_width_px};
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

/// Whether `tool` hands work to a subagent.
fn delegates(tool: &ToolNote, has_children: bool) -> bool {
    has_children || matches!(tool.name.as_str(), "Task" | "Agent" | "task")
}

/// What the subagent of `call` has spent, from its usage row.
fn usage_label(tools: &[ToolNote], call: &str) -> Option<String> {
    let row = tools
        .iter()
        .find(|tool| tool.name == SUBAGENT_USAGE && tool.parent == call)?;
    let mut parts = row.detail.split_whitespace();
    let input: u64 = parts.next()?.parse().ok()?;
    let output: u64 = parts.next()?.parse().ok()?;
    let cost: f64 = parts.next()?.parse().ok()?;
    let tokens = format_tokens(input.saturating_add(output));
    let cost = if cost < 0.01 {
        format!("${cost:.4}") // i18n-ignore
    } else {
        format!("${cost:.2}") // i18n-ignore
    };
    Some(tr_args(
        "chat_agents.subagent.usage",
        &[("tokens", Arg::Str(&tokens)), ("cost", Arg::Str(&cost))],
    ))
}

fn stop_button(state: &State, call: &str, key: &str) -> (f32, El) {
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
            .size(Size::Fixed(width), Size::Fixed(24.0))
            .radius(RADIUS_MD)
            .border(control_border(), 1.0)
            .center()
            .child(El::text(label, FS_SMALL, ink).fit_content()),
        move |s: &mut State| s.stop_subagent(&call),
    );
    (width, button)
}

/// The rows of one assistant message's tool run, with their total height. With `running_only`
/// (a folded run that is still working) they are the subagents and nothing else, the finished ones
/// included while any still runs, so the rows match the header's count.
pub(in crate::view) fn tool_rows(
    state: &State,
    key: &str,
    tools: &[ToolNote],
    streaming: bool,
    running_only: bool,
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
    let delegating = delegating_while_running(tools);
    for (index, tool) in tools.iter().enumerate() {
        if is_nested(tools, tool) {
            continue;
        }
        let mut children = descendants(tools, &tool.id);
        children.retain(|(_, child)| child.name != SUBAGENT_USAGE);
        let running = streaming && tool_phase(&tool.status) == ToolPhase::Running;
        if running_only && !(streaming && delegating.contains(&index)) {
            continue;
        }
        // What the subagent spent and its stop button share the call's line.
        let mut trailing: Vec<(f32, El)> = Vec::new();
        if let Some(label) = usage_label(tools, &tool.id) {
            let width = text_width_px(&label, FS_SMALL, false).ceil() + 1.0;
            trailing.push((
                width,
                El::text(label, FS_SMALL, dim()).size(Size::Fixed(width), Size::Fixed(16.0)),
            ));
        }
        if running && delegates(tool, false) && state.can_stop_subagent() {
            trailing.push(stop_button(state, &tool.id, &format!("{key}.{index}")));
        }
        let taken: f32 = trailing.iter().map(|(width, _)| width + 8.0).sum();
        let (row_el, card_key, open) = one(index, tool, chat_w - taken, !children.is_empty());
        if trailing.is_empty() {
            push(ROW_H, row_el);
        } else {
            let mut line = row()
                .size(Size::Fixed(chat_w), Size::Fixed(ROW_H))
                .gap(8.0)
                .align(Align::Center)
                .child(row_el);
            for (_, el) in trailing {
                line = line.child(el);
            }
            push(ROW_H, line);
        }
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
    }
    (height, rows)
}

/// The calls that hand work to a subagent, by index, while at least one of them is running.
fn delegating_while_running(tools: &[ToolNote]) -> Vec<usize> {
    let calls: Vec<usize> = tools
        .iter()
        .enumerate()
        .filter(|(_, tool)| !is_nested(tools, tool))
        .filter(|(_, tool)| delegates(tool, !descendants(tools, &tool.id).is_empty()))
        .map(|(index, _)| index)
        .collect();
    let running = calls
        .iter()
        .any(|&index| tool_phase(&tools[index].status) == ToolPhase::Running);
    if running { calls } else { Vec::new() }
}

/// Height a transcript estimate gives a folded run for its running subagents.
pub(in crate::view) fn estimated_running_height(tools: &[ToolNote]) -> f32 {
    delegating_while_running(tools)
        .into_iter()
        .map(|index| {
            let tool = &tools[index];
            let steps = tool_phase(&tool.status) == ToolPhase::Running
                && descendants(tools, &tool.id)
                    .iter()
                    .any(|(_, child)| child.name != SUBAGENT_USAGE);
            if steps { 2.0 * ROW_H } else { ROW_H }
        })
        .sum()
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

    #[test]
    fn a_running_batch_lists_every_subagent_the_header_counts() {
        let mut tools = vec![
            note("a", "", "task"),
            note("b", "", "task"),
            note("c", "", "Bash"),
        ];
        tools[0].status = "running".to_owned();
        assert_eq!(delegating_while_running(&tools), [0, 1]);
        assert_eq!(estimated_running_height(&tools), 2.0 * ROW_H);
        tools[0].status = "done".to_owned();
        assert!(delegating_while_running(&tools).is_empty());
    }
}
