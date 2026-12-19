//! In-app toast card stack: completion, approval, error and background-job cards with actions.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{State, Toast, ToastKind};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_LG, accent, accent_ink, dim, edges, fg_text, muted, over,
    red, yellow,
};
use crate::view::widgets::{is_hovered, spacer};

/// `min(26rem, calc(100vw - 2rem))`.
const TOAST_W: f32 = 416.0;
const TOAST_RIGHT: f32 = 16.0;
/// Clear the 23px status bar and keep 16px of air above it (`2.5rem` bottom inset).
const TOAST_BOTTOM: f32 = 40.0;
const TOAST_PAD: f32 = 12.0;
const TOAST_GAP: f32 = 8.0;
const TOAST_MAX_VISIBLE: usize = 4;
const TOAST_ACTIONS_H: f32 = 24.0;
const TOAST_ACTIONS_GAP: f32 = 8.0;
const TOAST_LINE_H: f32 = 16.0;
const TOAST_TITLE_H: f32 = 20.0;
const TOAST_HEADER_H: f32 = 24.0;
const TOAST_CLOSE_W: f32 = 24.0;
const TOAST_OVERFLOW_H: f32 = 32.0;

/// Round a measured control width up to the 4px grid so painted boxes stay on-pixel.
fn snap4(value: f32) -> f32 {
    (value / 4.0).ceil() * 4.0
}

/// Wrapped body lines of a toast at `text_w`, capped at two visible lines.
fn toast_body_lines(toast: &Toast, text_w: f32) -> Vec<String> {
    if toast.body.trim().is_empty() {
        return Vec::new();
    }
    let mut lines = wrap_to_width(toast.body.trim(), FS_SMALL, text_w, false);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(fit_text(&rest, FS_SMALL, text_w, false));
    }
    lines
}

fn toast_text_w(inner_w: f32) -> f32 {
    (inner_w - 18.0 - 8.0 - TOAST_CLOSE_W - 8.0).max(40.0)
}

fn toast_card_height(toast: &Toast, inner_w: f32) -> f32 {
    let body_lines = toast_body_lines(toast, toast_text_w(inner_w));
    let body_h = if body_lines.is_empty() {
        0.0
    } else {
        4.0 + body_lines.len() as f32 * TOAST_LINE_H
    };
    TOAST_PAD * 2.0 + TOAST_HEADER_H + body_h + TOAST_ACTIONS_GAP + TOAST_ACTIONS_H
}

fn icon_for(kind: ToastKind) -> AppIcon {
    match kind {
        ToastKind::Turn => AppIcon::MessageSquare,
        ToastKind::Agent => AppIcon::Bot,
        ToastKind::Approval => AppIcon::ShieldQuestion,
        ToastKind::Error => AppIcon::Stop,
        ToastKind::Job => AppIcon::Wrench,
        ToastKind::Test => AppIcon::Inbox,
    }
}

fn tone_for(kind: ToastKind) -> Color {
    match kind {
        ToastKind::Approval => yellow(),
        ToastKind::Error => red(),
        ToastKind::Turn | ToastKind::Agent | ToastKind::Job => accent(),
        ToastKind::Test => muted(),
    }
}

