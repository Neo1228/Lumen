//! User and assistant message items: bubble, Markdown body, hover action rows and the copy/fork/retry buttons.

use crate::icons::{self, AppIcon};
use crate::markdown::Block;
use crate::state::Msg;
use crate::theme_tokens::SPACE_3XL_PLUS;
use crate::theme_tokens::SPACE_MD;
use crate::view::chat::blocks::{InChat, Lines, build_markdown_items_in, plain_len, wrapped_plain};
use crate::view::chat::inline::{rich_line, rich_line_boundaries, wrap_inline_to_width};
use crate::view::chat::select;
use crate::view::chat::subagents;
use crate::view::chat::tools::{ToolPhase, tool_phase, tool_run_sentence};
use crate::view::chat::window::{Column, Items, MemoKey, MemoKind, Span, WHOLE_ROWS, memo};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_SMALL, RADIUS_MD, bubble_fill, dim, edges, fg_body, fg_text, inline_code, muted,
    over, red,
};
use crate::view::theme::{FS_MD, RADIUS_XL};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::feedback::error_box;
use crate::view::widgets::{
    META_TOGGLE_H, blank, fixed_label, ghost_hover_fill, is_hovered, meta_toggle,
    msg_action_button, msg_action_button_toned, spacer,
};
use lumen_core::session::FailedOn;
use lumen_i18n::Arg;
use lumen_state::{ErrorAction, split_error_detail};

pub(in crate::view) use lumen_core::session::reply_quote;

mod actions;
mod bubble;
mod errors;
mod tool_run;

#[cfg(test)]
pub(in crate::view) use actions::msg_group_hovered;
pub(in crate::view) use actions::{
    ASSISTANT_ACTIONS_H, USER_ACTIONS_H, assistant_actions_item, user_actions_item,
};
pub(in crate::view) use bubble::{
    ATTACH_ROW_H, USER_FOLD_BTN_H, USER_FOLD_MAX_H, message_body, user_item,
};
pub(in crate::view) use errors::DECISION_H;
use errors::{
    decision_call, decision_row, error_items, recovery_button, retry_button, with_failures,
};
pub(in crate::view) use tool_run::worked_fold;
use tool_run::{ToolRunHeader, tool_run_header};

#[expect(
    clippy::too_many_arguments,
    reason = "one call site; the arguments are the per-message facts `message_items` holds"
)]
pub(in crate::view) fn assistant_items(
    state: &State,
    session_id: &str,
    index: usize,
    msg: &Msg,
    streaming: bool,
    chat_w: f32,
    blocks: &[Block],
    chat: InChat,
    span: Span,
) -> Items {
    let mut items = Column::new(span);
    let key = format!("{session_id}:{index}");
    // A failed reply keeps what was said; the failure gets its own card under it.
    let failure = msg.error.then(|| split_error_detail(&msg.text)).flatten();
    let said = failure.map(|(partial, _, _)| state.markdown_blocks(partial));
    let blocks = said.as_deref().unwrap_or(blocks);
    let focus = chat.focus;
    let expanded = state.is_detail_expanded(&key);
    let process_shown = process_summary(
        state,
        &mut items,
        msg,
        (&key, chat_w),
        (streaming, expanded),
    );
    // What was said before the first call introduces it, so it reads above the calls.
    let lead = msg
        .lead
        .filter(|_| !msg.tools.is_empty())
        .and_then(|lead| msg.text.get(..lead))
        .map_or(0, |intro| {
            state.markdown_blocks(intro).len().min(blocks.len())
        });
    let (intro, blocks) = blocks.split_at(lead);
    if !intro.is_empty() {
        let mark = select::mark();
        let built =
            build_markdown_items_in(state, intro, chat_w, 13.0, fg_body(), chat, items.rest());
        select::shift(mark, items.len(), 0);
        items.append(built);
    }
    // Where the answer starts in the message's plain text: after what was said before the calls.
    let answer_start = if select::enabled() || focus.is_some() {
        intro.iter().map(|block| plain_len(block) + 2).sum()
    } else {
        0
    };
    if process_shown && !msg.tools.is_empty() {
        tool_run(
            state,
            &mut items,
            msg,
            (&key, chat_w),
            (streaming, expanded),
        );
    }
    decision_lines(state, &mut items, msg, (&key, chat_w));
    if msg.text.trim().is_empty() && streaming {
        items.push(30.0, |_| {
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(
                    El::text(tr("chat.working"), FS_MD, muted())
                        .shimmer(fg_text())
                        .fit_content()
                        .height(Size::Fixed(20.0)),
                )
        });
    } else {
        let text_color = if msg.error && failure.is_none() {
            red()
        } else {
            fg_body()
        };
        let mark = select::mark();
        let built = build_markdown_items_in(
            state,
            blocks,
            chat_w,
            13.0,
            text_color,
            InChat {
                first_code: intro
                    .iter()
                    .filter(|block| matches!(block, Block::Code { .. }))
                    .count(),
                plain_start: answer_start,
                ..chat
            },
            items.rest(),
        );
        select::shift(mark, items.len(), 0);
        items.append(built);
    }
    if let Some((_, lead, detail)) = failure {
        error_items(
            &mut items,
            state,
            lead,
            detail,
            format!("{key}:error"),
            chat_w,
        );
    }
    if !streaming {
        let claims = state.evidence_claims(session_id, &msg.text);
        items.extend(crate::view::evidence::claim_items(
            state, session_id, index, &claims, chat_w,
        ));
    }
    items.push(22.0, |_| blank(22.0));
    items.finish()
}

