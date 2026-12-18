//! Tool-call rows of the transcript: phase, verb and target of a tool run and the one-line summary of a run.

use crate::icons;
use crate::view::prelude::*;
use crate::view::text::{fit_text, humanize_tool, text_width};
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
        [first, second] => format!("{first} and {second}"),
        [leading @ .., last] => format!("{}, and {last}", leading.join(", ")),
    }
}

fn tool_run_clause(category: icons::ToolCategory, count: usize, live: bool) -> String {
    use icons::ToolCategory as C;
    let one = count == 1;
    let (past, present): (String, String) = match category {
        C::Read => (
            format!("Read {count} {}", if one { "file" } else { "files" }),
            format!("Reading {count} {}", if one { "file" } else { "files" }),
        ),
        C::Search => (
            format!("Searched {count} {}", if one { "time" } else { "times" }),
            format!("Searching {count} {}", if one { "time" } else { "times" }),
        ),
        C::ListFiles => (
            format!(
                "Listed {count} {}",
                if one { "directory" } else { "directories" }
            ),
            format!(
                "Listing {count} {}",
                if one { "directory" } else { "directories" }
            ),
        ),
        C::Command => (
            format!("Ran {count} {}", if one { "command" } else { "commands" }),
            format!(
                "Running {count} {}",
                if one { "command" } else { "commands" }
            ),
        ),
        C::FileChange => (
            format!("Edited {count} {}", if one { "file" } else { "files" }),
            format!("Editing {count} {}", if one { "file" } else { "files" }),
        ),
        C::WebSearch | C::WebFetch => (
            format!(
                "Searched the web {count} {}",
                if one { "time" } else { "times" }
            ),
            format!(
                "Searching the web {count} {}",
                if one { "time" } else { "times" }
            ),
        ),
        C::Mcp => (
            format!(
                "Used {count} {}",
                if one { "integration" } else { "integrations" }
            ),
            format!(
                "Using {count} {}",
                if one { "integration" } else { "integrations" }
            ),
        ),
        C::SubAgent => (
            format!("Ran {count} {}", if one { "agent" } else { "agents" }),
            format!("Running {count} {}", if one { "agent" } else { "agents" }),
        ),
        C::TodoList => {
            if one {
                (
                    "Updated the plan".to_owned(),
                    "Updating the plan".to_owned(),
                )
            } else {
                (
                    format!("Updated the plan {count} times"),
                    format!("Updating the plan {count} times"),
                )
            }
        }
        C::Other => (
            format!("Used {count} {}", if one { "tool" } else { "tools" }),
            format!("Using {count} {}", if one { "tool" } else { "tools" }),
        ),
    };
    if live { present } else { past }
}

/// `nativeChatToolLineLabel` verb table (`native-chat-tool-line-label.ts:262-297`): the verb for a
/// category and phase. `None` means the row names the tool itself instead.
pub(in crate::view) fn tool_row_verb(
    category: icons::ToolCategory,
    phase: ToolPhase,
) -> Option<&'static str> {
    use icons::ToolCategory as C;
    let (running, completed, failed) = match category {
        C::Command => ("Running", "Ran", "Ran"),
        C::Read => ("Reading", "Read", "Tried to read"),
        C::FileChange => ("Editing", "Edited", "Tried to edit"),
        C::Search => ("Searching", "Searched", "Tried to search"),
        C::ListFiles => ("Listing", "Listed", "Tried to list"),
        C::WebFetch => ("Fetching", "Fetched", "Tried to fetch"),
        C::WebSearch => (
            "Searching the web",
            "Searched the web",
            "Tried to search the web",
        ),
        C::SubAgent => ("Subagent", "Subagent", "Subagent"),
        C::Mcp | C::TodoList | C::Other => return None,
    };
    Some(match phase {
        ToolPhase::Running => running,
        ToolPhase::Completed => completed,
        ToolPhase::Failed => failed,
    })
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
        Some(verb_text.map(str::to_owned).unwrap_or_else(|| {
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
        let label_w = text_width(&label, FS_BODY, false);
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
