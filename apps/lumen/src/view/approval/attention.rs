//! What waits for a decision besides the chat's own card: bots and orchestration workers, with
//! their answers, and requests somebody else already answered, which take none.

use crate::state::approval_reading::approval_shown_text;
use crate::state::attention_list::{AttentionItem, AttentionOwner, ResolvedAttention};
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_LG};
use crate::view::composer::composer_row_height;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::queue_panel::trays;
use crate::view::text::{fit_text, fit_text_weight, humanize_tool, text_width_px};
use crate::view::theme::{FS_BODY, FS_SMALL, RADIUS_MD, dim, edges, fg_body, muted};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::controls::{
    Button, ButtonSize, ButtonSpec, ButtonVariant, IconButtonSpec, icon_button,
};
use crate::view::widgets::{blank, sized_label, spacer};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;

use super::reading::{ROW_H, excerpt_within};
use super::{Excerpt, foreign_height, shield_icon};
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_LARGE};

const HEADER_H: f32 = CONTROL_COMPACT;
const LINE_H: f32 = LINE_H_SMALL;
const ACTIONS_H: f32 = CONTROL_LARGE;
const PAD_Y: f32 = SPACE_MD;
/// Gap between the card and what sits above it.
const GAP: f32 = SPACE_SM;
const RESOLVED_H: f32 = CONTROL;
/// The requests of bots and workers; chat and agent cards are drawn as cards of their own.
fn external(state: &State) -> Vec<AttentionItem> {
    state
        .attention()
        .into_iter()
        .filter(|item| {
            matches!(
                item.owner,
                AttentionOwner::Bot { .. } | AttentionOwner::Worker { .. }
            )
        })
        .collect()
}

/// Who asks, in words.
fn owner_label(state: &State, owner: &AttentionOwner) -> String {
    match owner {
        AttentionOwner::Bot { conversation } => tr_args(
            "surfaces.attention.bot",
            &[("who", Arg::Str(&lumen_core::visible::reveal(conversation)))],
        ),
        AttentionOwner::Worker { task, .. } => tr_args(
            "surfaces.attention.worker",
            &[("who", Arg::Str(&lumen_core::visible::reveal(task)))],
        ),
        AttentionOwner::Agent(id) => {
            tr_args("surfaces.owner.agent", &[("id", Arg::Str(&id.to_string()))])
        }
        AttentionOwner::Chat { session } => session
            .as_deref()
            .and_then(|id| state.sessions().iter().find(|known| known.id == id))
            .map_or_else(
                || tr("surfaces.owner.some_chat"),
                |known| {
                    let title = lumen_core::visible::reveal_prose(&known.title);
                    tr_args("surfaces.owner.chat", &[("who", Arg::Str(&title))])
                },
            ),
    }
}

/// Where an answer came from, for the ledger's word `by`.
pub(in crate::view) fn who_phrase(by: &str) -> String {
    tr(match by {
        "local" | "app" | "user" => "surfaces.by.local",
        "phone" => "surfaces.by.phone",
        "remote" => "surfaces.by.remote",
        "chat" => "surfaces.by.chat",
        "coordinator" => "surfaces.by.coordinator",
        "timeout" => "surfaces.by.timeout",
        "cancelled" => "orchestration.state.cancelled",
        _ => "surfaces.by.other",
    })
}

/// How a resolved request ended, and from where.
fn outcome_label(allowed: bool, by: &str) -> String {
    if by == "timeout" {
        return tr("surfaces.resolved.timed_out");
    }
    let who = who_phrase(by);
    tr_args(
        if allowed {
            "surfaces.resolved.allowed"
        } else {
            "surfaces.resolved.denied"
        },
        &[("who", Arg::Str(&who))],
    )
}

