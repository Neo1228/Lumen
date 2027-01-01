//! App-side accessibility and input-method wiring for Lumen's `AppSpec` hooks.
//!
//! * [`focus_request`]: a keyboard-driven menu or picker moves real focus onto its active row, so
//!   a screen reader announces it; closing the overlay hands focus back to the invoker (the
//!   runtime saves and restores focus per layer). The request is made only after a key press:
//!   a pointer hover also moves the active row, and a focus ring there would only be noise.
//! * [`wants_ime`] / [`ime_cursor_area`]: the candidate window follows the composer, search and
//!   picker caret (those fields are painted by the app, not `El::text_input`).

use crate::view::theme::{ICON_LG, ICON_MD};
use std::cell::{Cell, RefCell};

use lumen_framework::{Announce, FocusRequest, Rect};

use crate::state::attention_list::AttentionOwner;
use crate::state::{PickerKind, State};
use crate::view::i18n::{tr, tr_args};
use crate::view::text::text_width_px;
use crate::view::theme::FS_SMALL;
use lumen_i18n::Arg;
use crate::view::theme::{SPACE_LG, SPACE_MD};
use crate::view::theme::{HAIRLINE};
use crate::view::theme::LINE_H_SMALL;

thread_local! {
    /// The last input was a key (not a pointer press): focus requests are allowed.
    static KEYBOARD: Cell<bool> = const { Cell::new(false) };
    /// The row the last request asked for, so one change makes one request.
    static LAST: RefCell<Option<String>> = const { RefCell::new(None) };
    /// What the announcement state last saw: seeded on the first call so launching does not read
    /// the whole initial scene.
    static ANNOUNCED: RefCell<Option<Seen>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Seen {
    initialized: bool,
    status: String,
    streaming: Option<(usize, usize)>,
    /// Character count at the last streamed announcement (0 before the first).
    stream_announced: usize,
    approvals: Vec<u64>,
    /// Bot and worker requests already announced.
    outside: Vec<u64>,
}

/// Most characters of a request's detail that are spoken: a summary, not the body, which can run
/// to hundreds of kilobytes.
const SPOKEN_SUMMARY_CHARS: usize = 120;
/// Most characters of a title or an owner name that are spoken.
const SPOKEN_NAME_CHARS: usize = 60;

/// The first `max` characters of the first line of `text`, ending in `…` when more follows.
fn spoken_part(text: &str, max: usize) -> String {
    let text = text.trim_start();
    let mut part: String = text.chars().take_while(|c| *c != '\n').take(max).collect();
    let cut = part.len() < text.trim_end().len();
    part.truncate(part.trim_end().len());
    if cut {
        part.push('…');
    }
    lumen_core::visible::reveal(&part).into_owned()
}

/// Who asks, in the words of the attention card.
fn spoken_owner(state: &State, owner: &AttentionOwner) -> String {
    let named = |id: &str, who: &str| {
        tr_args(
            id,
            &[("who", Arg::Str(&spoken_part(who, SPOKEN_NAME_CHARS)))],
        )
    };
    match owner {
        AttentionOwner::Bot { conversation } => named("surfaces.attention.bot", conversation),
        AttentionOwner::Worker { task, .. } => named("surfaces.attention.worker", task),
        AttentionOwner::Agent(id) => {
            tr_args("surfaces.owner.agent", &[("id", Arg::Str(&id.to_string()))])
        }
        AttentionOwner::Chat { session } => session
            .as_deref()
            .and_then(|id| state.sessions().iter().find(|known| known.id == id))
            .map_or_else(
                || tr("surfaces.owner.some_chat"),
                |known| named("surfaces.owner.chat", &known.title),
            ),
    }
}

/// The sentence that announces a waiting request: its title, who asks and a short summary.
fn approval_needed(owner: Option<String>, tool: &str, detail: &str) -> Announce {
    let mut spoken = spoken_part(tool, SPOKEN_NAME_CHARS);
    // Only punctuation joins the parts: each one is already in the user's language or is data.
    if let Some(owner) = owner {
        spoken.push_str(" · ");
        spoken.push_str(&owner);
    }
    let summary = spoken_part(detail, SPOKEN_SUMMARY_CHARS);
    if !summary.is_empty() {
        spoken.push_str(": ");
        spoken.push_str(&summary);
    }
    Announce::new(
        tr_args("access.approval_needed", &[("detail", Arg::Str(&spoken))]),
        true,
    )
}

/// A key or chord reached the app.
pub(crate) fn note_keyboard() {
    KEYBOARD.with(|flag| flag.set(true));
}

/// A pointer press reached the app.
pub(crate) fn note_pointer() {
    KEYBOARD.with(|flag| flag.set(false));
}

/// Key of the keyboard-active row of the open context menu (deepest open level).
fn menu_active_key(state: &State) -> Option<String> {
    state.input().context_menu?;
    let cursor = state.input().context_menu_cursor;
    (0..cursor.depth()).rev().find_map(|level| {
        let index = cursor.active(level)?;
        Some(if level == 0 {
            format!("context.item.{index}")
        } else {
            format!("context.sub.{level}.item.{index}")
        })
    })
}

/// Key of the active row of the open picker (the keys `pickers/rows.rs` gives its rows).
fn picker_active_key(state: &State) -> Option<String> {
    let picker = state.picker();
    let index = picker.index;
    match picker.kind {
        PickerKind::None | PickerKind::Context => None,
        PickerKind::Quick => Some(format!("quick.{index}")),
        PickerKind::Jump => Some(format!("jump.{index}")),
        PickerKind::Modes => state
            .permission_rows()
            .get(index)
            .map(|mode| format!("mode.{}", mode.key())),
        PickerKind::Efforts => state
            .selected_model()
            .map_or(lumen_provider::Effort::ALL.as_slice(), |model| {
                model.efforts.as_slice()
            })
            .get(index)
            .map(|effort| format!("effort.{effort:?}")),
        PickerKind::Commands => state
            .filtered_palette_commands()
            .get(index)
            .map(|command| format!("cmd.{}", command.id)),
        PickerKind::Models => state
            .filtered_models()
            .get(index)
            .map(|model| format!("pick.{}::{}", model.provider, model.id)),
    }
}

/// `AppSpec::focus_request`: the element a shortcut asked for (address bar, workspace list), else
/// the active row of the open menu or picker.
pub(crate) fn focus_request(state: &mut State) -> Option<FocusRequest> {
    if let Some(key) = state.take_focus_key() {
        return Some(FocusRequest::Key(key));
    }
    let wanted = menu_active_key(state).or_else(|| picker_active_key(state));
    let Some(key) = wanted else {
        LAST.with(|last| *last.borrow_mut() = None);
        return None;
    };
    if !KEYBOARD.with(Cell::get) {
        return None;
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if last.as_deref() == Some(key.as_str()) {
            None
        } else {
            *last = Some(key.clone());
            Some(FocusRequest::Key(key))
        }
    })
}

