//! User and assistant message items: bubble, Markdown body, hover action rows and the copy/fork/retry buttons.

use crate::icons::{self, AppIcon};
use crate::markdown::Block;
use crate::state::Msg;
use crate::state::i18n::Arg;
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
use lumen_state::{ErrorAction, split_error_detail};

pub(in crate::view) use lumen_core::session::reply_quote;

/// Text of a message without its reply quote header.
pub(in crate::view) fn message_body(text: &str) -> &str {
    reply_quote(text).map_or(text, |(_, _, rest)| rest)
}

/// Chip label for a reply quote head (`my earlier message` or `the earlier message from <name>`).
fn reply_label(head: &str) -> String {
    const OWN: &str = "my earlier message"; // i18n-ignore
    const OTHER: &str = "the earlier message from "; // i18n-ignore
    if head == OWN {
        tr("chat_agents.reply.replied_to_you")
    } else if let Some(name) = head.strip_prefix(OTHER) {
        tr_args("chat_agents.reply.replied_to", &[("name", Arg::Str(name))])
    } else {
        tr("chat_agents.reply.replied_to_you")
    }
}

/// Longest body height a collapsed long prompt shows (`max-h-44`), and the height its fold button
/// row adds (`mt-1` + a 24px `size="xs"` button).
pub(in crate::view) const USER_FOLD_MAX_H: f32 = 176.0;
pub(in crate::view) const USER_FOLD_BTN_H: f32 = 28.0;