/// Rows of a long request the card draws at a time: what is left above the composer and the
/// other rows, so that neither the composer nor the card's answers leave a short window.
fn rows_at_once(state: &State, chat_w: f32) -> usize {
    // Window chrome and the transcript's floor, then the card and its part controls.
    const TAKEN: f32 = 88.0 + 24.0 + 2.0 * PAD_Y + HEADER_H + 6.0 + ACTIONS_H + GAP + 28.0;
    let viewport = state.panels().viewport.1;
    let under = composer_row_height(state, chat_w, viewport - 88.0)
        + trays(state, chat_w, viewport - 88.0).total();
    let rows = state.resolved_attention().len().min(1) + state.missed_attention().min(1);
    let room = viewport - TAKEN - under - rows as f32 * RESOLVED_H - foreign_height(state);
    ((room / ROW_H).floor().max(1.0) as usize).min(state.approval_rows_at_once())
}

/// What of a request the card draws.
fn request_of(state: &State, item: &AttentionItem, chat_w: f32) -> Excerpt {
    excerpt_within(
        state,
        approval_shown_text(&item.detail),
        FS_SMALL,
        (chat_w - 48.0).max(80.0),
        rows_at_once(state, chat_w),
    )
}

fn card_height(state: &State, item: &AttentionItem, chat_w: f32) -> f32 {
    let why_h = if state.approval_unshowable(item.id).is_some() {
        LINE_H
    } else {
        0.0
    };
    2.0 * PAD_Y + HEADER_H + request_of(state, item, chat_w).height() + why_h + 6.0 + ACTIONS_H
}

/// Whether the chat's own card is up. Then a bot's or worker's request is only named: two cards
/// with two sets of answers would not fit a short window, nor say which answers which.
fn card_is_up(state: &State) -> bool {
    !state.visible_approvals().is_empty()
}

/// The resolved requests drawn: only the newest while something still waits for an answer.
fn shown_resolved(state: &State, waiting: &[AttentionItem]) -> Vec<ResolvedAttention> {
    let mut ended = state.resolved_attention();
    if card_is_up(state) || !waiting.is_empty() {
        ended.drain(..ended.len().saturating_sub(1));
    }
    ended
}

/// Height [`rows`] takes.
pub(super) fn height(state: &State, chat_w: f32) -> f32 {
    let waiting = external(state);
    let card = waiting.first().map_or(0.0, |item| {
        if card_is_up(state) {
            RESOLVED_H
        } else {
            card_height(state, item, chat_w) + GAP
        }
    });
    let rows = shown_resolved(state, &waiting).len() + state.missed_attention().min(1);
    card + rows as f32 * RESOLVED_H
}

/// The requests that were answered elsewhere, then the oldest request of a bot or a worker with
/// its answers (the rest are counted).
pub(super) fn rows(state: &State, chat_w: f32) -> Vec<El> {
    let waiting = external(state);
    let mut out = Vec::new();
    if state.missed_attention() > 0 {
        out.push(centred(RESOLVED_H, missed_row(state, chat_w)));
    }
    let shown = shown_resolved(state, &waiting);
    let folded = state.resolved_attention().len() - shown.len();
    for ended in shown {
        out.push(centred(
            RESOLVED_H,
            resolved_row(state, chat_w, &ended, folded),
        ));
    }
    if let Some(item) = waiting.first() {
        let more = waiting.len() - 1;
        if card_is_up(state) {
            out.push(centred(RESOLVED_H, waiting_row(state, chat_w, item, more)));
        } else {
            let height = card_height(state, item, chat_w);
            out.push(centred(
                height + GAP,
                card(state, chat_w, height, item, more),
            ));
        }
    }
    out
}