/// `AppSpec::wants_ime`: a text field the app paints is the target of typing.
pub(crate) fn wants_ime(state: &State) -> bool {
    if state.input().context_menu.is_some() {
        return false;
    }
    if state.onboarding_visible() {
        return state.onboarding().step() == crate::state::OnboardingStep::Folder;
    }
    if state.agent_catalog_open() {
        return state.agent_editing_active();
    }
    match state.picker().kind {
        PickerKind::Quick | PickerKind::Jump | PickerKind::Models | PickerKind::Commands => true,
        PickerKind::Modes | PickerKind::Efforts | PickerKind::Context => false,
        PickerKind::None => state.input().searching || state.wants_text_input(),
    }
}

/// Quick Open dialog geometry (`pickers/mod.rs`): 660px wide, at most 90% of the window, its top at
/// 20% less a 6px offset; a 45px header with 12px sides and 8px gaps, 13px search glyph and 14px
/// caret.
const QUICK_DIALOG_W: f32 = 660.0;
const QUICK_PAD_X: f32 = SPACE_LG;
const QUICK_ICON: f32 = ICON_MD;
const QUICK_GAP: f32 = SPACE_MD;

/// Jump palette geometry (`pickers/mod.rs`): 900px wide, at most 96% of the window, its top at 10%
/// capped at 65px; 13px inset, 58px search field with 14px sides and 10px gaps, 16px glyph and 20px
/// caret.
const JUMP_DIALOG_W: f32 = 900.0;
const JUMP_TOP_FRAC: f32 = 0.10;
const JUMP_TOP_MAX: f32 = 65.0;
const JUMP_INSET: f32 = SPACE_LG + HAIRLINE;
const JUMP_PAD_X: f32 = SPACE_LG;
const JUMP_ICON: f32 = ICON_LG;
const JUMP_GAP: f32 = SPACE_MD;