// NativeChatUserBubble.tsx:13 `max-w-[80%] rounded-xl border px-3.5 py-2.5`: rounded-xl is
// --radius-xl = 14px (main.css:253); the 1px border adds to the padding (Lumen borders paint only).
pub(in crate::view) fn user_item(
    state: &State,
    msg: &Msg,
    chat_w: f32,
    with_actions: bool,
    fold_key: &str,
    revealed: bool,
    span: Span,
) -> (f32, El) {
    let quote = reply_quote(&msg.text);
    let body = quote.map_or(msg.text.as_str(), |(_, _, rest)| rest);
    let max_bubble = (chat_w * 0.80)
        .clamp(140.0, (chat_w - 4.0).max(140.0))
        .floor();
    let text_w = max_bubble - 30.0;
    let bubble_text = bubble_text(body, text_w);
    let (lines, longest) = (&bubble_text.lines, bubble_text.longest);
    // `max-w-[80%]` with no minimum: the bubble hugs its text.
    let mut bubble_w = (longest + 30.0).ceil().min(max_bubble);
    if let Some((head, excerpt, _)) = quote {
        let label = reply_label(head);
        let natural = 12.0
            + 4.0
            + text_width_px(&label, FS_SMALL, false).ceil()
            + 1.0
            + 4.0
            + 4.0
            + 4.0
            + text_width_px(excerpt, FS_SMALL, false).ceil()
            + 1.0;
        bubble_w = bubble_w.max((natural + 30.0).ceil().min(max_bubble));
    }
    let line_h = 20.0_f32;
    let quote_h = if quote.is_some() { 22.0 } else { 0.0 };
    let body_h = lines.lines.len() as f32 * line_h;
    let foldable = body_h > USER_FOLD_MAX_H;
    // A prompt holding the active find match shows all of itself.
    let expanded = state.is_detail_expanded(fold_key) || revealed;
    let folded = foldable && !expanded;
    let shown_body_h = if folded { USER_FOLD_MAX_H } else { body_h };
    let fold_h = if foldable { USER_FOLD_BTN_H } else { 0.0 };
    let bubble_h = quote_h + shown_body_h + fold_h + 22.0;
    // Attached images sit in a chip row above the bubble.
    let attach_h = if msg.images.is_empty() {
        0.0
    } else {
        ATTACH_ROW_H
    };
    // The hover action row below the bubble carries the message's trailing space.
    let outer_h = attach_h + bubble_h + if with_actions { 0.0 } else { 16.0 };
    // Only measuring, or the message is out of view: the height is all that is wanted.
    if !span.hits(0.0, outer_h) {
        return (outer_h, row());
    }
    // The rows of a long prompt that are in view (a folded one shows its first ones only).
    let line_count = lines.lines.len();
    let body_top = attach_h + 11.0 + quote_h;
    let mut shown = span.rows(body_top, line_h, line_count);
    if folded && line_count > WHOLE_ROWS {
        shown.end = shown.end.min((shown_body_h / line_h).ceil() as usize + 1);
        shown.start = shown.start.min(shown.end);
    }
    let mut bubble = col()
        .size(Size::Fixed(bubble_w), Size::Fixed(bubble_h))
        .fill(bubble_fill())
        .border(over(t().chat_user_border, bubble_fill()), 1.0)
        .radius(RADIUS_XL)
        .padding(Edges::xy(15.0, 11.0))
        .gap(0.0);
    // The bubble hugs the right edge; its text starts after the 1px border and `px-3.5`.
    let left = chat_w - bubble_w + 15.0;
    for n in shown.clone() {
        lines.record(
            n,
            || crate::markdown::inline_plain(body),
            (0, body_top + n as f32 * line_h, line_h, left),
            FS_BODY,
            false,
        );
    }
    if let Some((head, excerpt, _)) = quote {
        let inner_w = (bubble_w - 30.0).max(20.0);
        let full_label = reply_label(head);
        let label = fit_text(&full_label, FS_SMALL, (inner_w * 0.55).max(24.0), false);
        let label_w = (text_width_px(&label, FS_SMALL, false) + 1.0).ceil();
        let excerpt_w = (inner_w - 12.0 - 4.0 - label_w - 4.0 - 4.0 - 4.0).max(10.0);
        let excerpt_shown = fit_text(excerpt, FS_SMALL, excerpt_w, false);
        bubble = bubble
            .child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(16.0))
                    .gap(4.0)
                    .align(Align::Center)
                    .label(excerpt)
                    .child(El::icon(icons::svg(AppIcon::Reply), ICON_SM, muted()))
                    .child(
                        El::text(label, FS_SMALL, muted())
                            .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                    )
                    .child(
                        El::text("·", FS_SMALL, muted()).size(Size::Fixed(4.0), Size::Fixed(16.0)),
                    )
                    .child(
                        El::text(excerpt_shown, FS_SMALL, muted())
                            .size(Size::Fixed(excerpt_w), Size::Fixed(16.0)),
                    ),
            )
            .child(blank(6.0));
    }
    let mut body_col = col()
        .size(
            Size::Fixed((bubble_w - 30.0).max(20.0)),
            Size::Fixed(shown_body_h),
        )
        .gap(0.0);
    if folded {
        body_col = body_col.clip();
    }
    if shown.start > 0 {
        body_col = body_col.child(blank(shown.start as f32 * line_h));
    }
    for line in lines.lines.get(shown.clone()).unwrap_or_default() {
        body_col = body_col.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(line_h))
                .align(Align::Center)
                .child(rich_line(
                    line,
                    FS_BODY,
                    t().chat_foreground_strong,
                    (bubble_w - 30.0).max(20.0),
                )),
        );
    }
    if shown.end < line_count {
        body_col = body_col.child(blank((line_count - shown.end) as f32 * line_h));
    }
    // Lines that are not built are not there to read (a folded prompt hides them on purpose).
    if !folded && shown.len() < line_count {
        body_col = body_col.label(crate::markdown::inline_plain(body));
    }
    bubble = bubble.child(body_col);
    if foldable {
        let button_key = format!("msg.fold.{fold_key}");
        let hovered = is_hovered(state, &button_key);
        let label = if expanded {
            tr("chat_agents.user.show_less")
        } else {
            tr("chat_agents.user.show_full")
        };
        let label_w = text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
        let toggle = button_key.clone();
        bubble = bubble.child(blank(4.0)).child(
            row()
                .size(Size::Fixed((bubble_w - 30.0).max(20.0)), Size::Fixed(24.0))
                .justify(Justify::End)
                .child(
                    crate::view::widgets::press::Pressable::new(button_key, label.clone())
                        .rest(if hovered {
                            ghost_hover_fill()
                        } else {
                            Color::TRANSPARENT
                        })
                        .focusable(true)
                        .build(
                            row()
                                .checked(expanded)
                                .size(Size::Fixed(label_w + 16.0), Size::Fixed(24.0))
                                .padding(edges(8.0, 0.0, 8.0, 0.0))
                                .radius(RADIUS_MD)
                                .align(Align::Center)
                                .child(
                                    El::text(
                                        label,
                                        FS_SMALL,
                                        if hovered { fg_text() } else { fg_body() },
                                    )
                                    .medium()
                                    .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                                ),
                            move |s: &mut State| s.toggle_details(toggle.clone()),
                        ),
                ),
        );
    }
    let bubble_row = row()
        .size(Size::Grow(1.0), Size::Fixed(bubble_h))
        .align(Align::Start)
        .child(spacer())
        .child(bubble);
    if attach_h == 0.0 {
        let element = bubble_row.size(Size::Grow(1.0), Size::Fixed(outer_h));
        return (outer_h, element);
    }
    let element = col()
        .size(Size::Grow(1.0), Size::Fixed(outer_h))
        .gap(0.0)
        .child(attachment_row(msg, chat_w))
        .child(bubble_row);
    (outer_h, element)
}

