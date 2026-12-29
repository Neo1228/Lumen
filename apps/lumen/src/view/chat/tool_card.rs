//! Output card under an expanded tool row: a shell command shows its exit status and output,
//! other tools show their result, web searches show their parsed result list. Every row opens
//! its own detail; output is capped at 14 lines with a "Show full output" toggle and never drops
//! middle lines. Copy buttons take the output (and the command).

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::state::ToolNote;
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::chat::tools::{ToolPhase, tool_phase};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, mono_width, text_width_px};
use crate::view::theme::ICON_SM;
use crate::view::theme::{
    FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, dim, edges, fg_body, fg_text, green, inline_code,
    muted, red,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{is_hovered, spacer};
use lumen_i18n::Arg;

/// First line of a shell tool result (written by the shell tool, not UI text).
const EXIT_PREFIX: &str = "exit code: "; // i18n-ignore
/// Maximum inline detail characters before the reference asks for the full output.
const MAX_DETAIL_CHARS: usize = 4000;
/// Lines shown while the card is collapsed (`max-h-64`).
const VISIBLE_LINES: usize = 14;
/// Most search hits listed.
const MAX_SEARCH_HITS: usize = 8;
/// Header row, line and padding heights.
const HEADER_H: f32 = 28.0;
const LINE_H: f32 = 16.0;
const PAD_BOTTOM: f32 = SPACE_MD;
/// Space under the card.
const GAP_BELOW: f32 = SPACE_SM;
/// Left indent: under the tool row's text, past its glyph.
const INDENT: f32 = 20.0;

/// Parsed web-search result list from a JSON-ish tool result.
fn web_search_hits(result: &str) -> Vec<(String, String)> {
    let mut hits: Vec<(String, String)> = Vec::new();
    let mut rest = result;
    while let Some(at) = rest.find("\"url\"") {
        // i18n-ignore
        let after = &rest[at + 5..];
        let Some(colon) = after.find(':') else {
            break;
        };
        let value = after[colon + 1..].trim_start();
        if !value.starts_with('"') {
            rest = &after[colon + 1..];
            continue;
        }
        let Some(end) = value[1..].find('"') else {
            // i18n-ignore
            break;
        };
        let url = value[1..=end].trim().to_owned();
        // The object around this url carries its title.
        let obj_start = result[..result.len() - rest.len() + at]
            .rfind('{')
            .unwrap_or(0);
        let obj_end = result[result.len() - rest.len() + at..]
            .find('}')
            .map_or(result.len(), |offset| {
                result.len() - rest.len() + at + offset
            });
        let object = &result[obj_start..obj_end.min(result.len())];
        let title = object
            .find("\"title\"") // i18n-ignore
            .and_then(|t| {
                let after_title = &object[t + 7..];
                let colon = after_title.find(':')?;
                let val = after_title[colon + 1..].trim_start();
                if !val.starts_with('"') {
                    return None;
                }
                let close = val[1..].find('"')?;
                Some(val[1..=close].trim().replace("\\\"", "\""))
            })
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| url.clone());
        if (url.starts_with("http://") || url.starts_with("https://"))
            && !url.contains(' ')
            && !hits.iter().any(|(_, seen)| seen == &url)
        {
            hits.push((title, url));
            if hits.len() >= MAX_SEARCH_HITS {
                break;
            }
        }
        rest = &value[end + 1..];
    }
    hits
}

/// How a card reads a tool result.
struct Parsed {
    /// Shell exit code text (`0`, `1`, `signal/timeout`), commands only.
    exit: Option<String>,
    /// Output lines (head capped while collapsed by the renderer).
    lines: Vec<String>,
    /// Total output lines before the visible cap.
    total_lines: usize,
    /// Whole output for the copy button and the expanded view (without the exit-code line).
    output: String,
    /// The result failed (tool status failed or a non-zero shell exit).
    failed: bool,
    /// Parsed web-search result list (empty for other tools or unparsable results).
    hits: Vec<(String, String)>,
    /// Whether this call is a shell command.
    is_command: bool,
}

fn parse(tool: &ToolNote) -> Option<Parsed> {
    let result = tool.result.trim_end();
    if result.trim().is_empty() {
        return None;
    }
    let category = icons::tool_category(&tool.name);
    let is_command = category == icons::ToolCategory::Command;
    let is_web = category == icons::ToolCategory::WebSearch;
    let (exit, body) = match (is_command, result.strip_prefix(EXIT_PREFIX)) {
        (true, Some(rest)) => {
            let (code, body) = rest.split_once('\n').unwrap_or((rest, ""));
            (Some(code.trim().to_owned()), body)
        }
        _ => (None, result),
    };
    let hits = if is_web {
        web_search_hits(body)
    } else {
        Vec::new()
    };
    let truncated_body = if hits.is_empty() && body.chars().count() > MAX_DETAIL_CHARS {
        let head: String = body.chars().take(MAX_DETAIL_CHARS).collect();
        format!("{head}…") // i18n-ignore
    } else {
        body.to_owned()
    };
    let all: Vec<&str> = truncated_body.lines().collect();
    let total = all.len();
    if exit.is_none() && all.is_empty() && hits.is_empty() {
        return None;
    }
    let failed = tool_phase(&tool.status) == ToolPhase::Failed
        || exit.as_deref().is_some_and(|code| code != "0");
    Some(Parsed {
        exit,
        lines: all.iter().map(|line| (*line).to_owned()).collect(),
        total_lines: total,
        output: body.to_owned(),
        failed,
        hits,
        is_command,
    })
}