/// A request that waits behind the chat's own card: who asks, answered once that card is.
fn waiting_row(state: &State, chat_w: f32, item: &AttentionItem, more: usize) -> El {
    let text = owner_label(state, &item.owner);
    let note =
        (more > 0).then(|| tr_args("chat.approval.more_waiting", &[("n", Arg::Usize(more))]));
    // The count keeps its own room: a long name never pushes it off the row.
    let note_w = note.as_ref().map_or(0.0, |note| {
        text_width_px(note, FS_SMALL, false)
            .ceil()
            .min(chat_w * 0.5)
            + 1.0
    });
    let label = note
        .as_ref()
        .map_or_else(|| text.clone(), |note| format!("{text} · {note}"));
    let room = (chat_w - 48.0 - note_w - 8.0).max(40.0);
    let mut line = row()
        .key(format!("attention.waiting.{}", item.id))
        .role("status")
        .label(label)
        .size(Size::Fixed(chat_w), Size::Fixed(RESOLVED_H - 4.0))
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(shield_icon(muted(), ICON_MD))
        .child(
            El::text(
                fit_text_weight(&text, FS_SMALL, room, FontWeight::Regular),
                FS_SMALL,
                fg_body(),
            )
            .size(Size::Fixed(room), Size::Fixed(LINE_H)),
        );
    if let Some(note) = note {
        line = line.child(
            El::text(
                fit_text_weight(&note, FS_SMALL, note_w, FontWeight::Regular),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(note_w), Size::Fixed(LINE_H)),
        );
    }
    line
}

fn centred(height: f32, child: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(child)
}

fn answer_button(
    state: &State,
    key: &str,
    label: &str,
    variant: ButtonVariant,
    id: u64,
    allow: bool,
    enabled: bool,
) -> El {
    let width = (text_width_px(label, FS_SMALL, true) + 28.0)
        .max(64.0)
        .ceil();
    Button::new(
        ButtonSpec::new(key, label)
            .variant(variant)
            .size(ButtonSize::Sm24)
            .width(width)
            .enabled(enabled),
    )
    .on_press(move |s: &mut State| {
        s.answer_attention(id, allow);
    })
    .build(state)
}

fn card(state: &State, chat_w: f32, height: f32, item: &AttentionItem, more: usize) -> El {
    let id = item.id;
    let owner = owner_label(state, &item.owner);
    // A worker's request is all in its detail; a bot's also names the tool.
    let tool = if matches!(item.owner, AttentionOwner::Bot { .. }) {
        lumen_core::visible::reveal(&humanize_tool(&item.tool)).into_owned()
    } else {
        String::new()
    };
    let inner = chat_w - 24.0;
    let tool_w = if tool.is_empty() {
        0.0
    } else {
        text_width_px(&tool, FS_SMALL, false)
            .ceil()
            .min(inner * 0.4)
            + 1.0
    };
    let title = fit_text(
        &owner,
        FS_BODY,
        (inner - 20.0 - tool_w - 8.0).max(60.0),
        true,
    );
    let request = request_of(state, item, chat_w);
    let armed = state.place_answers("dock", id);
    let unread = state.approval_unread(id);
    let mut announce = owner;
    for line in &request.rows {
        announce.push_str(". ");
        announce.push_str(line);
    }
    let mut header = row()
        .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(shield_icon(dim(), ICON_MD))
        .child(sized_label(
            title,
            FS_BODY,
            fg_body(),
            LINE_H_BODY,
            FontWeight::Medium,
        ))
        .child(spacer());
    if let Some(expires) = item.expires {
        let minutes = expires
            .saturating_sub(lumen_core::timeutil::now_secs())
            .div_ceil(60);
        let left = tr_args(
            "surfaces.attention.minutes_left",
            &[("n", Arg::Usize(minutes as usize))],
        );
        announce.push_str(". ");
        announce.push_str(&left);
        header = header.child(
            El::text(left, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(LINE_H)),
        );
    }
    if !tool.is_empty() {
        header = header.child(
            El::text(
                fit_text_weight(&tool, FS_SMALL, tool_w, FontWeight::Regular),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(tool_w), Size::Fixed(LINE_H)),
        );
    }
    let mut body = col()
        .key(format!("attention.card.{id}"))
        .role("alert")
        .label(announce)
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .fill(t().surface_raised)
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_LG, PAD_Y, SPACE_LG, PAD_Y))
        .gap(0.0)
        .child(header);
    for el in request.elements(state, FS_SMALL, t().text_body, 0.0) {
        body = body.child(el);
    }
    if let Some(why) = state.approval_unshowable(id) {
        body = body.child(
            El::text(
                fit_text(&tr(why), FS_SMALL, inner, false),
                FS_SMALL,
                fg_body(),
            )
            .size(Size::Fixed(inner), Size::Fixed(LINE_H)),
        );
    }
    let mut actions = row()
        .size(Size::Grow(1.0), Size::Fixed(ACTIONS_H))
        .align(Align::End)
        .gap(SPACE_MD);
    if more > 0 {
        let note = tr_args("chat.approval.more_waiting", &[("n", Arg::Usize(more))]);
        // Centred on the buttons it sits beside.
        actions = actions.child(
            row().height(Size::Fixed(24.0)).align(Align::Center).child(
                El::text(note, FS_SMALL, muted())
                    .fit_content()
                    .height(Size::Fixed(LINE_H)),
            ),
        );
    }
    actions = actions
        .child(spacer())
        .child(answer_button(
            state,
            &format!("attention.deny.{id}"),
            &tr("chat.approval.deny"),
            ButtonVariant::Outline,
            id,
            false,
            true,
        ))
        .child(answer_button(
            state,
            &format!("attention.allow.{id}"),
            &tr("chat.approval.allow"),
            ButtonVariant::Primary,
            id,
            true,
            !unread && armed,
        ));
    body.child(blank(6.0)).child(actions)
}