/// The wrapped lines of a prompt and the widest one, which the bubble hugs.
struct BubbleText {
    lines: Lines,
    longest: f32,
}

/// Inline markdown (`**bold**`, `code`, `*italic*`) resolves per wrapped line in the user bubble.
fn bubble_text(body: &str, text_w: f32) -> std::rc::Rc<BubbleText> {
    let key = MemoKey::new(MemoKind::Bubble, [body], &[u64::from(text_w.to_bits())]);
    memo(key, body.len() * 3 + 64, || {
        let lines = wrap_inline_to_width(body, FS_BODY, text_w, text_w);
        let longest = lines
            .iter()
            .map(|line| {
                rich_line_boundaries(line, FS_BODY)
                    .1
                    .last()
                    .copied()
                    .unwrap_or(0.0)
                    // `rich_line` pads every plain run by 0.6px; measure like its row does.
                    + 1.0
            })
            .fold(0.0_f32, f32::max);
        BubbleText {
            lines: Lines::new(lines),
            longest,
        }
    })
}

/// Height of the attachment chip row above a user bubble: 28px chips and a 6px gap.
pub(in crate::view) const ATTACH_ROW_H: f32 = 34.0;

/// Chips for a user message's stored images, end-aligned; pressing one opens the lightbox.
fn attachment_row(msg: &Msg, chat_w: f32) -> El {
    let count = msg.images.len().max(1);
    let gap = 6.0;
    let chip_w = ((chat_w - gap * (count - 1) as f32) / count as f32)
        .clamp(72.0, 168.0)
        .floor();
    let set: Vec<(String, String)> = msg
        .images
        .iter()
        .map(|image| (image.name.clone(), image.sha256.clone()))
        .collect();
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(ATTACH_ROW_H))
        .gap(gap)
        .align(Align::Start)
        .child(spacer());
    for (index, image) in msg.images.iter().enumerate() {
        let name_w = (chip_w - 12.0 - 6.0 - 8.0 - 8.0).max(24.0);
        let shown = fit_text(&image.name, FS_SMALL, name_w, false);
        let set = set.clone();
        line = line.child(
            crate::view::widgets::press::Pressable::new(
                format!(
                    "msg.image.{index}.{}",
                    &image.sha256[..image.sha256.len().min(12)]
                ),
                tr_args(
                    "chat.composer.open_image",
                    &[("name", Arg::Str(&image.name))],
                ),
            )
            .frame(row())
            .size(Size::Fixed(chip_w), Size::Fixed(28.0))
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .fill(inline_code())
            .border(t().chat_inline_code_border, 1.0)
            .radius(RADIUS_MD)
            .on_press(move |s: &mut State| s.open_stored_image(set.clone(), index))
            .child(El::icon(icons::svg(AppIcon::FileText), ICON_SM, muted()))
            .child(
                El::text(shown, FS_SMALL, fg_text()).size(Size::Fixed(name_w), Size::Fixed(16.0)),
            ),
        );
    }
    line
}

/// Hover group of a message row: any of its hit rows or its own action buttons
/// (`msg.hit.{index}.{session_id}.…` / `msg.act.{index}.{session_id}.…`), matched in place
/// instead of formatting both prefixes on every call.
pub(in crate::view) fn msg_group_hovered(state: &State, index: usize, session_id: &str) -> bool {
    let Some(key) = state.input().hovered else {
        return false;
    };
    let Some(rest) = key
        .strip_prefix("msg.hit.")
        .or_else(|| key.strip_prefix("msg.act."))
    else {
        return false;
    };
    let Some((number, rest)) = rest.split_once('.') else {
        return false;
    };
    // `format!("{index}")` never carries a sign or leading zeros.
    let canonical = number.len() == 1 || !number.starts_with(['0', '+']);
    canonical
        && number.parse::<usize>() == Ok(index)
        && rest
            .strip_prefix(session_id)
            .is_some_and(|tail| tail.starts_with('.'))
}