/// Caret rect of the quick-open or jump-palette query field for viewport `width` x `height` and
/// the visible query text `shown`.
fn picker_query_caret(kind: PickerKind, width: f32, height: f32, shown: &str) -> Option<Rect> {
    let (width, height) = (width.max(1.0), height.max(1.0));
    match kind {
        PickerKind::Quick => {
            let dialog_w = QUICK_DIALOG_W.min(width * 0.9);
            let left = ((width - dialog_w) / 2.0).round();
            let top = (height * 0.2).round();
            let budget = (dialog_w - 24.0 - QUICK_ICON - 16.0).max(40.0);
            let query = text_width_px(shown, FS_SMALL, false).min(budget);
            Some(Rect::new(
                left + QUICK_PAD_X + QUICK_ICON + QUICK_GAP + query,
                top + 15.5,
                1.5,
                LINE_H_SMALL,
            ))
        }
        PickerKind::Jump => {
            let dialog_w = JUMP_DIALOG_W.min(width * 0.96);
            let left = ((width - dialog_w) / 2.0).round();
            let top = (height * JUMP_TOP_FRAC).min(JUMP_TOP_MAX).round();
            let list_w = (dialog_w - 2.0 * JUMP_INSET).max(120.0);
            let pill_w = (text_width_px(
                &tr("picker.key.filter"),
                FS_SMALL,
                false,
            ) + 12.0
                + 6.0
                + 20.0)
                .ceil();
            let budget = (list_w - 2.0 - 24.0 - 14.0 - 12.0 - pill_w - 24.0).max(40.0);
            let query = text_width_px(shown, crate::view::theme::FS_EMPHASIS, false).min(budget);
            Some(Rect::new(
                left + JUMP_INSET + JUMP_PAD_X + JUMP_ICON + JUMP_GAP + query,
                top + JUMP_INSET + 19.0,
                1.5,
                20.0,
            ))
        }
        _ => None,
    }
}

/// `AppSpec::ime_cursor_area`: the caret of the composer, the sidebar search or the picker query.
pub(crate) fn ime_cursor_area(state: &State) -> Option<Rect> {
    if state.input().context_menu.is_some() {
        return None;
    }
    if state.onboarding_visible() {
        return state
            .focused_field_caret_rect()
            .map(|(x, y, w, h)| Rect::new(x, y, w, h));
    }
    let picker = state.picker();
    match picker.kind {
        PickerKind::Quick | PickerKind::Jump => {
            let (width, height) = state.panels().viewport;
            let mut shown = String::with_capacity(picker.query.len() + picker.preedit.len());
            shown.push_str(picker.query);
            shown.push_str(picker.preedit);
            picker_query_caret(picker.kind, width, height, &shown)
        }
        PickerKind::None if state.input().searching => {
            let mut shown = String::with_capacity(
                state.input().search.len() + state.input().search_preedit.len(),
            );
            shown.push_str(state.input().search);
            shown.push_str(state.input().search_preedit);
            let query = text_width_px(&shown, crate::view::theme::FS_BODY, false);
            let x = lumen_core::layout::RAIL_W + 8.0 + 8.0 + 16.0 + 8.0 + query;
            let y = lumen_core::layout::APP_HEADER_H + 8.0 + 9.0;
            Some(Rect::new(x, y, 1.5, 14.0))
        }
        PickerKind::None => {
            if let Some((x, y, w, h)) = state.focused_field_caret_rect() {
                Some(Rect::new(x, y, w, h))
            } else if let Some((x, y, w, h)) = state.scm_caret_rect() {
                Some(Rect::new(x, y, w, h))
            } else {
                state
                    .composer_caret_rect()
                    .map(|(x, y, w, h)| Rect::new(x, y, w, h))
            }
        }
        _ => None,
    }
}