/// The toast stack, when any card is open. Anchored bottom-right above the status bar and below
/// dialogs.
pub(super) fn toast_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let toasts = state.toasts();
    if toasts.is_empty() {
        return None;
    }
    let w = TOAST_W.min((width - 2.0 * TOAST_RIGHT).max(240.0));
    let inner_w = (w - TOAST_PAD * 2.0).max(80.0);
    let pending: Vec<u64> = state
        .pending_approvals()
        .into_iter()
        .map(|item| item.id)
        .collect();
    let visible: Vec<&Toast> = toasts.iter().take(TOAST_MAX_VISIBLE).collect();
    let overflow = toasts.len().saturating_sub(visible.len());
    let cards_h: f32 = visible
        .iter()
        .map(|toast| toast_card_height(toast, inner_w))
        .sum();
    let gaps = visible.len().saturating_sub(1) + usize::from(overflow > 0);
    let overflow_h = if overflow > 0 { TOAST_OVERFLOW_H } else { 0.0 };
    let stack_h = cards_h + gaps as f32 * TOAST_GAP + overflow_h;
    let x = (width - TOAST_RIGHT - w).max(8.0);
    let y = (height - TOAST_BOTTOM - stack_h).max(8.0);
    let mut stack = col()
        .key("toast.stack")
        .role("list")
        .label(tr("toast.notifications"))
        .size(Size::Fixed(w), Size::Fixed(stack_h))
        .absolute(x, y)
        .layer(1)
        .gap(TOAST_GAP);
    for toast in visible {
        let approve_pending = toast
            .approval_id
            .is_some_and(|approval_id| pending.contains(&approval_id));
        stack = stack.child(toast_card(state, toast, inner_w, approve_pending));
    }
    if overflow > 0 {
        stack = stack.child(overflow_row(state, w, overflow));
    }
    Some(stack)
}

fn overflow_row(state: &State, w: f32, overflow: usize) -> El {
    let key = "toast.more";
    let hovered = is_hovered(state, key);
    let label = tr_args("toast.more", &[("n", Arg::Usize(overflow))]);
    row()
        .button(key, label.clone())
        .size(Size::Fixed(w), Size::Fixed(TOAST_OVERFLOW_H))
        .padding(Edges::xy(12.0, 0.0))
        .fill(if hovered {
            fg_u8(if t().dark { 18 } else { 12 })
        } else {
            t().popover
        })
        .border(over(t().border, t().popover), 1.0)
        .radius(RADIUS_LG)
        .align(Align::Center)
        .gap(8.0)
        .on_press(|s: &mut State| s.open_inbox())
        .child(El::icon(icons::svg(AppIcon::Inbox), 13.0, muted()))
        .child(
            El::text(
                label.clone(),
                FS_SMALL,
                if hovered { fg_text() } else { muted() },
            )
            .medium()
            .size(
                Size::Fixed(text_width_px(&label, FS_SMALL, true) + 1.0),
                Size::Fixed(16.0),
            ),
        )
}