/// Row action button: `size-6 rounded-md`, 14px glyph. Visible actions use the shared widget
/// (hover accent fill); hidden actions stay focusable and keyed at zero opacity (transparent
/// glyph) so keyboard focus can reach them, and row hover reveals them.
#[allow(clippy::too_many_arguments)]
fn action_button(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    shown: bool,
    idle: Color,
    toned: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    if shown || hovered {
        return if toned {
            msg_action_button_toned(state, key, label, icon, true, idle, press)
        } else {
            msg_action_button(state, key, label, icon, true, press)
        };
    }
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(&key, label, icons::svg(icon))
            .icon_size(ICON_MD)
            .ink(Color::TRANSPARENT)
            .fill(Color::TRANSPARENT)
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
        press,
    )
}

/// Row action copy button with inline feedback: its glyph turns into a success check and its
/// label/title into `Copied` for [`crate::state::COPY_FEEDBACK_TTL`] after the press.
fn copy_action_button(
    state: &State,
    key: String,
    label: &str,
    text: String,
    shown: bool,
    idle: Color,
) -> El {
    let hovered = is_hovered(state, &key);
    let visible = shown || hovered;
    let copied = state.copy_feedback(&key);
    let shown_label = if copied {
        tr("chat_agents.copy.copied")
    } else {
        label.to_owned()
    };
    let feedback_key = key.clone();
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &key,
            &shown_label,
            icons::svg(if copied {
                AppIcon::Check
            } else {
                AppIcon::Copy
            }),
        )
        .icon_size(ICON_MD)
        .ink(if copied {
            t().success
        } else if !visible {
            Color::TRANSPARENT
        } else if hovered {
            t().accent_foreground
        } else {
            idle
        })
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
        move |s: &mut State| {
            s.copy_with_feedback(&text, "message", &feedback_key);
        },
    )
}

/// Height of the row under a prompt: `mt-0.5` + `gap-0.5` under the bubble (4px), the 24px
/// buttons and the transcript's `gap-4` (16px) below.
pub(in crate::view) const USER_ACTIONS_H: f32 = 4.0 + 24.0 + 16.0;
/// Height of the control row under a response.
pub(in crate::view) const ASSISTANT_ACTIONS_H: f32 = 28.0;

/// `UserMessageMeta` (`NativeChatUserMessageRow.tsx:23-38`): `mt-0.5 flex h-6 gap-1` under the
/// bubble, end-aligned: Copy, Reply, timestamp, Rewind, revealed on row hover or focus.
pub(in crate::view) fn user_actions_item(
    state: &State,
    session_id: &str,
    index: usize,
    msg: &Msg,
    chat_w: f32,
) -> (f32, El) {
    let shown = msg_group_hovered(state, index, session_id);
    let key = |name: &str| format!("msg.act.{index}.{session_id}.{name}");
    let copied_text = message_body(&msg.text).to_owned();
    let stamp = state.message_time_label(index);
    let stamp_w = stamp.as_ref().map_or(0.0, |label| {
        text_width_px(label, FS_SMALL, false).ceil() + 1.0
    });
    let mut buttons = row()
        .gap(4.0)
        .align(Align::Center)
        .child(copy_action_button(
            state,
            key("copy"),
            &tr("chat.copy_message"),
            copied_text,
            shown,
            dim(),
        ))
        .child(action_button(
            state,
            key("reply"),
            &tr("chat.reply"),
            AppIcon::Reply,
            shown,
            dim(),
            false,
            move |s: &mut State| {
                if s.reply_to_message(index) {
                    s.focus_composer();
                }
            },
        ));
    if let Some(label) = stamp {
        buttons = buttons.child(
            row()
                .key(key("time"))
                .role("label")
                .label(label.clone())
                .focusable(true)
                .size(Size::Fixed(stamp_w), Size::Fixed(16.0))
                .align(Align::Center)
                .child(El::text(
                    label,
                    FS_SMALL,
                    if shown { dim() } else { Color::TRANSPARENT },
                )),
        );
    }
    buttons = buttons.child(action_button(
        state,
        key("rewind"),
        &tr("chat.rewind_here"),
        AppIcon::History,
        shown,
        dim(),
        false,
        move |s: &mut State| {
            if s.rewind_to_message(index) {
                s.focus_composer();
            }
        },
    ));
    let buttons_w = 24.0 * 3.0 + 8.0 + if stamp_w > 0.0 { stamp_w + 4.0 } else { 0.0 };
    let buttons = buttons.size(Size::Fixed(buttons_w), Size::Fixed(24.0));
    let height = USER_ACTIONS_H;
    (
        height,
        row()
            .key(format!("msg.hit.{index}.{session_id}.actions"))
            .role("presentation")
            .label(tr("chat.composer.aria"))
            .size(Size::Fixed(chat_w), Size::Fixed(height))
            .padding(edges(0.0, 4.0, 0.0, 0.0))
            .on_press(|s: &mut State| s.focus_composer())
            .child(spacer())
            .child(buttons),
    )
}

