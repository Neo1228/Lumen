//! Tool-call rows of the transcript: phase, verb and target of a tool run and the one-line summary of a run.

use crate::icons;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, humanize_tool, text_width_px};
use crate::view::theme::{FS_BODY, dim, fg_body, red};
use crate::view::widgets::fixed_label;

/// Phase of a tool call, from the free-form status word the provider reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::view) enum ToolPhase {
    Running,
    Completed,
    Failed,
}

pub(in crate::view) fn tool_phase(status: &str) -> ToolPhase {
    let lower = status.to_lowercase();
    if lower.contains("error") || lower.contains("fail") || lower.contains("denied") {
        ToolPhase::Failed
    } else if lower.contains("run") || lower.contains("start") || lower.contains('…') {
        ToolPhase::Running
    } else {
        ToolPhase::Completed
    }
}

/// One-line run header: categories counted in
/// first-use order ("Read 2 files, ran 1 command, and edited 1 file"), present tense while the
/// run is live, and a lone settled shell call shown as its own command.
pub(in crate::view) fn tool_run_sentence(tools: &[crate::state::ToolNote], live: bool) -> String {
    use icons::ToolCategory as C;
    if tools.len() == 1 && !live {
        let category = icons::tool_category(&tools[0].name);
        if category == C::Command {
            let command = tool_row_target(category, &tools[0].detail);
            if !command.is_empty() {
                return command;
            }
        }
    }
    let mut clauses: Vec<(C, usize)> = Vec::new();
    for tool in tools {
        let category = match icons::tool_category(&tool.name) {
            C::WebFetch => C::WebSearch,
            other => other,
        };
        match clauses.iter_mut().find(|(seen, _)| *seen == category) {
            Some((_, count)) => *count += 1,
            None => clauses.push((category, 1)),
        }
    }
    let words: Vec<String> = clauses
        .iter()
        .enumerate()
        .map(|(index, &(category, count))| {
            let clause = tool_run_clause(category, count, live);
            if index == 0 {
                clause
            } else {
                let mut chars = clause.chars();
                chars
                    .next()
                    .map(|first| first.to_lowercase().chain(chars).collect())
                    .unwrap_or_default()
            }
        })
        .collect();
    match words.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => tr_args(
            "chat.tools.connector.and",
            &[("first", Arg::Str(first)), ("second", Arg::Str(second))],
        ),
        [leading @ .., last] => tr_args(
            "chat.tools.connector.and_list",
            &[
                ("leading", Arg::Str(&leading.join(", "))),
                ("last", Arg::Str(last)),
            ],
        ),
    }
}

fn tool_run_clause(category: icons::ToolCategory, count: usize, live: bool) -> String {
    use icons::ToolCategory as C;

    let id = match (category, live) {
        (C::Read, false) => "chat.tools.read.past",
        (C::Read, true) => "chat.tools.read.present",
        (C::Search, false) => "chat.tools.search.past",
        (C::Search, true) => "chat.tools.search.present",
        (C::ListFiles, false) => "chat.tools.list.past",
        (C::ListFiles, true) => "chat.tools.list.present",
        (C::Command, false) => "chat.tools.command.past",
        (C::Command, true) => "chat.tools.command.present",
        (C::FileChange, false) => "chat.tools.edit.past",
        (C::FileChange, true) => "chat.tools.edit.present",
        (C::WebSearch | C::WebFetch, false) => "chat.tools.web.past",
        (C::WebSearch | C::WebFetch, true) => "chat.tools.web.present",
        (C::Mcp, false) => "chat.tools.mcp.past",
        (C::Mcp, true) => "chat.tools.mcp.present",
        (C::SubAgent, false) => "chat.tools.agent.past",
        (C::SubAgent, true) => "chat.tools.agent.present",
        (C::TodoList, false) if count == 1 => return tr("chat.tools.todo.one.past"),
        (C::TodoList, true) if count == 1 => return tr("chat.tools.todo.one.present"),
        (C::TodoList, false) => {
            return tr_args("chat.tools.todo.many.past", &[("n", Arg::Usize(count))]);
        }
        (C::TodoList, true) => {
            return tr_args("chat.tools.todo.many.present", &[("n", Arg::Usize(count))]);
        }
        (C::Other, false) => "chat.tools.other.past",
        (C::Other, true) => "chat.tools.other.present",
    };
    tr_args(id, &[("n", Arg::Usize(count))])
}

