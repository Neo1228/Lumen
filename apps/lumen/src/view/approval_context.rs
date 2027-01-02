//! The request's context rows under an approval card's title: what the call does, why it asks
//! (`Reason:`) and the path it needs (`Needs access to:`), each a wrapped paragraph (6px apart on a
//! quiet card, 8px on a full one, 14px/20px prose, the path in the mono face).

use crate::state::{SandboxStanding, sandbox_says_more, sandbox_sentence};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{mono_width, text_width_px_weight, wrap_to_width};
use crate::view::theme::{CONTROL_INNER, FS_BODY, LINE_H_BODY, dim, fg_text, muted};
use crate::view::widgets::{fixed_label_medium, line_label};
use lumen_core::visible::{has_hidden, reveal, reveal_prose};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;
use lumen_provider::ApprovalContext;

/// Most lines one paragraph shows before it ends in an ellipsis.
const MAX_LINES: usize = 6;

/// One paragraph: an optional medium-weight lead (`Reason: `), then its text.
struct Paragraph {
    /// A warning, drawn in the warning colour.
    warn: bool,
    lead: Option<String>,
    mono: bool,
    lines: Vec<String>,
}

/// Rows of the block; each paragraph carries the gap above it, so `height` is what the block adds
/// below the element before it.
pub(super) struct ContextBlock {
    paragraphs: Vec<Paragraph>,
    gap: f32,
    quiet: bool,
}

impl ContextBlock {
    /// Put the one line about why Lumen asks first; a card too narrow for the undo badge says
    /// that there too.
    pub(super) fn lead_with(&mut self, undo: Option<&str>, why: Option<&str>, width: f32) {
        let text = [undo, why]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        if !text.is_empty() {
            self.paragraphs.insert(
                0,
                Paragraph {
                    warn: false,
                    lead: None,
                    mono: false,
                    lines: clamp_lines(wrap_to_width(&text, FS_BODY, width, false)),
                },
            );
        }
    }

    pub(super) fn height(&self) -> f32 {
        self.paragraphs
            .iter()
            .map(|p| p.lines.len() as f32 * 20.0 + self.gap)
            .sum()
    }

    /// Lines announced with the card (`alert` label).
    pub(super) fn announce(&self) -> Vec<String> {
        self.paragraphs
            .iter()
            .map(|p| {
                let text = p.lines.join(" ");
                match &p.lead {
                    Some(lead) => format!("{lead}{text}"),
                    None => text,
                }
            })
            .collect()
    }

    pub(super) fn rows(&self, indent: f32) -> Vec<El> {
        let ink = if self.quiet { dim() } else { muted() };
        let lead_ink = if self.quiet {
            crate::view::theme::fg_body()
        } else {
            fg_text()
        };
        let mut out = Vec::new();
        for p in &self.paragraphs {
            let mut body = col()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(p.lines.len() as f32 * 20.0 + self.gap),
                )
                .padding(crate::view::theme::edges(indent, self.gap, 0.0, 0.0))
                .gap(0.0);
            for (index, line) in p.lines.iter().enumerate() {
                let mut line_row = row().size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER));
                let mut rest = line.clone();
                if index == 0
                    && let Some(lead) = &p.lead
                    && let Some(tail) = line.strip_prefix(lead.as_str())
                {
                    line_row =
                        line_row.child(fixed_label_medium(lead, FS_BODY, lead_ink, LINE_H_BODY));
                    rest = tail.to_owned();
                }
                if !rest.is_empty() {
                    line_row = line_row.child(if p.mono {
                        El::mono(rest.clone(), FS_BODY, crate::view::theme::code_text()).size(
                            Size::Fixed(mono_width(&rest, FS_BODY) + 1.0),
                            Size::Fixed(LINE_H_BODY),
                        )
                    } else {
                        line_label(&rest, FS_BODY, if p.warn { t().warning } else { ink })
                    });
                }
                body = body.child(line_row);
            }
            out.push(body);
        }
        out
    }
}

