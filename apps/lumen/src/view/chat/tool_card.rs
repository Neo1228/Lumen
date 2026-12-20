//! Output card under an expanded tool row: a shell command shows its exit status and the tail of
//! its output, other tools show the head of their result. Copy buttons take the output (and the
//! command). Heights are fixed so the transcript estimator can predict them.

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::state::ToolNote;
use crate::state::i18n::Arg;
use crate::view::chat::tools::{ToolPhase, tool_phase};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, mono_width};
use crate::view::theme::{FS_TINY, RADIUS_MD, dim, edges, fg_body, green, inline_code, muted, red};
use crate::view::widgets::{is_hovered, spacer};

/// First line of a shell tool result (written by the shell tool, not UI text).
const EXIT_PREFIX: &str = "exit code: "; // i18n-ignore
/// Lines of output a card shows.
const CARD_LINES: usize = 8;
/// Header row, line and padding heights.
const HEADER_H: f32 = 28.0;
const LINE_H: f32 = 16.0;
const PAD_BOTTOM: f32 = 8.0;
/// Space under the card.
const GAP_BELOW: f32 = 6.0;
/// Left indent: under the tool row's text, past its glyph.
const INDENT: f32 = 20.0;

/// How a card reads a tool result.
struct Parsed {
    /// Shell exit code text (`0`, `1`, `signal/timeout`), commands only.
    exit: Option<String>,
    /// Lines shown.
    lines: Vec<String>,
    /// Lines left out (before the tail, or after the head).
    omitted: usize,
    /// Whether `omitted` counts earlier lines (tail) rather than later ones (head).
    earlier: bool,
    /// Whole output for the copy button (without the exit-code line).
    output: String,
    /// The result failed (tool status failed or a non-zero shell exit).
    failed: bool,
}

fn parse(tool: &ToolNote) -> Option<Parsed> {
    let result = tool.result.trim_end();
    if result.trim().is_empty() {
        return None;
    }
    let is_command = icons::tool_category(&tool.name) == icons::ToolCategory::Command;
    let (exit, body) = match (is_command, result.strip_prefix(EXIT_PREFIX)) {
        (true, Some(rest)) => {
            let (code, body) = rest.split_once('\n').unwrap_or((rest, ""));
            (Some(code.trim().to_owned()), body)
        }
        _ => (None, result),
    };
    let all: Vec<&str> = body.lines().collect();
    let total = all.len();
    let (lines, omitted, earlier) = if is_command {
        let skip = total.saturating_sub(CARD_LINES);
        (all[skip..].to_vec(), skip, true)
    } else {
        (
            all.iter().copied().take(CARD_LINES).collect(),
            total.saturating_sub(CARD_LINES),
            false,
        )
    };
    if exit.is_none() && lines.is_empty() {
        return None;
    }
    let failed = tool_phase(&tool.status) == ToolPhase::Failed
        || exit.as_deref().is_some_and(|code| code != "0");
    Some(Parsed {
        exit,
        lines: lines.into_iter().map(str::to_owned).collect(),
        omitted,
        earlier,
        output: body.to_owned(),
        failed,
    })
}

/// Height the card adds under its row (0 when the tool has no output).
pub(in crate::view) fn tool_card_height(tool: &ToolNote) -> f32 {
    parse(tool).map_or(0.0, |parsed| {
        HEADER_H
            + (parsed.lines.len() + usize::from(parsed.omitted > 0)) as f32 * LINE_H
            + PAD_BOTTOM
            + GAP_BELOW
    })
}

fn copy_button(state: &State, key: String, label: String, text: String, what: &'static str) -> El {
    let hovered = is_hovered(state, &key);
    let copied = state.copy_feedback(&key);
    let feedback_key = key.clone();
    row()
        .button(key, label)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if copied || hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(
            icons::svg(if copied {
                AppIcon::Check
            } else {
                AppIcon::Copy
            }),
            12.0,
            if copied || hovered {
                t().accent_foreground
            } else {
                dim()
            },
        ))
        .on_press(move |s: &mut State| s.copy_with_feedback(&text, what, &feedback_key))
}

/// The card for `tool`, keyed under `key` (unique per tool row), or `None` without output.
pub(in crate::view) fn tool_card(
    state: &State,
    tool: &ToolNote,
    key: &str,
    chat_w: f32,
) -> Option<(f32, El)> {
    let parsed = parse(tool)?;
    let height = tool_card_height(tool);
    let card_w = (chat_w - INDENT).max(120.0);
    let inner_w = (card_w - 24.0).max(60.0);
    let (status_text, status_color) = match parsed.exit.as_deref() {
        Some("0") => (tr("chat.tool.exit_ok"), green()),
        Some(code) => (
            tr_args("chat.tool.exit_code", &[("code", Arg::Str(code))]),
            red(),
        ),
        None if parsed.failed => (tr("chat.tool.output"), red()),
        None => (tr("chat.tool.output"), muted()),
    };
    let status_w = (status_text.chars().count() as f32 * 7.0 + 4.0).ceil();
    let mut header = row()
        .size(Size::Fixed(card_w - 14.0), Size::Fixed(HEADER_H))
        .gap(4.0)
        .align(Align::Center)
        .child(
            El::text(status_text.clone(), FS_TINY, status_color)
                .medium()
                .size(Size::Fixed(status_w), Size::Fixed(16.0)),
        )
        .child(spacer());
    if icons::tool_category(&tool.name) == icons::ToolCategory::Command && !tool.detail.is_empty() {
        header = header.child(copy_button(
            state,
            format!("tool.copy.cmd.{key}"),
            tr("chat.tool.copy_command"),
            tool.detail.clone(),
            "command",
        ));
    }
    header = header.child(copy_button(
        state,
        format!("tool.copy.out.{key}"),
        tr("chat.tool.copy_output"),
        parsed.output.clone(),
        "output",
    ));
    let mut card = col()
        .key(format!("tool.card.{key}"))
        .role("group")
        .label(tr_args(
            "chat.tool.card_aria",
            &[("status", Arg::Str(&status_text))],
        ))
        .size(Size::Fixed(card_w), Size::Fixed(height - GAP_BELOW))
        .fill(inline_code())
        .border(t().chat_inline_code_border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(12.0, 0.0, 0.0, 0.0))
        .gap(0.0)
        .child(header);
    let note = |text: String, card: El| {
        card.child(El::text(text, FS_TINY, dim()).size(Size::Fixed(inner_w), Size::Fixed(LINE_H)))
    };
    if parsed.omitted > 0 && parsed.earlier {
        let text = tr_args("chat.tool.earlier", &[("n", Arg::Usize(parsed.omitted))]);
        card = note(text, card);
    }
    let body_color = if parsed.failed { red() } else { fg_body() };
    for line in &parsed.lines {
        let shown = fit_mono_head(line, FS_TINY, inner_w);
        let width = (mono_width(&shown, FS_TINY) + 1.0).ceil().min(inner_w);
        card = card.child(
            El::mono(shown, FS_TINY, body_color)
                .size(Size::Fixed(width.max(1.0)), Size::Fixed(LINE_H)),
        );
    }
    if parsed.omitted > 0 && !parsed.earlier {
        let text = tr_args("chat.tool.more", &[("n", Arg::Usize(parsed.omitted))]);
        card = note(text, card);
    }
    let item = row()
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .padding(edges(INDENT, 0.0, 0.0, GAP_BELOW))
        .child(card);
    Some((height, item))
}