/// `NativeChatAgentControls` (`NativeChatAgentControls.tsx:28-70`): `mt-2 -ml-1.25 flex h-5 gap-1`
/// after the response: Copy, Reply, Fork. The latest response keeps them visible; earlier ones
/// reveal them on row hover. Fork keeps the conversation up to and including this response.
pub(in crate::view) fn assistant_actions_item(
    state: &State,
    session_id: &str,
    index: usize,
    msg: &Msg,
    latest: bool,
) -> (f32, El) {
    let shown = latest || msg_group_hovered(state, index, session_id);
    let key = |name: &str| format!("msg.act.{index}.{session_id}.{name}");
    let mut buttons = row()
        .gap(4.0)
        .align(Align::Center)
        .child(copy_action_button(
            state,
            key("copy"),
            &tr("chat.copy_message"),
            msg.text.clone(),
            shown,
            t().chat_hint,
        ))
        .child(action_button(
            state,
            key("reply"),
            &tr("chat.reply"),
            AppIcon::Reply,
            shown,
            t().chat_hint,
            true,
            move |s: &mut State| {
                if s.reply_to_message(index) {
                    s.focus_composer();
                }
            },
        ));
    buttons = buttons.child(action_button(
        state,
        key("fork"),
        &tr("chat.fork"),
        AppIcon::GitFork,
        shown,
        t().chat_hint,
        true,
        move |s: &mut State| {
            if s.fork_session_at(index) {
                s.focus_composer();
            }
        },
    ));
    let mut count = 3.0;
    // `Scroll this message to top` (`NativeChatAgentControls.tsx:57-71`), then the time.
    buttons = buttons.child(action_button(
        state,
        key("top"),
        &tr("chat.scroll_to_top"),
        AppIcon::ArrowUp,
        shown,
        t().chat_hint,
        true,
        move |s: &mut State| {
            s.scroll_message_to_top(index);
        },
    ));
    count += 1.0;
    let mut buttons_w = 24.0 * count + 4.0 * (count - 1.0);
    if shown && let Some(label) = state.message_time_label(index) {
        // `text-xs` faint tabular time, one gap after the last button.
        let label_w = text_width_px(&label, FS_SMALL, false).ceil() + 1.0;
        buttons = buttons
            .child(El::text(label, FS_SMALL, dim()).size(Size::Fixed(label_w), Size::Fixed(16.0)));
        buttons_w += 4.0 + label_w;
    }
    // The usage line may run to the row's end unless Retry sits beside it.
    let mut open_usage = false;
    if !msg.error
        && let Some((usage, usage_w)) =
            crate::view::chat::metrics::turn_usage(state, msg, key("usage"), shown)
    {
        open_usage = !(latest && state.can_retry_last_turn());
        buttons = buttons.child(usage);
        buttons_w += 4.0 + usage_w;
    }
    let lane = if open_usage {
        Size::Grow(1.0)
    } else {
        Size::Fixed(buttons_w)
    };
    let buttons = buttons.size(lane, Size::Fixed(24.0));
    let mut item = col().size(Size::Grow(1.0), Size::Fixed(ASSISTANT_ACTIONS_H));
    // A failed latest turn also offers Retry (`Button variant="outline" size="xs"`), after the
    // icon actions with `gap-2`.
    let mut x = buttons_w + 8.0;
    // A failed reply offers what gets past its cause; a stopped one only Retry.
    let recoveries = if msg.error {
        state.error_recoveries(msg, latest)
    } else if latest && state.can_retry_last_turn() {
        vec![ErrorAction::Retry]
    } else {
        Vec::new()
    };
    let mut setup_shown = false;
    // The buttons act on whoever was answering, whatever the picker says now.
    let on = state.failed_on(msg);
    for action in recoveries {
        let (button, width) = match action {
            ErrorAction::Retry => (
                retry_button(state, on.clone()),
                32.0 + text_width_px(&tr("chat.retry"), FS_SMALL, true).ceil() + 1.0,
            ),
            other => {
                let (key, label) = match other {
                    ErrorAction::SignIn => ("msg.provider.sign_in", "nav_flows.provider.sign_in"),
                    ErrorAction::OpenSettings => {
                        ("msg.provider.setup", "ui_polish.error.open_settings")
                    }
                    ErrorAction::SwitchModel => {
                        ("msg.provider.switch", "nav_flows.provider.switch")
                    }
                    ErrorAction::Install => ("msg.provider.install", "ui_polish.error.install"),
                    ErrorAction::Continue => ("msg.spend.continue", "shake.spend.continue"),
                    ErrorAction::Retry | ErrorAction::Compact => {
                        ("msg.error.compact", "ui_polish.error.compact")
                    }
                };
                setup_shown |= matches!(other, ErrorAction::SignIn | ErrorAction::OpenSettings);
                let on = on.clone();
                recovery_button(state, key, &tr(label), move |s: &mut State| {
                    s.run_error_recovery(&on, other);
                })
            }
        };
        item = item.child(button.absolute(x, 6.0));
        x += width + 8.0;
    }
    let accounts = Some(crate::state::SettingsPane::Accounts);
    if msg.error
        && !(setup_shown && crate::state::i18n::referenced_pane(&msg.text) == accounts)
        && let Some((open, _)) = crate::view::settings::fields::open_pane_button(
            state,
            &format!("msg.pane.{index}"),
            &msg.text,
            24.0,
        )
    {
        item = item.child(open.absolute(x, 6.0));
    }
    (ASSISTANT_ACTIONS_H, item.child(buttons.absolute(0.0, 6.0)))
}