fn search_card_height(parsed: &Parsed) -> f32 {
    if parsed.hits.is_empty() {
        return 0.0;
    }
    // `p-2` (16) around 16px rows with 2px gaps, plus the shell around the card.
    16.0 + parsed.hits.len() as f32 * 16.0
        + (parsed.hits.len().saturating_sub(1)) as f32 * 2.0
        + GAP_BELOW
}

/// Height the card adds under its row while collapsed (0 when the tool has no output).
pub(in crate::view) fn tool_card_height(tool: &ToolNote) -> f32 {
    parse(tool).map_or(0.0, |parsed| {
        if !parsed.hits.is_empty() {
            return search_card_height(&parsed);
        }
        let shown = parsed.total_lines.clamp(1, VISIBLE_LINES);
        let clipped =
            parsed.total_lines > VISIBLE_LINES || parsed.output.chars().count() > MAX_DETAIL_CHARS;
        HEADER_H + shown as f32 * LINE_H + if clipped { 32.0 } else { 0.0 } + PAD_BOTTOM + GAP_BELOW
    })
}

fn copy_button(state: &State, key: String, label: String, text: String, what: &'static str) -> El {
    let hovered = is_hovered(state, &key);
    let copied = state.copy_feedback(&key);
    let feedback_key = key.clone();
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &key,
            &label,
            icons::svg(if copied {
                AppIcon::Check
            } else {
                AppIcon::Copy
            }),
        )
        .icon_size(ICON_SM)
        .ink(if copied || hovered {
            t().accent_foreground
        } else {
            dim()
        })
        .fill(if copied || hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD),
        move |s: &mut State| s.copy_with_feedback(&text, what, &feedback_key),
    )
}

/// Web-search hits: listed titles with their muted URL, each opening the link.
fn search_results(state: &State, parsed: &Parsed, card_w: f32, key: &str) -> (f32, El) {
    let height = search_card_height(parsed);
    let inner_w = (card_w - 18.0).max(60.0);
    let mut list = col()
        .key(format!("tool.search.{key}"))
        .role("list")
        .label(tr("chat.tool.output"))
        .size(Size::Fixed(card_w), Size::Fixed(height - GAP_BELOW))
        .fill(t().chat_code_surface)
        .border(t().chat_code_border, 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::xy(SPACE_MD, SPACE_MD))
        .gap(SPACE_2XS);
    for (index, (title, url)) in parsed.hits.iter().enumerate() {
        let row_key = format!("tool.link.{key}.{index}");
        let hovered = is_hovered(state, &row_key);
        let url_w = (text_width_px(url, FS_SMALL, false) + 1.0).ceil();
        // A result's title and address come from the web: hidden characters are shown.
        let title = &*lumen_core::visible::reveal(title);
        let title_room = (inner_w - url_w - 6.0).max(40.0);
        let title_shown = fit_mono_head(title, FS_SMALL, title_room);
        let title_w = text_width_px(&title_shown, FS_SMALL, false).ceil() + 1.0;
        let color = if hovered { fg_text() } else { fg_body() };
        let link = url.clone();
        let title_el = if title_shown == *url {
            El::text(fit_mono_head(title, FS_SMALL, inner_w), FS_SMALL, color)
                .size(Size::Fixed(inner_w), Size::Fixed(16.0))
        } else {
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(
                    El::text(title_shown, FS_SMALL, color)
                        .size(Size::Fixed(title_w), Size::Fixed(16.0)),
                )
                .child(
                    El::text(
                        fit_mono_head(url, FS_SMALL, inner_w - title_w - 6.0),
                        FS_SMALL,
                        dim(),
                    )
                    .size(
                        Size::Fixed(url_w.min(inner_w - title_w - 6.0).max(1.0)),
                        Size::Fixed(16.0),
                    ),
                )
        };
        list = list.child(
            row()
                .key(row_key)
                .role("link")
                .label(url.clone())
                .size(Size::Fixed(inner_w), Size::Fixed(16.0))
                .on_press(move |s: &mut State| s.open_chat_link(&link))
                .child(title_el),
        );
    }
    let item = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(INDENT, 0.0, 0.0, GAP_BELOW))
        .child(list);
    (height, item)
}