/// `AppSpec::announce`: status transitions, approvals and streaming text for assistive technology.
///
/// Status changes are polite. A new approval is assertive (the turn is blocked on the user), and
/// streamed assistant text is polite, announced at the granularity the app observes it (the
/// widget tree already updates; this is the "something is happening" cue, not a live transcript).
pub(crate) fn announce(state: &mut State) -> Vec<Announce> {
    ANNOUNCED.with(|cell| {
        let mut cell = cell.borrow_mut();
        let seen = cell.get_or_insert_with(Seen::default);
        let first = !seen.initialized;
        seen.initialized = true;
        let mut out = Vec::new();
        let status = state.status();
        if seen.status != status {
            if !first && !status.trim().is_empty() {
                out.push(Announce::new(status.to_owned(), false));
            }
            status.clone_into(&mut seen.status);
        }

        let pending_approvals = state.pending_approvals();
        let approvals: Vec<u64> = pending_approvals.iter().map(|pending| pending.id).collect();
        if !first {
            for pending in pending_approvals {
                if !seen.approvals.contains(&pending.id) {
                    let owner = state
                        .attention()
                        .iter()
                        .find(|item| {
                            item.id == pending.id
                                && matches!(item.owner, AttentionOwner::Chat { .. })
                        })
                        .map(|item| spoken_owner(state, &item.owner));
                    out.push(approval_needed(owner, &pending.tool, &pending.detail));
                }
            }
        }
        seen.approvals = approvals;

        // Bots and orchestration workers ask outside any chat, so no tab has to be open.
        let outside: Vec<_> = state
            .attention()
            .into_iter()
            .filter(|item| {
                matches!(
                    item.owner,
                    AttentionOwner::Bot { .. } | AttentionOwner::Worker { .. }
                )
            })
            .collect();
        if !first {
            for item in outside
                .iter()
                .filter(|item| !seen.outside.contains(&item.id))
            {
                let owner = spoken_owner(state, &item.owner);
                out.push(approval_needed(Some(owner), &item.tool, &item.detail));
            }
        }
        seen.outside = outside.iter().map(|item| item.id).collect();
        out.extend(crate::view::orchestration::announcements(state));

        let streaming = state.streaming();
        let last_text = || {
            state
                .active_session()
                .and_then(|session| session.messages.last())
                .map(|message| message.text.trim().to_owned())
                .unwrap_or_default()
        };
        if let Some((_, chars)) = streaming {
            // Start, then every ~200 characters: a cue, not a live transcript.
            if !first && seen.stream_announced == 0 {
                out.push(Announce::new(tr("access.assistant_responding"), false));
            }
            if chars >= seen.stream_announced.saturating_add(200) {
                seen.stream_announced = chars;
                let text = last_text();
                if !text.is_empty() {
                    let tail: String = text.chars().rev().take(80).collect::<String>();
                    let tail: String = tail.chars().rev().collect();
                    out.push(Announce::new(
                        tr_args("access.streaming", &[("tail", Arg::Str(&tail))]),
                        false,
                    ));
                }
            } else if seen.stream_announced == 0 {
                seen.stream_announced = chars.max(1);
            }
        } else {
            if !first && seen.streaming.is_some() && !last_text().is_empty() {
                out.push(Announce::new(tr("access.response_complete"), false));
            }
            seen.stream_announced = 0;
        }
        seen.streaming = streaming;
        out
    })
}