/// A text-only button in the Retry button's style, with its width.
fn recovery_button(
    state: &State,
    key: &'static str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let width = 16.0 + text_width_px(label, FS_SMALL, true).ceil() + 1.0;
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Outline)
        .height(24.0)
        .width(width)
        .font(FS_SMALL);
    (Button::new(spec).on_press(on_press).build(state), width)
}

/// Outline button: `h-6 gap-1 rounded-md border border-input bg-background px-2 text-xs`.
fn retry_button(state: &State, on: FailedOn) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let label = tr("chat.retry");
    let name = tr("chat.retry_failed");
    let width = 16.0 + 12.0 + 4.0 + text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    let spec = ButtonSpec::new("msg.retry", &label)
        .name(&name)
        .variant(ButtonVariant::Outline)
        .icon(AppIcon::Refresh)
        .icon_size(ICON_SM)
        .height(24.0)
        .width(width)
        .font(FS_SMALL);
    Button::new(spec)
        .on_press(move |s: &mut State| {
            s.run_error_recovery(&on, ErrorAction::Retry);
        })
        .build(state)
}

/// Height of one "You allowed …" line under a reply.
pub(in crate::view) const DECISION_H: f32 = 20.0;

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
    let blocks = said.as_deref().map_or(blocks, Vec::as_slice);
    let focus = chat.focus;
    let expanded = state.is_detail_expanded(&key);
    let toggle_key = key.clone();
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
                        .padding(edges(22.0, 0.0, 0.0, 0.0))
                        .child(fixed_label(line, FS_BODY, dim(), 20.0))
                });
            }
            items.push(6.0, |_| blank(6.0));
        }
    }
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
                key: key.to_string(),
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
            subagents::tool_rows(state, &key, &msg.tools, streaming, !expanded, chat_w);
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
                    _ => "ui_polish.audit.saved_rule",
                });
                let call = decision_call(&decision.tool, &decision.detail);
                items.push(DECISION_H, |_| {
                    decision_row(&[reason, call].join(" · "), chat_w)
                });
            }
        }
    }
    if msg.text.trim().is_empty() && streaming {
        items.push(30.0, |_| {
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .gap(8.0)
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

/// The "Worked for" line with its failed calls after the label, in the destructive colour so a
/// failure is not as faint as the rest; assistive technology hears both.
fn with_failures(mut toggle: El, label: &str, failed: &str) -> El {
    let text = ["·", failed].join(" ");
    let width = text_width_px(&text, FS_SMALL, false).ceil() + 1.0;
    // After the icon and the label, before the disclosure chevron.
    let at = toggle.children.len().min(2);
    toggle.children.insert(
        at,
        El::text(text, FS_SMALL, red()).size(Size::Fixed(width), Size::Fixed(16.0)),
    );
    toggle.label([label, failed].join(" · "))
}

/// One line of the approval record under a reply.
fn decision_row(text: &str, chat_w: f32) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(DECISION_H))
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(text, FS_SMALL, chat_w - 8.0, false),
            FS_SMALL,
            muted(),
            16.0,
        ))
}