/// The "Worked for" line and the reasoning; true while the turn's process is shown.
fn process_summary(
    state: &State,
    items: &mut Column,
    msg: &Msg,
    (key, chat_w): (&str, f32),
    (streaming, expanded): (bool, bool),
) -> bool {
    let toggle_key = key.to_owned();
    // A finished turn's process (reasoning and tool calls) is one "Worked for N" line.
    let fold = worked_fold(msg, streaming);
    if let Some(secs) = fold {
        let label = tr_args(
            "chat_agents.turn.worked_for",
            &[(
                "duration",
                Arg::Str(&crate::view::text::format_duration(u64::from(secs).max(1))),
            )],
        );
        let failed = subagents::top_level(&msg.tools)
            .iter()
            .filter(|tool| tool_phase(&tool.status) == ToolPhase::Failed)
            .count();
        let failed = (failed > 0).then(|| {
            tr_args(
                "chat_agents.tool.failed_count",
                &[("n", Arg::Usize(failed))],
            )
        });
        let fold_key = format!("thread.worked.{key}");
        items.push(META_TOGGLE_H, |_| {
            let toggle = meta_toggle(
                AppIcon::Wrench,
                &label,
                &fold_key,
                toggle_key.clone(),
                expanded,
                is_hovered(state, &fold_key),
                true,
            );
            match &failed {
                Some(failed) => with_failures(toggle, &label, failed),
                None => toggle,
            }
        });
    }
    let process_shown = fold.is_none() || expanded;
    let thought_label = if let Some(secs) = msg.thought_secs {
        tr_args(
            "chat.thought_for",
            &[(
                "duration",
                Arg::Str(&crate::view::text::format_duration(u64::from(secs).max(1))),
            )],
        )
    } else if streaming {
        tr("chat.reasoning")
    } else {
        String::new()
    };
    if process_shown && (!thought_label.is_empty() || !msg.thought.is_empty()) {
        let label = if thought_label.is_empty() {
            tr("chat.thought")
        } else {
            thought_label
        };
        items.push(META_TOGGLE_H, |_| {
            meta_toggle(
                AppIcon::Brain,
                &label,
                &format!("thread.thought.{key}"),
                toggle_key.clone(),
                expanded,
                is_hovered(state, &format!("thread.thought.{key}")),
                true,
            )
        });
        if expanded && !msg.thought.trim().is_empty() {
            // `NativeChatReasoningBody`: `mt-1 pl-5.5` faint prose at text-sm (13px / 20px).
            items.push(4.0, |_| blank(4.0));
            for line in wrapped_plain(msg.thought.trim(), FS_BODY, chat_w - 22.0).iter() {
                items.push(20.0, |_| {
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(20.0))
                        .padding(edges(SPACE_3XL_PLUS, 0.0, 0.0, 0.0))
                        .child(fixed_label(line, FS_BODY, dim(), 20.0))
                });
            }
            items.push(6.0, |_| blank(6.0));
        }
    }
    process_shown
}