/// Hard-wrap `text` into mono lines of `first` then `rest` pixels.
fn wrap_mono(text: &str, first: f32, rest: f32) -> Vec<String> {
    let cell = mono_width("0", FS_BODY).max(1.0);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut budget = first;
    for ch in text.chars() {
        let width = (current.chars().count() + 1) as f32 * cell;
        if width > budget && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            budget = rest;
        }
        current.push(ch);
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

fn clamp_lines(mut lines: Vec<String>) -> Vec<String> {
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

/// Whether what request `id` would run or write holds characters that are not drawn as written.
fn request_has_hidden(state: &State, id: u64, context: &ApprovalContext) -> bool {
    if context.blocked_path.as_deref().is_some_and(has_hidden) {
        return true;
    }
    let Some(item) = state.visible_approvals().into_iter().find(|p| p.id == id) else {
        return false;
    };
    has_hidden(&item.tool)
        || has_hidden(&item.detail)
        || item.diff().is_some_and(|preview| {
            preview.files.iter().any(|file| {
                has_hidden(&file.path)
                    || file.hunks.iter().any(|hunk| {
                        has_hidden(&hunk.header)
                            || hunk.lines.iter().any(|line| has_hidden(&line.text))
                    })
            })
        })
}

/// The context rows of pending request `id` for a card text column `width` wide.
pub(super) fn context_block(state: &State, id: u64, width: f32, quiet: bool) -> ContextBlock {
    let context = state.approval_extra(id).context;
    let mut paragraphs = Vec::new();
    let plain = |text: String, warn: bool| Paragraph {
        warn,
        lead: None,
        mono: false,
        lines: clamp_lines(wrap_to_width(&text, FS_BODY, width, false)),
    };
    if let Some(risk) = state.approval_risk(id) {
        paragraphs.push(plain(tr(risk.message_key()), true));
    }
    // Said on the card, not only when Allow is pressed: it cannot be. A cut diff says it in
    // its own rows.
    if let Some(why) = state.approval_unshowable(id)
        && state
            .visible_approvals()
            .iter()
            .any(|item| item.id == id && item.preview.is_none())
    {
        paragraphs.push(plain(tr(why), true));
    }
    if request_has_hidden(state, id, &context) {
        paragraphs.push(plain(tr("chat.approval.hidden_characters"), true));
    }
    if context.leaves {
        paragraphs.push(plain(tr("chat_agents.sandbox.leave_ask"), true));
    }
    if context.network {
        paragraphs.push(plain(tr("chat_agents.sandbox.network_ask"), true));
    }
    // The card's line about where a command runs says the rest.
    let said = context.reach.is_some();
    let standing = context.sandbox;
    if let Some(standing) = standing.filter(|now| !said || sandbox_says_more(*now)) {
        let refused = matches!(standing, SandboxStanding::Refused(_));
        paragraphs.push(plain(sandbox_sentence(standing), refused));
    }
    if !context.secrets.is_empty() {
        let names = context.secrets.join(", ");
        let text = tr_args(
            "chat_agents.secret.receives",
            &[("names", Arg::Str(&names))],
        );
        paragraphs.push(plain(text, true));
    }
    if let Some(who) = context.subagent.as_ref() {
        let text = tr_args(
            "chat_agents.subagent.from",
            &[("name", Arg::Str(&reveal_prose(&who.label)))],
        );
        paragraphs.push(plain(text, false));
    }
    let place = || {
        let place = state.approval_location(id)?;
        let place = reveal(&place);
        Some(tr_args(
            "chat_agents.runs_in",
            &[("place", Arg::Str(&place))],
        ))
    };
    if let Some(text) = state.approval_reach(id).or_else(place) {
        paragraphs.push(plain(text, false));
    }
    if state.approval_is_unknown(id) {
        paragraphs.push(plain(tr("permission.card.unknown"), false));
    }
    if let Some(text) = context.description.as_deref() {
        paragraphs.push(Paragraph {
            warn: false,
            lead: None,
            mono: false,
            lines: clamp_lines(wrap_to_width(&reveal_prose(text), FS_BODY, width, false)),
        });
    }
    if let Some(text) = context.reason.as_deref() {
        let lead = format!("{}: ", tr("chat.approval.reason"));
        let combined = format!("{lead}{}", reveal_prose(text));
        paragraphs.push(Paragraph {
            warn: false,
            lead: Some(lead),
            mono: false,
            lines: clamp_lines(wrap_to_width(&combined, FS_BODY, width, false)),
        });
    }
    if let Some(path) = context.blocked_path.as_deref() {
        let lead = format!("{}: ", tr("chat.approval.needs_access"));
        let lead_w = text_width_px_weight(&lead, FS_BODY, FontWeight::Medium).ceil() + 1.0;
        let mut lines = wrap_mono(&reveal(path), (width - lead_w).max(40.0), width);
        if let Some(first) = lines.first_mut() {
            first.insert_str(0, &lead);
        }
        paragraphs.push(Paragraph {
            warn: false,
            lead: Some(lead),
            mono: true,
            // What access is asked for is never cut.
            lines,
        });
    }
    ContextBlock {
        paragraphs,
        gap: if quiet { 6.0 } else { 8.0 },
        quiet,
    }
}