/// What went wrong in one plain sentence, the provider's own words folded behind "Details".
/// The buttons that get past it are in the action row below.
fn error_items(
    items: &mut Column,
    state: &State,
    lead: &str,
    detail: &str,
    detail_key: String,
    chat_w: f32,
) {
    let (sentence, height) = error_box(&[lead.to_owned()], chat_w);
    items.push(height, |_| sentence);
    let open = state.is_detail_expanded(&detail_key);
    let toggle_key = format!("msg.error.details.{detail_key}");
    let raw = if open {
        wrapped_plain(detail, FS_BODY, chat_w - 22.0)
    } else {
        Default::default()
    };
    items.push(META_TOGGLE_H, |_| {
        meta_toggle(
            AppIcon::Info,
            &tr("ui_polish.error.details"),
            &toggle_key,
            detail_key,
            open,
            is_hovered(state, &toggle_key),
            true,
        )
    });
    for line in raw.iter() {
        items.push(20.0, |_| {
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .padding(edges(22.0, 0.0, 0.0, 0.0))
                .child(fixed_label(line, FS_BODY, dim(), 20.0))
        });
    }
}

/// "tool target" for the decision record; a detail that already starts with the tool's name
/// (the approval text does) is not prefixed again.
fn decision_call(tool: &str, detail: &str) -> String {
    let rest = detail
        .strip_prefix(tool)
        .filter(|rest| rest.is_empty() || rest.starts_with([' ', ':', '\n']));
    let target = rest.map_or(detail, |rest| rest.trim_start_matches([' ', ':', '\n']));
    let call = [tool, target.lines().next().unwrap_or_default()].join(" ");
    lumen_core::visible::reveal(call.trim()).into_owned()
}

/// The seconds a settled turn's process folds under, `None` while it runs or without tool calls.
pub(in crate::view) fn worked_fold(msg: &Msg, streaming: bool) -> Option<u32> {
    let running = msg
        .tools
        .iter()
        .any(|tool| tool_phase(&tool.status) == ToolPhase::Running);
    msg.worked_secs
        .filter(|_| !streaming && !running && !msg.tools.is_empty())
}

/// What a tool-run header shows and toggles.
struct ToolRunHeader<'a> {
    icon: AppIcon,
    sentence: &'a str,
    /// The run's key inside the thread; the toggle is `thread.tools.<key>`.
    key: String,
    /// The details id the toggle opens.
    detail_key: String,
    expanded: bool,
    /// Every tool of the run completed: a check mark follows the sentence.
    succeeded: bool,
    /// Failed and interrupted call counts shown after the sentence.
    failed: usize,
    interrupted: usize,
    /// Target of the latest call, shown truncated after a settled run of several calls.
    latest: Option<&'a str>,
}

