//! Tool-call rows of the transcript: phase, verb and target of a tool run and the one-line summary of a run.

use crate::icons::{self, AppIcon};
use crate::theme_tokens::SPACE_SM;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, humanize_tool, text_width_px};
use crate::view::theme::{
    CONTROL_COMPACT, FS_BODY, FS_SMALL, ICON_MD, LINE_H_BODY, LINE_H_SMALL, dim, fg_body, fg_text,
    red, wash,
};
use crate::view::widgets::{fixed_label, is_hovered, spacer};
use lumen_i18n::Arg;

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

/// Width a live summary gives the current call's target before it is cut.
const LIVE_TARGET_PX: f32 = 260.0;

/// A live run of several calls: what is happening now, and how many steps it has taken
/// ("Reading layout.rs · 5 steps"). A list of every kind of call reads as one long sentence that
/// never says which one is running.
fn live_summary(tools: &[crate::state::ToolNote]) -> String {
    let Some(current) = tools
        .iter()
        .rev()
        .find(|tool| tool_phase(&tool.status) == ToolPhase::Running)
        .or_else(|| tools.last())
    else {
        return String::new();
    };
    let category = icons::tool_category(&current.name);
    let verb = tool_row_verb(category, ToolPhase::Running)
        .unwrap_or_else(|| lumen_core::visible::reveal(&humanize_tool(&current.name)).into_owned());
    let target = tool_row_target(category, &current.name, &current.detail);
    let action = if target.is_empty() {
        verb
    } else {
        let target = fit_text(&target, FS_BODY, LIVE_TARGET_PX, false);
        [verb, target].join(" ")
    };
    let steps = tr_args(
        "ui_polish.tool.step_count",
        &[("n", Arg::Usize(tools.len()))],
    );
    [action, steps].join(" · ")
}