/// A request that takes no answer any more: who asked, what, and how it ended.
fn resolved_row(state: &State, chat_w: f32, ended: &ResolvedAttention, folded: usize) -> El {
    let id = ended.item.id;
    let outcome = outcome_label(ended.allowed, ended.by);
    let outcome_w = text_width_px(&outcome, FS_SMALL, true)
        .ceil()
        .min(chat_w * 0.5)
        + 1.0;
    let mut lines = ended.item.detail.trim_end().lines();
    let first = lumen_core::visible::reveal(lines.next().unwrap_or_default()).into_owned();
    // A mark for the lines this row cannot hold.
    let rest = if lines.next().is_some() { " …" } else { "" };
    let owner = owner_label(state, &ended.item.owner);
    let more =
        (folded > 0).then(|| tr_args("surfaces.resolved.more", &[("n", Arg::Usize(folded))]));
    let more_w = more.as_ref().map_or(0.0, |more| {
        text_width_px(more, FS_SMALL, false).ceil() + 8.0 + 1.0
    });
    let what_w = (chat_w - outcome_w - more_w - 24.0 - 14.0 - 40.0).max(40.0);
    // Who asked gets at most two fifths, so that what was asked is always there.
    let owner_w = text_width_px(&owner, FS_SMALL, false).ceil() + 1.0;
    let owner_w = owner_w.min(what_w * 0.4);
    let rest_w = text_width_px(rest, FS_SMALL, false).ceil();
    let command_w = (what_w - owner_w - 8.0 - rest_w).max(20.0);
    let command = format!("{}{rest}", fit_text(&first, FS_SMALL, command_w, false));
    let whole = ended.item.detail.trim_end();
    let label = format!(
        "{outcome}. {owner} · {}",
        lumen_core::visible::reveal(whole)
    );
    let dismiss = tr("surfaces.attention.dismiss");
    let key = format!("attention.dismiss.{id}");
    row()
        .key(format!("attention.resolved.{id}"))
        .role("status")
        .label(label)
        .size(Size::Fixed(chat_w), Size::Fixed(RESOLVED_H - 4.0))
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_2XS, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(shield_icon(muted(), ICON_MD))
        .child(
            El::text(
                fit_text(&owner, FS_SMALL, owner_w, false),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(owner_w), Size::Fixed(LINE_H)),
        )
        .child(
            El::text(command, FS_SMALL, muted())
                .size(Size::Fixed(command_w + rest_w), Size::Fixed(LINE_H)),
        )
        .child(spacer())
        .children(more.map(|more| {
            El::text(more, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(LINE_H))
        }))
        .child(
            El::text(
                fit_text_weight(&outcome, FS_SMALL, outcome_w, FontWeight::Medium),
                FS_SMALL,
                fg_body(),
            )
            .medium()
            .size(Size::Fixed(outcome_w), Size::Fixed(LINE_H)),
        )
        .child(icon_button(
            state,
            IconButtonSpec::new(
                &key,
                &dismiss,
                crate::icons::svg(crate::icons::AppIcon::Close),
            )
            .size(24.0)
            .icon_size(ICON_SM)
            .ink(muted()),
            move |s: &mut State| s.dismiss_resolved_attention(id),
        ))
}