/// The tool-run header: one line while the sentence fits, otherwise it wraps under its glyph so no
/// word is ever cut off at a narrow lane.
fn tool_run_header(state: &State, run: ToolRunHeader<'_>, chat_w: f32) -> (f32, El) {
    let ToolRunHeader {
        icon,
        sentence,
        key,
        detail_key,
        expanded,
        succeeded,
        failed,
        interrupted,
        latest,
    } = run;
    let toggle_key = format!("thread.tools.{key}");
    let hovered = is_hovered(state, &toggle_key);
    let text_w = (chat_w - 14.0 - 6.0 - 4.0).max(80.0);
    let mut marks: Vec<String> = Vec::new();
    if failed > 0 {
        marks.push(tr_args(
            "chat_agents.tool.failed_count",
            &[("n", Arg::Usize(failed))],
        ));
    }
    if interrupted > 0 {
        marks.push(tr_args(
            "chat_agents.tool.interrupted_count",
            &[("n", Arg::Usize(interrupted))],
        ));
    }
    let counts = (!marks.is_empty()).then(|| {
        let text = format!("· {}", marks.join(", "));
        let w = (text_width_px(&text, FS_SMALL, false) + 1.0).ceil();
        // A failure must not be as faint as the rest of the summary.
        let ink = if failed > 0 { red() } else { dim() };
        El::text(text, FS_SMALL, ink).size(Size::Fixed(w), Size::Fixed(16.0))
    });
    let counts_w = counts.as_ref().map_or(0.0, |_| {
        text_width_px(&format!("· {}", marks.join(", ")), FS_SMALL, false) + 12.0
    });
    // Text room left after the counts stay on the first line.
    let line_w = (text_w - counts_w).max(80.0);
    let single_line = text_width_px(sentence, FS_BODY, false) + 1.0 <= line_w;
    let wrapped = if single_line {
        vec![sentence.to_owned()]
    } else {
        wrap_to_width(sentence, FS_BODY, line_w, false)
    };
    // The header clamps its sentence to two lines (`line-clamp-2`); every line is fitted so no
    // word width ever exceeds the box at narrow lanes.
    let lines: Vec<String> = if wrapped.len() <= 2 {
        wrapped
            .into_iter()
            .map(|line| fit_text(&line, FS_BODY, line_w, false))
            .collect()
    } else {
        let rest = wrapped[1..].join(" ");
        vec![
            fit_text(&wrapped[0], FS_BODY, line_w, false),
            fit_text(&rest, FS_BODY, line_w, false),
        ]
    };
    let latest_room = if single_line {
        (line_w
            - text_width_px(sentence, FS_BODY, false)
            - if succeeded { 18.0 } else { 0.0 }
            - 8.0)
            .floor()
    } else {
        0.0
    };
    let latest_text = latest
        .filter(|_| latest_room >= 32.0)
        .map(|text| fit_text(text, FS_SMALL, latest_room, false));
    let latest_w = latest_text.as_ref().map_or(0.0, |text| {
        (text_width_px(text, FS_SMALL, false) + 1.0).ceil()
    });
    if single_line && counts.is_none() && latest_text.is_none() {
        let mut toggle = meta_toggle(
            icon,
            sentence,
            &toggle_key,
            detail_key,
            expanded,
            hovered,
            false,
        );
        if succeeded && text_width_px(sentence, FS_BODY, false) + 1.0 + 18.0 <= text_w {
            toggle = toggle.child(El::icon(icons::svg(AppIcon::Check), ICON_SM, dim()));
        }
        return (META_TOGGLE_H, toggle);
    }
    if single_line {
        let color = if hovered { fg_text() } else { dim() };
        let budget = (line_w - if succeeded { 18.0 } else { 0.0 } - latest_w - 4.0).max(40.0);
        let label = fit_text(sentence, FS_BODY, budget, false);
        let label_w = (text_width_px(&label, FS_BODY, false) + 1.0).ceil();
        let mut toggle = row()
            .key(toggle_key)
            .role("button")
            .label(sentence)
            .checked(expanded)
            .focusable(true)
            .size(Size::Grow(1.0), Size::Fixed(META_TOGGLE_H))
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
            .gap(6.0)
            .align(Align::Center)
            .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
            .child(El::icon(icons::svg(icon), ICON_MD, dim()))
            .child(El::text(label, FS_BODY, color).size(Size::Fixed(label_w), Size::Fixed(21.0)));
        if let Some(counts) = counts {
            toggle = toggle.child(counts);
        }
        if succeeded && latest_text.is_none() && label_w + counts_w + 22.0 <= text_w {
            toggle = toggle.child(El::icon(icons::svg(AppIcon::Check), ICON_SM, dim()));
        }
        if let Some(latest) = latest_text {
            toggle = toggle.child(
                El::text(latest, FS_SMALL, dim()).size(Size::Fixed(latest_w), Size::Fixed(16.0)),
            );
        }
        return (META_TOGGLE_H, toggle);
    }
    let height = META_TOGGLE_H + (lines.len().saturating_sub(1)) as f32 * 20.0;
    let color = if hovered { fg_text() } else { dim() };
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(height - 4.0))
        .gap(0.0);
    for line in &lines {
        text = text.child(fixed_label(line, FS_BODY, color, 20.0));
    }
    let mut toggle = row()
        .key(toggle_key)
        .role("button")
        .label(sentence)
        .checked(expanded)
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(height))
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .gap(6.0)
        .padding(edges(0.0, 2.0, 0.0, 0.0))
        .align(Align::Start)
        .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
        .child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(20.0))
                .align(Align::Center)
                .child(El::icon(icons::svg(icon), ICON_MD, color)),
        )
        .child(text);
    if let Some(counts) = counts {
        toggle = toggle.child(counts);
    }
    (height, toggle)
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