/// `nativeChatToolLineLabel` verb table (`native-chat-tool-line-label.ts:262-297`): the verb for a
/// category and phase. `None` means the row names the tool itself instead.
pub(in crate::view) fn tool_row_verb(
    category: icons::ToolCategory,
    phase: ToolPhase,
) -> Option<String> {
    use icons::ToolCategory as C;
    let prefix = match category {
        C::Command => "command",
        C::Read => "read",
        C::FileChange => "edit",
        C::Search => "search",
        C::ListFiles => "list",
        C::WebFetch => "fetch",
        C::WebSearch => "web",
        C::SubAgent => "subagent",
        C::Mcp | C::TodoList | C::Other => return None,
    };
    let suffix = match phase {
        ToolPhase::Running => "running",
        ToolPhase::Completed => "completed",
        ToolPhase::Failed => "failed",
    };
    Some(tr(&format!("chat.tools.verb.{prefix}.{suffix}")))
}

/// The row target: reads and edits name the file's basename (`NativeChatToolFileTarget`).
pub(in crate::view) fn tool_row_target(category: icons::ToolCategory, detail: &str) -> String {
    use icons::ToolCategory as C;
    let detail = detail.trim();
    if matches!(category, C::Read | C::FileChange)
        && !detail.contains(char::is_whitespace)
        && detail.contains('/')
        && let Some(base) = detail.rsplit('/').find(|part| !part.is_empty())
    {
        return base.to_owned();
    }
    detail.to_owned()
}

/// Tool activity line: `min-h-6.5 gap-1.5 text-sm`, a
/// 14px category glyph (`NativeChatToolIcon`), the faint verb, then the target in the chat
/// foreground. A command row shows the command alone (its verb is screen-reader text); a failed
/// call tints the glyph `text-destructive/70`. No trailing status word is drawn.
pub(in crate::view) fn activity_row_from_note(tool: &crate::state::ToolNote, chat_w: f32) -> El {
    let category = icons::tool_category(&tool.name);
    let phase = tool_phase(&tool.status);
    let verb_text = tool_row_verb(category, phase);
    let target_text = tool_row_target(category, &tool.detail);
    let command_alone =
        category == icons::ToolCategory::Command && verb_text.is_some() && !target_text.is_empty();
    // Rows that name no verb fall back to the tool's own name; a command with no target shows
    // its verb.
    let label_text = if command_alone {
        None
    } else {
        Some(verb_text.unwrap_or_else(|| {
            // `mcp__<server>__<tool>`: the row is named after the tool alone.
            let name = if category == icons::ToolCategory::Mcp {
                tool.name.rsplit("__").next().unwrap_or(&tool.name)
            } else {
                &tool.name
            };
            humanize_tool(name)
        }))
    };
    let mut row_el = row()
        .size(Size::Grow(1.0), Size::Fixed(26.0))
        .gap(6.0)
        .align(Align::Center)
        .child(El::icon(
            icons::svg(category.icon()),
            14.0,
            if phase == ToolPhase::Failed {
                Color::rgba(red().r, red().g, red().b, 178)
            } else {
                dim()
            },
        ));
    let mut used = 14.0 + 6.0;
    if let Some(label_text) = label_text {
        let label = fit_text(&label_text, FS_BODY, 200.0, false);
        let label_w = text_width_px(&label, FS_BODY, false);
        used += label_w + 1.0 + 6.0;
        row_el = row_el.child(
            El::text(label, FS_BODY, dim()).size(Size::Fixed(label_w + 1.0), Size::Fixed(20.0)),
        );
    }
    if !target_text.is_empty() {
        let target = fit_text(
            &target_text,
            FS_BODY,
            (chat_w - used - 4.0).max(40.0),
            false,
        );
        row_el = row_el.child(fixed_label(&target, FS_BODY, fg_body(), 20.0));
    }
    row_el
}
