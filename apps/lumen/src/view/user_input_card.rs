//! The two cards only the person at the screen can answer: a masked field for a secret the
//! agent's next command needs, and a step to do by hand. They replace the tool approval card above
//! the composer and take no text from it.

use crate::theme_tokens::HAIRLINE;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XL};
use crate::view::approval::shield_icon;
use crate::view::approval_context::context_block;
use crate::view::approval_reply::{Look, answer};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_SMALL, ICON_LG, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, edges, fg_text, muted, over, t,
};
use crate::view::widgets::{fixed_label, fixed_label_semibold};
use lumen_core::visible::reveal_prose;
use lumen_i18n::Arg;
use lumen_state::secret_field_key;

/// Lines of the agent's reason or instructions shown.
const TEXT_LINES: usize = 8;
const LINE_H: f32 = LINE_H_BODY;
const NOTE_H: f32 = LINE_H_SMALL;
const FIELD_H: f32 = CONTROL_LARGE;
const BUTTON_H: f32 = CONTROL_LARGE;

/// What one card shows, measured once for its height and its drawing.
struct Content {
    title: String,
    lines: Vec<String>,
    /// The variable and note lines of a secret card; `None` for a manual step.
    secret: Option<(String, Vec<String>)>,
}

fn wrapped(text: &str, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .flat_map(|line| wrap_to_width(&reveal_prose(line), FS_BODY, width, false))
        .collect();
    if lines.len() > TEXT_LINES {
        lines.truncate(TEXT_LINES);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

fn content(state: &State, id: u64, inner: f32) -> Option<Content> {
    if let Some(ask) = state.approval_secret(id) {
        let note = tr(if ask.as_file {
            "chat_agents.secret.note_file"
        } else {
            "chat_agents.secret.note"
        });
        return Some(Content {
            title: tr_args("chat_agents.secret.title", &[("name", Arg::Str(&ask.name))]),
            lines: wrapped(&ask.reason, inner),
            secret: Some((ask.name, wrap_to_width(&note, FS_SMALL, inner, false))),
        });
    }
    state.approval_step(id).map(|instructions| Content {
        title: tr("chat_agents.step.title"),
        lines: wrapped(&instructions, inner),
        secret: None,
    })
}

fn inner_width(chat_w: f32) -> f32 {
    (chat_w - 34.0).max(80.0)
}

/// Card height and what assistive technology hears when it appears.
pub(super) fn metrics(state: &State, id: u64, chat_w: f32, more: bool) -> (f32, Vec<String>) {
    let inner = inner_width(chat_w);
    let Some(content) = content(state, id, inner) else {
        return (0.0, Vec::new());
    };
    let context = context_block(state, id, inner, false);
    let secret_h = content.secret.as_ref().map_or(0.0, |(_, note)| {
        8.0 + FIELD_H + 6.0 + note.len() as f32 * NOTE_H
    });
    // Border, 12px above and below, header, gap, context, text, field, [more waiting], gap,
    // buttons.
    let height = 2.0
        + 24.0
        + 24.0
        + 8.0
        + context.height()
        + content.lines.len() as f32 * LINE_H
        + secret_h
        + if more { NOTE_H + 8.0 } else { 0.0 }
        + 12.0
        + BUTTON_H;
    let mut announce = vec![content.title];
    announce.extend(context.announce());
    announce.extend(content.lines);
    announce.extend(content.secret.into_iter().flat_map(|(_, note)| note));
    (height, announce)
}

/// The card: title, the agent's words, the masked field and the two answers.
pub(super) fn card(card: El, state: &State, chat_w: f32, id: u64, more: &str, cancel: El) -> El {
    let inner = inner_width(chat_w);
    let Some(content) = content(state, id, inner) else {
        return card;
    };
    let title = fit_text(
        &content.title,
        FS_BODY,
        (inner - 32.0 - crate::view::approval::stop_run_width()).max(40.0),
        true,
    );
    let mut body = col()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .padding(edges(SPACE_XL, SPACE_LG, SPACE_XL, SPACE_LG))
        .gap(0.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(shield_icon(muted(), ICON_LG))
                .child(fixed_label_semibold(
                    &title,
                    FS_BODY,
                    fg_text(),
                    LINE_H_BODY,
                ))
                .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
                .child(cancel),
        )
        .child(row().size(Size::Grow(1.0), Size::Fixed(8.0)));
    for el in context_block(state, id, inner, false).rows(0.0) {
        body = body.child(el);
    }
    for line in &content.lines {
        body = body.child(fixed_label(line, FS_BODY, fg_text(), LINE_H));
    }
    let secret = content.secret.is_some();
    if let Some((name, note)) = &content.secret {
        let key = secret_field_key(id);
        let focused = state.tb_focused(&key);
        let fill = t().surface;
        let field = El::text_input(key, state.secret_field_shown(id), FS_BODY, fg_text())
            .role("password")
            .placeholder(tr("chat_agents.secret.placeholder"))
            .label(name.clone())
            .fill(fill)
            .border(over(if focused { t().ring } else { t().border }, fill), 1.0)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .on_input(move |s: &mut State, text: &str| s.secret_field_edit(id, text))
            .on_submit(move |s: &mut State, _: &str| s.secret_submit(id))
            .size(Size::Fixed(inner), Size::Fixed(FIELD_H));
        body = body
            .child(row().size(Size::Grow(1.0), Size::Fixed(8.0)))
            .child(field)
            .child(row().size(Size::Grow(1.0), Size::Fixed(6.0)));
        for line in note {
            body = body.child(fixed_label(line, FS_SMALL, muted(), NOTE_H));
        }
    }
    if !more.is_empty() {
        body = body
            .child(row().size(Size::Grow(1.0), Size::Fixed(8.0)))
            .child(fixed_label(more, FS_SMALL, muted(), NOTE_H));
    }
    let (confirm_label, decline_label) = if secret {
        ("chat_agents.secret.send", "chat.approval.decline")
    } else {
        ("chat_agents.step.done", "chat_agents.step.cannot")
    };
    let decline = answer(
        state,
        format!("approval.deny.{id}"),
        &tr(decline_label),
        Look::Ghost,
        false,
        false,
    )
    .on_press(move |s: &mut State| s.decide_approval(id, lumen_provider::ApprovalDecision::Deny));
    let confirm = answer(
        state,
        format!("approval.approve.{id}"),
        &tr(confirm_label),
        Look::Primary,
        false,
        secret,
    )
    .on_press(move |s: &mut State| {
        if secret {
            s.secret_submit(id);
        } else {
            s.decide_approval(id, lumen_provider::ApprovalDecision::Approve);
        }
    });
    body = body
        .child(row().size(Size::Grow(1.0), Size::Fixed(12.0)))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
                .child(decline.el)
                .child(confirm.el),
        );
    card.padding(edges(HAIRLINE, HAIRLINE, HAIRLINE, HAIRLINE))
        .gap(0.0)
        .child(body)
}