/// The requests that timed out unanswered and no longer have a row: they are counted until
/// somebody takes note.
fn missed_row(state: &State, chat_w: f32) -> El {
    let text = tr_args(
        "surfaces.resolved.missed",
        &[("n", Arg::Usize(state.missed_attention()))],
    );
    let room = (chat_w - 24.0 - 14.0 - 40.0).max(40.0);
    let dismiss = tr("surfaces.attention.dismiss");
    row()
        .key("attention.missed")
        .role("status")
        .label(text.clone())
        .size(Size::Fixed(chat_w), Size::Fixed(RESOLVED_H - 4.0))
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_2XS, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(shield_icon(muted(), ICON_MD))
        .child(
            El::text(fit_text(&text, FS_SMALL, room, false), FS_SMALL, fg_body())
                .size(Size::Fixed(room), Size::Fixed(LINE_H)),
        )
        .child(spacer())
        .child(icon_button(
            state,
            IconButtonSpec::new(
                "attention.missed.dismiss",
                &dismiss,
                crate::icons::svg(crate::icons::AppIcon::Close),
            )
            .size(24.0)
            .icon_size(ICON_SM)
            .ink(muted()),
            |s: &mut State| s.dismiss_missed_attention(),
        ))
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;
    use lumen_framework::{Env, Runtime};
    use lumen_provider::ApprovalDecision;

    use super::*;
    use crate::view::view;

    fn state(name: &str, scene: &str) -> (TestDir, State) {
        let dir = TestDir::with_prefix("lumen-view-attention", name);
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene(scene), "{scene}");
        (dir, state)
    }

    fn tree(state: State) -> String {
        lumen_framework::install_renderer_measure();
        let mut runtime = Runtime::new(state, view, (1568.0, 1005.0), Env::default());
        runtime.frame(0.0);
        runtime.tree_text().to_owned()
    }

    #[test]
    fn a_request_answered_by_a_phone_renders_resolved_with_no_answer_button() {
        let (_dir, mut state) = state("phone", "approval");
        let id = state.pending_approvals()[0].id;
        state.decide_approval_from(id, ApprovalDecision::Approve, "phone");
        let drawn = tree(state);
        assert!(
            drawn.contains(&format!("key=attention.resolved.{id} ")),
            "{drawn}"
        );
        assert!(drawn.contains(&outcome_label(true, "phone")), "{drawn}");
        assert!(
            !drawn.contains(&format!("key=approval.card.{id} ")),
            "{drawn}"
        );
        assert!(
            !drawn.contains(&format!("key=attention.allow.{id} ")),
            "{drawn}"
        );
    }

    #[test]
    fn behind_the_chats_own_card_a_request_is_only_named_and_the_card_fits_a_short_window() {
        let (_dir, mut state) = state("behind", "approval");
        assert!(state.apply_scene("attention"));
        let id = state.pending_approvals()[0].id;
        lumen_framework::install_renderer_measure();
        let size = (700.0, 500.0);
        state.handle_resize(size.0, size.1);
        let mut runtime = Runtime::new(state, view, size, Env::default());
        runtime.frame(0.0);
        let drawn = runtime.tree_text();
        assert!(
            drawn.contains(&format!("key=approval.card.{id} ")),
            "{drawn}"
        );
        assert!(drawn.contains("key=attention.waiting.9001 "), "{drawn}");
        assert!(!drawn.contains("key=attention.allow.9001 "), "{drawn}");
        // The composer is put away while a tool's card is up: the card's own answers are what
        // must stay inside the window.
        let key = format!("key=approval.approve.{id} ");
        let line = drawn
            .lines()
            .find(|line| line.contains(&key))
            .unwrap_or_else(|| panic!("no {key}: {drawn}"));
        // `[x,y wxh]`
        let numbers: Vec<f32> = line[line.find('[').unwrap_or(0) + 1..line.find(']').unwrap_or(0)]
            .split([' ', ',', 'x'])
            .filter_map(|part| part.parse().ok())
            .collect();
        assert!(numbers[1] + numbers[3] <= size.1, "{line}");
    }

    #[test]
    fn bot_and_worker_requests_carry_their_answers_and_resolved_ones_do_not() {
        let (_dir, state) = state("list", "attention");
        let drawn = tree(state);
        for key in ["attention.allow.9001 ", "attention.deny.9001 "] {
            assert!(drawn.contains(&format!("key={key}")), "{key}: {drawn}");
        }
        assert!(drawn.contains("key=attention.resolved.9003 "), "{drawn}");
        assert!(!drawn.contains("key=attention.allow.9003 "), "{drawn}");
        assert!(
            drawn.contains("Release desk"),
            "the asker is named: {drawn}"
        );
    }

    /// `[x, y, w, h]` of the element keyed `key`.
    fn rect(drawn: &str, key: &str) -> Vec<f32> {
        let needle = format!("key={key} ");
        let line = drawn
            .lines()
            .find(|line| line.contains(&needle))
            .unwrap_or_else(|| panic!("no {key}: {drawn}"));
        line[line.find('[').unwrap_or(0) + 1..line.find(']').unwrap_or(0)]
            .split([' ', ',', 'x'])
            .filter_map(|part| part.parse().ok())
            .collect()
    }

    #[test]
    fn an_expanded_request_leaves_the_composer_and_its_answers_in_a_short_window() {
        let (_dir, mut state) = state("short", "attention-long");
        lumen_framework::install_renderer_measure();
        let size = (700.0, 500.0);
        state.handle_resize(size.0, size.1);
        let mut runtime = Runtime::new(state, view, size, Env::default());
        runtime.frame(0.0);
        let drawn = runtime.tree_text();
        // `composer` is the whole box under the transcript, its send button at the bottom.
        for key in ["attention.allow.9001", "composer"] {
            let at = rect(drawn, key);
            assert!(at[1] + at[3] <= size.1, "{key} leaves the window: {at:?}");
        }
    }

    #[test]
    fn long_names_and_two_line_commands_keep_what_was_asked_on_the_row() {
        let (_dir, state) = state("names", "attention-long");
        let drawn = tree(state);
        assert!(
            drawn.contains("echo ok …"),
            "the command and the mark for its second line: {drawn}"
        );
        assert!(
            drawn.contains("rm -rf target/debug"),
            "the label has all of it"
        );
        assert!(drawn.contains("key=attention.missed "), "{drawn}");
    }

    #[test]
    fn a_click_started_on_one_requests_allow_never_answers_the_next() {
        let (_dir, mut state) = state("swap", "attention");
        lumen_framework::install_renderer_measure();
        let size = (1000.0, 700.0);
        state.handle_resize(size.0, size.1);
        let mut runtime = Runtime::new(state, view, size, Env::default());
        runtime.frame(0.0);
        let at = rect(runtime.tree_text(), "attention.allow.9001");
        let (x, y) = (at[0] + at[2] * 0.5, at[1] + at[3] * 0.5);
        // Another request takes the place while the pointer rests on Allow.
        runtime.state_mut().place_answers("dock", 1);
        runtime.frame(0.1);
        runtime.pointer_move(x, y);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.2);
        let line = runtime
            .tree_text()
            .lines()
            .find(|line| line.contains("key=attention.allow.9001 "))
            .expect("still asking")
            .to_owned();
        assert!(!line.contains("on_press"), "Allow is off: {line}");
        assert_eq!(
            external(runtime.state()).first().map(|item| item.id),
            Some(9001)
        );
    }
}
