//! The hover action rows under user and assistant messages.

use super::*;
use crate::theme_tokens::SPACE_XS;
use crate::view::theme::{CONTROL, CONTROL_COMPACT, FS_SMALL, ICON_MD, LINE_H_SMALL, SPACE_LG};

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

/// Row action button: 24px, 14px glyph. Visible actions use the shared widget (hover accent fill);
/// hidden actions stay focusable and keyed at zero opacity (transparent glyph) so keyboard focus
/// can reach them, and row hover reveals them.
#[allow(clippy::too_many_arguments)]
pub(super) fn action_button(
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
pub(super) fn copy_action_button(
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
            t().text
        } else {
            idle
        })
        .fill(if hovered {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
        move |s: &mut State| {
            s.copy_with_feedback(&text, "message", &feedback_key);
        },
    )
}

/// Height of the row under a prompt: 4px under the bubble, the 24px buttons and the transcript's
/// 16px gap below.
pub(in crate::view) const USER_ACTIONS_H: f32 = 4.0 + 24.0 + 16.0;

/// Height of the control row under a response.
pub(in crate::view) const ASSISTANT_ACTIONS_H: f32 = CONTROL;

/// The action row under a prompt, 24px high with 4px gaps and end-aligned: Copy, Reply, timestamp,
/// Rewind, revealed on row hover or focus.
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
        .gap(SPACE_XS)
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
                .size(Size::Fixed(stamp_w), Size::Fixed(LINE_H_SMALL))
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
    let buttons = buttons.size(Size::Fixed(buttons_w), Size::Fixed(CONTROL_COMPACT));
    // The strip ends with its buttons: the gap under it stays clear of a link on the first line
    // of the response.
    let strip = row()
        .key(format!("msg.hit.{index}.{session_id}.actions"))
        .role("presentation")
        .label(tr("chat.composer.aria"))
        .size(Size::Fixed(chat_w), Size::Fixed(USER_ACTIONS_H - SPACE_LG))
        .padding(edges(0.0, SPACE_XS, 0.0, 0.0))
        .on_press(|s: &mut State| s.focus_composer())
        .child(spacer())
        .child(buttons);
    (
        USER_ACTIONS_H,
        col()
            .size(Size::Fixed(chat_w), Size::Fixed(USER_ACTIONS_H))
            .child(strip),
    )
}

/// The action row after a response, 8px below it with 4px gaps, pulled left so the first glyph
/// lines up with the text: Copy, Reply, Fork. The latest response keeps them visible; earlier ones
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
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(copy_action_button(
            state,
            key("copy"),
            &tr("chat.copy_message"),
            msg.text.clone(),
            shown,
            t().text_subtle,
        ))
        .child(action_button(
            state,
            key("reply"),
            &tr("chat.reply"),
            AppIcon::Reply,
            shown,
            t().text_subtle,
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
        t().text_subtle,
        true,
        move |s: &mut State| {
            if s.fork_session_at(index) {
                s.focus_composer();
            }
        },
    ));
    let mut count = 3.0;
    // Scroll this message to the top, then the time.
    buttons = buttons.child(action_button(
        state,
        key("top"),
        &tr("chat.scroll_to_top"),
        AppIcon::ArrowUp,
        shown,
        t().text_subtle,
        true,
        move |s: &mut State| {
            s.scroll_message_to_top(index);
        },
    ));
    count += 1.0;
    let mut buttons_w = 24.0 * count + 4.0 * (count - 1.0);
    if shown && let Some(label) = state.message_time_label(index) {
        // Faint 12px tabular time, one gap after the last button.
        let label_w = text_width_px(&label, FS_SMALL, false).ceil() + 1.0;
        buttons = buttons.child(
            El::text(label, FS_SMALL, dim()).size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
        );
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
    let buttons = buttons.size(lane, Size::Fixed(CONTROL_COMPACT));
    let mut item = col().size(Size::Grow(1.0), Size::Fixed(ASSISTANT_ACTIONS_H));
    // A failed latest turn also offers Retry (a small outline button), 8px after the icon actions.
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