fn toast_card(state: &State, toast: &Toast, inner_w: f32, approve_pending: bool) -> El {
    let toast_id = toast.id;
    let dismiss_key = format!("toast.dismiss.{toast_id}");
    let open_key = format!("toast.open.{toast_id}");
    let approve_key = format!("toast.approve.{toast_id}");
    let close_w = TOAST_CLOSE_W;
    let icon_w = 18.0;
    let text_w = toast_text_w(inner_w);
    let title = if toast.count > 1 {
        format!("{} ×{}", toast.title, toast.count)
    } else {
        toast.title.clone()
    };
    let title = fit_text(&title, FS_BODY, text_w, true);
    let body_lines = toast_body_lines(toast, text_w);
    let body_h = if body_lines.is_empty() {
        0.0
    } else {
        4.0 + body_lines.len() as f32 * TOAST_LINE_H
    };
    let actions_h = TOAST_ACTIONS_GAP + TOAST_ACTIONS_H;
    let card_h = TOAST_PAD * 2.0 + TOAST_HEADER_H + body_h + actions_h;
    let tone = tone_for(toast.kind);

    let mut text_col = col()
        .size(Size::Grow(1.0), Size::Fixed(TOAST_TITLE_H + body_h))
        .gap(0.0)
        .child(
            El::text(title, FS_BODY, fg_text())
                .semibold()
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(TOAST_TITLE_H)),
        );
    for line in &body_lines {
        text_col = text_col.child(
            El::text(line.clone(), FS_SMALL, fg_u8(204))
                .size(Size::Fixed(text_w), Size::Fixed(TOAST_LINE_H)),
        );
    }

    let mut header = row()
        .size(Size::Grow(1.0), Size::Fixed(TOAST_HEADER_H + body_h))
        .align(Align::Start)
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(icon_w), Size::Fixed(TOAST_HEADER_H))
                .align(Align::Center)
                .child(El::icon(icons::svg(icon_for(toast.kind)), 15.0, tone)),
        )
        .child(text_col);
    header = header.child(icon_action(
        state,
        &dismiss_key,
        &tr("toast.dismiss"),
        AppIcon::Close,
        close_w,
        move |s: &mut State| {
            s.dismiss_toast(toast_id);
        },
    ));

    let mut actions = row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(TOAST_ACTIONS_GAP + TOAST_ACTIONS_H),
        )
        .align(Align::Center)
        .gap(8.0)
        .padding(edges(icon_w + 8.0, TOAST_ACTIONS_GAP, 0.0, 0.0));
    let open_label = tr("toast.open");
    let open_w = snap4((text_width_px(&open_label, FS_SMALL, true) + 20.0).max(48.0));
    actions = actions.child(text_action(
        state,
        &open_key,
        &open_label,
        open_w,
        false,
        move |s: &mut State| {
            s.open_toast(toast_id);
        },
    ));
    if toast.kind == ToastKind::Approval && toast.approval_id.is_some() && approve_pending {
        let approve_label = tr("toast.approve");
        let approve_w = snap4((text_width_px(&approve_label, FS_SMALL, true) + 20.0).max(64.0));
        actions = actions.child(text_action(
            state,
            &approve_key,
            &approve_label,
            approve_w,
            true,
            move |s: &mut State| {
                s.approve_toast(toast_id);
            },
        ));
    }
    actions = actions.child(spacer());
    actions = actions.child(
        El::text(toast.kind.label(), FS_TINY, dim())
            .fit_content()
            .height(Size::Fixed(15.0)),
    );

    col()
        .key(format!("toast.card.{toast_id}"))
        .role("listitem")
        .label(tr_args(
            "toast.card_aria",
            &[
                ("kind", Arg::Str(toast.kind.label())),
                ("title", Arg::Str(&toast.title)),
            ],
        ))
        .size(Size::Fixed(inner_w + TOAST_PAD * 2.0), Size::Fixed(card_h))
        .fill(t().popover)
        .border(over(t().border, t().popover), 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::all(TOAST_PAD))
        .gap(0.0)
        .clip()
        .child(header)
        .child(actions)
}

fn text_action(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    primary: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let fill = if primary {
        if hovered {
            over(accent(), t().popover)
        } else {
            accent()
        }
    } else if hovered {
        fg_u8(if t().dark { 22 } else { 14 })
    } else {
        Color::TRANSPARENT
    };
    let color = if primary {
        accent_ink()
    } else if hovered {
        fg_text()
    } else {
        fg_u8(204)
    };
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(TOAST_ACTIONS_H))
        .fill(fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .on_press(press)
        .child(
            El::text(label.to_owned(), FS_SMALL, color)
                .medium()
                .size(Size::Fixed(width - 4.0), Size::Fixed(16.0)),
        )
}

fn icon_action(
    state: &State,
    key: &str,
    label: &str,
    icon: AppIcon,
    size: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(size), Size::Fixed(TOAST_HEADER_H))
        .fill(if hovered {
            fg_u8(if t().dark { 22 } else { 14 })
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .on_press(press)
        .child(El::icon(
            icons::svg(icon),
            13.0,
            if hovered { fg_text() } else { muted() },
        ))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn each_toast_kind_has_an_icon_and_tone() {
        let mut seen: HashMap<AppIcon, usize> = HashMap::new();
        for kind in [
            ToastKind::Turn,
            ToastKind::Agent,
            ToastKind::Approval,
            ToastKind::Error,
            ToastKind::Job,
            ToastKind::Test,
        ] {
            let _ = (icon_for(kind), tone_for(kind));
            *seen.entry(icon_for(kind)).or_insert(0) += 1;
        }
        assert!(!seen.is_empty());
    }
}