/// One-line run header: categories counted in
/// first-use order ("Read 2 files, ran 1 command, and edited 1 file"), a lone settled shell call
/// shown as its own command, and [`live_summary`] while a run of several calls is live.
pub(in crate::view) fn tool_run_sentence(tools: &[crate::state::ToolNote], live: bool) -> String {
    use icons::ToolCategory as C;
    if live && tools.len() > 1 {
        return live_summary(tools);
    }
    if tools.len() == 1 && !live {
        let category = icons::tool_category(&tools[0].name);
        if category == C::Command {
            let command = tool_row_target(category, &tools[0].name, &tools[0].detail);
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

/// Names the header of a settled run has room to list.
const RUN_NAMES: usize = 3;

/// What a settled run touched, for its closed header: the files, changed ones first, each once and
/// with a count of those left out; without any, the last command or search. Empty when the
/// sentence already says it. Subagents have rows of their own.
pub(in crate::view) fn tool_run_names(tools: &[crate::state::ToolNote]) -> String {
    use icons::ToolCategory as C;
    let target = |tool: &crate::state::ToolNote| {
        let category = icons::tool_category(&tool.name);
        (
            category,
            tool_row_target(category, &tool.name, &tool.detail),
        )
    };
    let mut files: Vec<String> = Vec::new();
    for wanted in [C::FileChange, C::Read] {
        for (category, name) in tools.iter().map(target) {
            if category == wanted && !name.is_empty() && !files.contains(&name) {
                files.push(name);
            }
        }
    }
    if files.is_empty() {
        let last = tools
            .iter()
            .rev()
            .map(target)
            .find(|(category, name)| *category != C::SubAgent && !name.is_empty());
        return match last {
            // A lone command is its own sentence.
            Some((C::Command, _)) if tools.len() == 1 => String::new(),
            Some((_, name)) => name,
            None => String::new(),
        };
    }
    let more = files.len().saturating_sub(RUN_NAMES);
    files.truncate(RUN_NAMES);
    if more > 0 {
        files.push(format!("+{more}"));
    }
    files.join(", ")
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
            return tr_args(
                "a11y_i18n.plural.chat.tools.todo.many.past",
                &[("n", Arg::Usize(count))],
            );
        }
        (C::TodoList, true) => {
            return tr_args(
                "a11y_i18n.plural.chat.tools.todo.many.present",
                &[("n", Arg::Usize(count))],
            );
        }
        (C::Other, false) => "chat.tools.other.past",
        (C::Other, true) => "chat.tools.other.present",
    };
    tr_args(id, &[("n", Arg::Usize(count))])
}

/// The verb for a category and phase. `None` means the row names the tool itself instead.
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

/// The row target: reads and edits name the file's basename.
pub(in crate::view) fn tool_row_target(
    category: icons::ToolCategory,
    name: &str,
    detail: &str,
) -> String {
    use icons::ToolCategory as C;
    let detail = lumen_core::session::tool_target(name, detail.trim());
    if matches!(category, C::Read | C::FileChange)
        && !detail.contains(char::is_whitespace)
        && detail.contains('/')
        && let Some(base) = detail.rsplit('/').find(|part| !part.is_empty())
    {
        return lumen_core::visible::reveal(base).into_owned();
    }
    lumen_core::visible::reveal(detail).into_owned()
}

/// Tool activity line, at least 24px high with 6px gaps: a 14px category glyph, the faint verb,
/// then the target in the chat foreground. A command row shows the command alone (its verb is
/// screen-reader text); a failed call tints the glyph with the destructive colour at 70%. Shell
/// commands carry their exit code at the end.
pub(in crate::view) fn activity_row_from_note(
    state: &State,
    tool: &crate::state::ToolNote,
    chat_w: f32,
    toggle_key: &str,
    detail_key: &str,
    has_detail: bool,
    expanded: bool,
) -> El {
    let category = icons::tool_category(&tool.name);
    let phase = tool_phase(&tool.status);
    let verb_text = if tool.name == lumen_provider::SUBAGENT_MESSAGE {
        Some(tr("chat_agents.subagent.said"))
    } else if tool.name == lumen_provider::SUBAGENT_BUDGET {
        Some(tr("chat_agents.subagent.budget_row"))
    } else if tool.name == lumen_provider::RESPONSE_STOPPED {
        Some(tr("chat_agents.response_stopped"))
    } else {
        tool_row_verb(category, phase)
    };
    let target_text = if tool.name == lumen_provider::RESPONSE_STOPPED {
        lumen_i18n::error_text::localize(&tool.detail)
    } else {
        tool_row_target(category, &tool.name, &tool.detail)
    };
    let command_alone =
        category == icons::ToolCategory::Command && verb_text.is_some() && !target_text.is_empty();
    let mcp_parts: Option<(&str, &str)> = if category == icons::ToolCategory::Mcp {
        tool.name
            .strip_prefix("mcp__")
            .and_then(|rest| rest.split_once("__"))
    } else {
        None
    };
    // Rows that name no verb fall back to the tool's own name; a command with no target shows
    // its verb. MCP names render as `server / tool`.
    let label_text = if command_alone || mcp_parts.is_some() {
        None
    } else {
        Some(verb_text.unwrap_or_else(|| {
            lumen_core::visible::reveal(&humanize_tool(&tool.name)).into_owned()
        }))
    };
    let exit_text = if category == icons::ToolCategory::Command {
        tool.result
            .trim_end()
            .strip_prefix("exit code: ") // i18n-ignore
            .map(|rest| {
                rest.split_once('\n')
                    .map_or(rest, |(code, _)| code)
                    .trim()
                    .to_owned()
            })
            .filter(|code| !code.is_empty())
    } else {
        None
    };
    let exit_label = exit_text
        .as_ref()
        .map(|code| tr_args("chat.tool.exit_code", &[("code", Arg::Str(code))]));
    let exit_w = exit_label.as_ref().map_or(0.0, |label| {
        6.0 + text_width_px(label, FS_SMALL, false).ceil() + 1.0
    });
    let hovered = is_hovered(state, toggle_key);
    let mut row_el = row()
        .key(toggle_key)
        .role("button")
        .checked(expanded)
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_SM)
        .align(Align::Center)
        .label(lumen_core::visible::reveal(&tool.name).into_owned())
        .child(El::icon(
            icons::svg(category.icon()),
            ICON_MD,
            if phase == ToolPhase::Failed {
                wash(red(), 178)
            } else {
                dim()
            },
        ));
    let chevron_w = if has_detail { 14.0 + 6.0 } else { 0.0 };
    let mut used = 14.0 + 6.0 + chevron_w;
    if let Some((server, tool_name)) = mcp_parts {
        let room = (chat_w - used - exit_w - 4.0).max(60.0);
        let server_max = (room * 0.45).max(32.0);
        let server_shown = fit_text(
            &lumen_core::visible::reveal(server),
            FS_BODY,
            server_max,
            false,
        );
        let server_w = text_width_px(&server_shown, FS_BODY, false).ceil() + 1.0;
        let slash_w = text_width_px("/", FS_BODY, false).ceil() + 1.0;
        let tool_room = (room - server_w - slash_w - 12.0).max(24.0);
        let tool_shown = fit_text(
            &lumen_core::visible::reveal(tool_name),
            FS_BODY,
            tool_room,
            false,
        );
        let tool_w = text_width_px(&tool_shown, FS_BODY, false).ceil() + 1.0;
        used += server_w + 6.0 + slash_w + 6.0 + tool_w + 6.0;
        row_el = row_el
            .child(
                El::text(server_shown, FS_BODY, dim())
                    .size(Size::Fixed(server_w), Size::Fixed(LINE_H_BODY)),
            )
            .child(
                El::text("/", FS_BODY, dim()).size(Size::Fixed(slash_w), Size::Fixed(LINE_H_BODY)),
            )
            .child(
                El::text(tool_shown, FS_BODY, dim())
                    .size(Size::Fixed(tool_w), Size::Fixed(LINE_H_BODY)),
            );
    } else if let Some(label_text) = label_text {
        let label = fit_text(&label_text, FS_BODY, 200.0, false);
        let label_w = text_width_px(&label, FS_BODY, false);
        used += label_w + 1.0 + 6.0;
        row_el = row_el.child(
            El::text(label, FS_BODY, dim())
                .size(Size::Fixed(label_w + 1.0), Size::Fixed(LINE_H_BODY)),
        );
    }
    if !target_text.is_empty() {
        let room = (chat_w - used - exit_w - 4.0).max(40.0);
        let target = fit_text(&target_text, FS_BODY, room, false);
        let target_w = text_width_px(&target, FS_BODY, false).ceil() + 1.0;
        let path_detail = lumen_core::session::tool_target(&tool.name, tool.detail.trim());
        let openable = matches!(
            category,
            icons::ToolCategory::Read | icons::ToolCategory::FileChange
        ) && !path_detail.is_empty()
            && !path_detail.contains(char::is_whitespace)
            && path_detail.contains('/');
        if openable {
            let path = path_detail.to_owned();
            let key = format!("{toggle_key}.file");
            let hovered_file = is_hovered(state, &key);
            row_el = row_el.child(
                crate::view::widgets::press::Pressable::new(key, path_detail.to_owned()).build(
                    row()
                        .role("link")
                        .label(lumen_core::visible::reveal(path_detail).into_owned())
                        .size(
                            Size::Fixed(target_w.min(room)),
                            Size::Fixed(CONTROL_COMPACT),
                        )
                        .align(Align::Center)
                        .child(fixed_label(
                            &target,
                            FS_BODY,
                            if hovered_file { fg_text() } else { fg_body() },
                            LINE_H_BODY,
                        )),
                    move |s: &mut State| s.open_file(&path),
                ),
            );
        } else {
            row_el = row_el.child(fixed_label(&target, FS_BODY, fg_body(), LINE_H_BODY));
        }
    }
    if has_detail {
        let glyph_color = if hovered || expanded {
            fg_body()
        } else {
            dim()
        };
        row_el = row_el.child(
            El::icon(icons::svg(AppIcon::ChevronRight), ICON_MD, glyph_color).rotate_eased(
                if expanded {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                },
            ),
        );
    }
    if has_detail {
        let detail_key = detail_key.to_owned();
        row_el = row_el.on_press(move |s: &mut State| s.toggle_details(detail_key.clone()));
    }
    if let (Some(label), Some(code)) = (exit_label, exit_text) {
        let label_w = text_width_px(&label, FS_SMALL, false).ceil() + 1.0;
        let color = if code == "0" { dim() } else { red() };
        row_el = row_el.child(spacer()).child(
            El::text(label, FS_SMALL, color).size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    row_el
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The built-in agent's details start with the tool's name; a row names the tool once.
    #[test]
    fn a_row_target_drops_the_repeated_tool_name() {
        let target =
            |name: &str, detail: &str| tool_row_target(icons::tool_category(name), name, detail);
        assert_eq!(target("read_file", "read_file src/retry.rs"), "retry.rs");
        assert_eq!(
            target("edit", "edit src/backoff_tests.rs"),
            "backoff_tests.rs"
        );
        assert_eq!(
            target("run_command", "run_command cargo test"),
            "cargo test"
        );
        assert_eq!(target("search_files", "reset_delay"), "reset_delay");
    }
}