/// The card for `tool`, keyed under `key` (unique per tool row), or `None` without output.
pub(in crate::view) fn tool_card(
    state: &State,
    tool: &ToolNote,
    key: &str,
    chat_w: f32,
) -> Option<(f32, El)> {
    let parsed = parse(tool)?;
    let card_w = (chat_w - INDENT).max(120.0);
    if !parsed.hits.is_empty() {
        return Some(search_results(state, &parsed, card_w, key));
    }
    let full_key = format!("tool.full.{key}");
    let full = state.is_detail_expanded(&full_key);
    let clipped =
        parsed.total_lines > VISIBLE_LINES || parsed.output.chars().count() > MAX_DETAIL_CHARS;
    let shown_lines = if full {
        parsed.lines.len()
    } else {
        parsed.total_lines.min(VISIBLE_LINES)
    };
    let height = HEADER_H
        + (shown_lines.max(1)) as f32 * LINE_H
        + if clipped { 32.0 } else { 0.0 }
        + PAD_BOTTOM
        + GAP_BELOW;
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
    let status_w = (text_width_px(&status_text, FS_TINY, true) + 1.0).ceil();
    let mut header = row()
        .size(Size::Fixed(card_w - 14.0), Size::Fixed(HEADER_H))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            El::text(status_text.clone(), FS_TINY, status_color)
                .medium()
                .size(Size::Fixed(status_w), Size::Fixed(16.0)),
        )
        .child(spacer());
    if parsed.is_command && !tool.detail.is_empty() {
        header = header.child(copy_button(
            state,
            format!("tool.copy.cmd.{key}"),
            tr("chat.tool.copy_command"),
            lumen_core::session::tool_target(&tool.name, &tool.detail).to_owned(),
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
        .padding(edges(SPACE_XL, 0.0, 0.0, 0.0))
        .gap(0.0)
        .child(header);
    let body_color = if parsed.failed { red() } else { fg_body() };
    for line in parsed.lines.iter().take(shown_lines) {
        let shown = fit_mono_head(line, FS_TINY, inner_w);
        let width = (mono_width(&shown, FS_TINY) + 1.0).ceil().min(inner_w);
        card = card.child(
            El::mono(shown, FS_TINY, body_color)
                .size(Size::Fixed(width.max(1.0)), Size::Fixed(LINE_H)),
        );
    }
    if clipped {
        let label = if full {
            tr("chat_agents.tool.show_less")
        } else {
            tr("chat_agents.tool.show_full")
        };
        let toggle_key = format!("tool.full.toggle.{key}");
        let hovered = is_hovered(state, &toggle_key);
        let detail_key = full_key;
        let label_w = (text_width_px(&label, FS_SMALL, true) + 1.0).ceil();
        let button = crate::view::widgets::press::Pressable::new(toggle_key, label.clone())
            .rest(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(full)
                    .size(Size::Fixed(label_w + 12.0), Size::Fixed(24.0))
                    .radius(RADIUS_MD)
                    .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
                    .align(Align::Center)
                    .child(
                        El::text(
                            label,
                            FS_SMALL,
                            if hovered {
                                t().accent_foreground
                            } else {
                                dim()
                            },
                        )
                        .medium()
                        .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                    ),
                move |s: &mut State| s.toggle_details(detail_key.clone()),
            );
        let mut footer = row()
            .size(Size::Fixed(inner_w), Size::Fixed(32.0))
            .align(Align::Center);
        if !full && parsed.total_lines > VISIBLE_LINES {
            let note = tr_args(
                "chat_agents.tool.truncated",
                &[("n", Arg::Usize(VISIBLE_LINES))],
            );
            let note_room = (inner_w - label_w - 18.0).max(40.0);
            let note_shown = fit_mono_head(&note, FS_TINY, note_room);
            let note_w = text_width_px(&note_shown, FS_TINY, false).ceil() + 1.0;
            footer = footer
                .child(
                    El::text(note_shown, FS_TINY, dim())
                        .size(Size::Fixed(note_w.min(note_room)), Size::Fixed(16.0)),
                )
                .child(spacer());
        } else {
            footer = footer.child(spacer());
        }
        card = card.child(footer.child(button));
    }
    let item = row()
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .padding(edges(INDENT, 0.0, 0.0, GAP_BELOW))
        .child(card);
    Some((height, item))
}

#[cfg(test)]
mod tests {
    use super::web_search_hits;

    #[test]
    fn web_search_hits_read_titles_and_http_urls_only() {
        let raw = r#"[{"title":"Lumen docs","url":"https://lumen.test/docs"},{"title":"Bad","url":"javascript:alert(1)"},{"title":"","url":"http://example.test/a"},{"title":"Dup","url":"https://lumen.test/docs"}]"#;
        let hits = web_search_hits(raw);
        assert_eq!(
            hits,
            vec![
                (
                    "Lumen docs".to_string(),
                    "https://lumen.test/docs".to_string()
                ),
                (
                    "http://example.test/a".to_string(),
                    "http://example.test/a".to_string()
                ),
            ]
        );
        assert!(web_search_hits("plain output").is_empty());
    }
}