/// The header of the turn's tool calls, and the calls while it is open.
fn tool_run(
    state: &State,
    items: &mut Column,
    msg: &Msg,
    (key, chat_w): (&str, f32),
    (streaming, expanded): (bool, bool),
) {
    let toggle_key = key.to_owned();
    // A tool left "running" by a turn that has ended reads in the past tense.
    let live = streaming
        || (state.turn_activity().is_some()
            && msg
                .tools
                .iter()
                .any(|tool| tool_phase(&tool.status) == ToolPhase::Running));
    // A subagent's own steps are listed under its row, not counted with the main agent's.
    let top = subagents::top_level(&msg.tools);
    let sentence = tool_run_sentence(&top, live);
    // `nativeChatToolRunIconName`: the shared category's glyph, the generic wrench when mixed.
    let run_icon = {
        let first = icons::tool_category(&top[0].name);
        if top
            .iter()
            .all(|tool| icons::tool_category(&tool.name) == first)
        {
            first.icon()
        } else {
            AppIcon::Wrench
        }
    };
    // `runSucceeded` after settlement: a faint check ends the header.
    let succeeded = !live
        && top
            .iter()
            .all(|tool| tool_phase(&tool.status) == ToolPhase::Completed);
    let interrupted = top
        .iter()
        .filter(|tool| {
            let lower = tool.status.to_lowercase();
            lower.contains("interrupt") || lower.contains("cancel") || lower.contains("stop")
        })
        .count();
    let failed = top
        .iter()
        .filter(|tool| {
            let lower = tool.status.to_lowercase();
            tool_phase(&tool.status) == ToolPhase::Failed
                && !(lower.contains("interrupt")
                    || lower.contains("cancel")
                    || lower.contains("stop"))
        })
        .count();
    let latest = if !live && top.len() > 1 {
        top.last().and_then(|last| {
            let target = crate::view::chat::tools::tool_row_target(
                icons::tool_category(&last.name),
                &last.name,
                &last.detail,
            );
            (!target.is_empty()).then_some(target)
        })
    } else {
        None
    };
    let (header_h, header) = tool_run_header(
        state,
        ToolRunHeader {
            icon: run_icon,
            sentence: &sentence,
            key: key.to_owned(),
            detail_key: toggle_key,
            expanded,
            succeeded,
            failed,
            interrupted,
            latest: latest.as_deref(),
        },
        chat_w,
    );
    items.push(header_h, |_| header);
    // NativeChatToolLine.tsx: each plain 26px line owns its detail disclosure (closed by
    // default); a tool with output gets a chevron and opens its card on press. A folded run
    // still shows the subagents at work.
    let (group_h, rows) =
        subagents::tool_rows(state, key, &msg.tools, streaming, !expanded, chat_w);
    if expanded || !rows.is_empty() {
        let mut group = col()
            .size(Size::Fixed(chat_w), Size::Fixed(group_h))
            .gap(0.0);
        for row_el in rows {
            group = group.child(row_el);
        }
        items.push(group_h, |_| group);
    }
    // 8px under the tool group, open or closed, so the answer never sits on the summary.
    items.push(8.0, |_| blank(8.0));
}

/// What was allowed or denied, with the automatic decisions on one line.
fn decision_lines(state: &State, items: &mut Column, msg: &Msg, (key, chat_w): (&str, f32)) {
    for decision in msg.decisions.iter().filter(|d| d.by.is_none()) {
        let key = if decision.allowed {
            "chat.decision.allowed"
        } else {
            "chat.decision.denied"
        };
        let call = decision_call(&decision.tool, &decision.detail);
        let text = tr_args(key, &[("call", Arg::Str(&call))]);
        items.push(DECISION_H, |_| decision_row(&text, chat_w));
    }
    let automatic = msg.decisions.iter().filter(|d| d.by.is_some()).count();
    if automatic > 0 {
        // One line however many there were; opening it names each and what allowed it.
        let detail_key = format!("{key}:auto");
        let open = state.is_detail_expanded(&detail_key);
        let toggle_key = format!("thread.auto.{key}");
        let label = tr_args("ui_polish.audit.count", &[("n", Arg::Usize(automatic))]);
        items.push(META_TOGGLE_H, |_| {
            meta_toggle(
                AppIcon::CheckCheck,
                &label,
                &toggle_key,
                detail_key,
                open,
                is_hovered(state, &toggle_key),
                true,
            )
        });
        if open {
            for decision in &msg.decisions {
                let Some(by) = &decision.by else {
                    continue;
                };
                let reason = tr(match by.as_str() {
                    "accept_edits" => "ui_polish.audit.accept_edits",
                    "auto_mode" => "ui_polish.audit.auto_mode",
                    "full_access" => "ui_polish.audit.full_access",
                    "computer_setting" => "ui_polish.audit.computer_setting",
                    "sandbox" => "ui_polish.audit.sandbox",
                    _ => "ui_polish.audit.saved_rule",
                });
                let call = decision_call(&decision.tool, &decision.detail);
                items.push(DECISION_H, |_| {
                    decision_row(&[reason, call].join(" · "), chat_w)
                });
            }
        }
    }
}

#[cfg(test)]
mod decision_tests {
    #[test]
    fn the_tool_name_is_said_once() {
        let call = super::decision_call;
        assert_eq!(
            call("write_file", "write_file a.py (9 bytes)\nx = 1"),
            "write_file a.py (9 bytes)"
        );
        assert_eq!(call("run_command", "ls"), "run_command ls");
        assert_eq!(call("edit", "editor.rs"), "edit editor.rs");
    }
}
