//! In-app toast card stack: completion, approval, error and background-job cards with actions.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{State, Toast, ToastKind};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px_weight, wrap_to_width};
use crate::view::theme::{ALPHA_NEAR, ALPHA_PRESSED, ALPHA_STRONG, green, muted, red, yellow};
use crate::view::theme::{FS_BODY, RADIUS_LG, edges, fg_text, over};
use crate::view::theme::{ICON_LG, ICON_SM};
use crate::view::widgets::is_hovered;
use lumen_framework::FontWeight;
use lumen_framework::{AccessInfo, Live};

/// `min(26rem, calc(100vw - 2rem))`.
const TOAST_W: f32 = 416.0;
const TOAST_RIGHT: f32 = 16.0;
/// `1rem` of air above the status bar, or above the window edge while the bar is hidden.
const TOAST_BOTTOM_AIR: f32 = 16.0;
/// Card border + CSS padding (`1px + 14px` top/bottom, `1px + 16px` right).
const PAD_TOP: f32 = 15.0;
const PAD_LEFT: f32 = 14.0;
const PAD_RIGHT: f32 = 16.0;
const ROW_GAP: f32 = 14.0;
const TITLE_H: f32 = 18.0;
const DESC_H: f32 = 19.0;
const CONTENT_GAP: f32 = 6.0;
const ACTIONS_GAP: f32 = 12.0;
const ACTION_H: f32 = 32.0;
const ACTION_RADIUS: f32 = 8.0;
const ACTION_FONT: f32 = 14.0;
const CLOSE_SIZE: f32 = 24.0;
/// Collapsed-stack step between the front card and each toast tucked behind it.
const SLIVER_STEP: f32 = 8.0;
/// Close button inset from the card's top and right border: centred on the title line.
const CLOSE_TOP: f32 = 12.0;
const CLOSE_RIGHT: f32 = 10.0;
const VISIBLE_BEHIND: usize = 2;

fn notice_surface() -> Color {
    if t().dark {
        over(fg_u8(ALPHA_PRESSED), t().popover)
    } else {
        t().popover
    }
}

fn notice_border() -> Color {
    let alpha = if t().dark { 56 } else { 51 };
    over(fg_u8(alpha), notice_surface())
}

fn notice_secondary() -> Color {
    let alpha = if t().dark { 26 } else { 15 };
    over(fg_u8(alpha), notice_surface())
}

/// Wrapped body lines of a toast at `text_w`.
fn toast_body_lines(toast: &Toast, text_w: f32) -> Vec<String> {
    if toast.body.trim().is_empty() {
        return Vec::new();
    }
    wrap_to_width(toast.body.trim(), FS_BODY, text_w, false)
}

fn toast_text_w(inner_w: f32) -> f32 {
    (inner_w - 16.0 - ROW_GAP).max(40.0)
}

fn content_height(toast: &Toast, inner_w: f32) -> f32 {
    let lines = toast_body_lines(toast, toast_text_w(inner_w));
    TITLE_H
        + if lines.is_empty() {
            0.0
        } else {
            CONTENT_GAP + lines.len() as f32 * DESC_H
        }
}

fn toast_card_height(toast: &Toast, inner_w: f32) -> f32 {
    PAD_TOP * 2.0 + content_height(toast, inner_w) + ACTIONS_GAP + ACTION_H
}

/// `icons` of Sonner: success, info, warning, error, loading.
fn icon_for(kind: ToastKind) -> AppIcon {
    match kind {
        ToastKind::Turn => AppIcon::CircleCheck,
        ToastKind::Agent => AppIcon::CircleCheck,
        ToastKind::Approval => AppIcon::TriangleAlert,
        ToastKind::Error => AppIcon::CircleAlert,
        ToastKind::Job | ToastKind::Deleted => AppIcon::Info,
        ToastKind::Test => AppIcon::Loader,
    }
}

/// The icon carries the severity, so a failure reads as one before its words are read.
fn icon_ink(kind: ToastKind) -> Color {
    match kind {
        ToastKind::Turn | ToastKind::Agent => green(),
        ToastKind::Approval => yellow(),
        ToastKind::Error => red(),
        ToastKind::Job | ToastKind::Deleted | ToastKind::Test => fg_text(),
    }
}

/// The toast stack, when any card is open: the newest card sits fully visible at the bottom-right
/// above the status bar and up to two older cards show their top edge from behind it.
pub(super) fn toast_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    // The approval card in the chat already asks; its toast would say it twice.
    let chat_up = crate::view::shell::panes::chat_on_screen(state);
    let asked_inline: Vec<u64> = if chat_up {
        state
            .visible_approvals()
            .into_iter()
            .map(|item| item.id)
            .collect()
    } else {
        Vec::new()
    };
    let toasts: Vec<_> = state
        .toasts()
        .iter()
        .filter(|toast| {
            !toast
                .approval_id
                .is_some_and(|id| asked_inline.contains(&id))
        })
        .cloned()
        .collect();
    if toasts.is_empty() {
        return None;
    }
    let widths = state.layout_widths();
    let main_left = widths.rail + widths.sidebar;
    let mut w = TOAST_W.min((width - 2.0 * TOAST_RIGHT).max(240.0));
    // Where the column right of the chat (the inspector) holds a readable toast, the stack
    // narrows into it and stays at the bottom right instead of floating above the composer.
    let beside_chat = width - (main_left + widths.main) - 2.0 * TOAST_RIGHT;
    if chat_up && beside_chat >= 240.0 {
        w = w.min(beside_chat);
    }
    let inner_w = (w - PAD_LEFT - PAD_RIGHT).max(80.0);
    // A question or a secret needs an answer, not an "Approve": its toast only offers Open.
    let pending: Vec<u64> = state
        .pending_approvals()
        .into_iter()
        .map(|item| item.id)
        .filter(|id| {
            state.approval_questions(*id).is_empty() && state.approval_secret(*id).is_none()
        })
        .collect();
    let front = &toasts[0];
    let front_h = toast_card_height(front, inner_w);
    let behind_count = (toasts.len() - 1).min(VISIBLE_BEHIND);
    let stack_h = front_h + behind_count as f32 * SLIVER_STEP;
    let x = (width - TOAST_RIGHT - w).max(8.0);
    // Over the chat column the stack sits above the composer, never on it.
    let over_chat = chat_up && x + w > main_left && x < main_left + widths.main;
    let lift = if over_chat {
        crate::view::shell::panes::chat_bottom_reserve(state, widths.main, height) + 8.0
    } else {
        TOAST_BOTTOM_AIR
    };
    let y = (height - lift - state.status_bar_h() - stack_h).max(8.0);
    let mut stack = col()
        .key("toast.stack")
        .role("list")
        .label(tr("toast.notifications"))
        .size(Size::Fixed(w), Size::Fixed(stack_h))
        .absolute(x, y)
        .layer(1)
        // A notification never takes the keyboard from the page under it.
        .modeless()
        .gap(0.0);
    // Cards behind the front card are whole cards of its height, narrower and a step higher, so
    // the front card covers all but a rounded top edge. The oldest cards stay in the tree
    // (accessibility/labels) but paint nothing.
    for index in (1..toasts.len()).rev() {
        let toast = &toasts[index];
        let approve_pending = toast
            .approval_id
            .is_some_and(|approval_id| pending.contains(&approval_id));
        let wrapper = if index <= behind_count {
            let bw = w - index as f32 * 24.0;
            let by = (behind_count - index) as f32 * SLIVER_STEP;
            col()
                .absolute(index as f32 * 12.0, by)
                .size(Size::Fixed(bw), Size::Fixed(front_h))
                .child(
                    toast_card(state, toast, inner_w, approve_pending, bw, true)
                        .size(Size::Fixed(bw), Size::Fixed(front_h))
                        .shadow(lumen_framework::Shadow::sm()),
                )
        } else {
            col()
                .absolute(0.0, 0.0)
                .size(Size::Fixed(0.0), Size::Fixed(0.0))
                .clip()
                .child(toast_card(state, toast, inner_w, approve_pending, w, true))
        };
        stack = stack.child(wrapper);
    }
    let approve_pending = front
        .approval_id
        .is_some_and(|approval_id| pending.contains(&approval_id));
    stack = stack.child(
        col()
            .absolute(0.0, behind_count as f32 * SLIVER_STEP)
            .size(Size::Fixed(w), Size::Fixed(front_h))
            .child(
                toast_card(state, front, inner_w, approve_pending, w, false)
                    .shadow(lumen_framework::Shadow::notice(t().dark)),
            ),
    );
    Some(stack)
}

/// One Sonner-style card: icon and copy in the first row, action buttons wrapping below the
/// copy, and the close button in the top-right corner.
fn toast_card(
    state: &State,
    toast: &Toast,
    inner_w: f32,
    approve_pending: bool,
    card_w: f32,
    shell: bool,
) -> El {
    let toast_id = toast.id;
    let dismiss_key = format!("toast.dismiss.{toast_id}");
    let open_key = format!("toast.open.{toast_id}");
    let approve_key = format!("toast.approve.{toast_id}");
    let text_w = toast_text_w(inner_w);
    let title = crate::view::inbox::shown_title(&toast.title);
    let card_title = title.clone();
    let title_w = text_w - CLOSE_SIZE;
    let title = fit_text(&title, FS_BODY, title_w, true);
    let body_lines = toast_body_lines(toast, text_w);
    let content_h = content_height(toast, inner_w);
    let card_h = toast_card_height(toast, inner_w);

    let mut text_col = col()
        .size(Size::Grow(1.0), Size::Fixed(content_h))
        .gap(CONTENT_GAP)
        .child(
            El::text(title, FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(title_w + 1.0), Size::Fixed(TITLE_H)),
        );
    if !body_lines.is_empty() {
        let mut body_col = col()
            .size(
                Size::Grow(1.0),
                Size::Fixed(body_lines.len() as f32 * DESC_H),
            )
            .gap(0.0);
        for line in &body_lines {
            body_col = body_col.child(
                El::text(line.clone(), FS_BODY, fg_u8(ALPHA_STRONG))
                    .size(Size::Fixed(text_w), Size::Fixed(DESC_H)),
            );
        }
        text_col = text_col.child(body_col);
    }
    let icon_box = row().size(Size::Fixed(16.0), Size::Fixed(16.0)).child(
        if toast.kind == ToastKind::Test {
            // Sonner's loading toast: the icon turns.
            crate::view::widgets::loading_spinner(16.0, fg_text())
        } else {
            El::icon(
                icons::svg(icon_for(toast.kind)),
                ICON_LG,
                icon_ink(toast.kind),
            )
        }
        .absolute(0.0, 2.0),
    );
    let header = row()
        .size(Size::Fixed(inner_w), Size::Fixed(content_h))
        .align(Align::Start)
        .gap(ROW_GAP)
        .child(icon_box)
        .child(text_col);

    let mut actions = row()
        .size(Size::Fixed(inner_w), Size::Fixed(ACTION_H))
        .align(Align::Center)
        .gap(10.0)
        .padding(edges(16.0 + ROW_GAP, 0.0, 0.0, 0.0));
    let undo = toast.kind == ToastKind::Deleted;
    let open_label = tr(if undo {
        "session.undo.action"
    } else {
        "toast.open"
    });
    actions = actions.child(action_button(
        state,
        &open_key,
        &open_label,
        false,
        move |s: &mut State| {
            if undo {
                s.undo_session_delete();
            } else {
                s.open_toast(toast_id);
            }
        },
    ));
    if let Some(pane) = crate::state::i18n::referenced_pane(&toast.body) {
        actions = actions.child(action_button(
            state,
            &format!("toast.pane.{toast_id}"),
            &crate::state::i18n::open_pane_label(pane),
            false,
            move |s: &mut State| {
                s.dismiss_toast(toast_id);
                s.show_settings_pane(pane);
            },
        ));
    }
    if state.toast_offers_fix(toast_id) {
        actions = actions.child(action_button(
            state,
            &format!("toast.fix.{toast_id}"),
            &tr("review_loop.check.fix"),
            true,
            move |s: &mut State| {
                s.fix_toast_checks(toast_id);
            },
        ));
    }
    // Once a frame for the front card, approval or not: a card that just took another's place
    // does not take the click aimed at it.
    let answerable =
        !shell && state.place_front_toast(toast_id, toast.approval_id.filter(|_| approve_pending));
    if toast.kind == ToastKind::Approval && toast.approval_id.is_some() && approve_pending {
        let approve_label = tr("toast.approve");
        let approve = action_button(
            state,
            &approve_key,
            &approve_label,
            true,
            move |s: &mut State| {
                s.approve_toast(toast_id);
            },
        );
        actions = actions.child(if answerable || shell {
            approve
        } else {
            disabled_button(&approve_key, &approve_label)
        });
    }

    let live = match toast.kind {
        ToastKind::Approval | ToastKind::Error => Live::Assertive,
        ToastKind::Turn
        | ToastKind::Agent
        | ToastKind::Job
        | ToastKind::Test
        | ToastKind::Deleted => Live::Polite,
    };
    let close_hovered = is_hovered(state, &dismiss_key);
    let close =
        crate::view::widgets::press::Pressable::new(dismiss_key.clone(), tr("toast.dismiss"))
            .rest(if close_hovered {
                notice_secondary()
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(CLOSE_SIZE), Size::Fixed(CLOSE_SIZE))
                    // Offsets count from the content box, inside the card's padding.
                    .absolute(
                        card_w - PAD_LEFT - CLOSE_RIGHT - CLOSE_SIZE,
                        CLOSE_TOP - PAD_TOP,
                    )
                    .layer(2)
                    .radius(ACTION_RADIUS)
                    .center()
                    .child(El::icon(
                        icons::svg(AppIcon::Close),
                        ICON_SM,
                        if close_hovered { fg_text() } else { muted() },
                    )),
                move |s: &mut State| {
                    s.dismiss_toast(toast_id);
                },
            );
    let card_key = format!("toast.card.{toast_id}");
    let card = col()
        .enter(crate::view::widgets::enter::toast(&card_key))
        .key(card_key)
        .role("listitem")
        .label(tr_args(
            "toast.card_aria",
            &[
                (
                    "kind",
                    Arg::Str(&crate::state::i18n::tr_source(toast.kind.label())),
                ),
                ("title", Arg::Str(&card_title)),
            ],
        ))
        .access(AccessInfo::default().with_live(live))
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .fill(notice_surface())
        .border(notice_border(), 1.0)
        .radius(RADIUS_LG)
        .padding(edges(PAD_LEFT, PAD_TOP, PAD_RIGHT, PAD_TOP))
        .gap(ACTIONS_GAP);
    // Cards tucked behind the front card only paint a border sliver: their copy and buttons stay
    // out of the tree so nothing is shaped into a fully clipped wrapper.
    if shell {
        card
    } else {
        card.child(header).child(actions).child(close)
    }
}

fn action_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let label_w = text_width_px_weight(label, ACTION_FONT, FontWeight::Medium).ceil();
    let width = label_w + 24.0;
    let fill = if primary {
        if hovered {
            over(fg_u8(ALPHA_NEAR), t().primary)
        } else {
            t().primary
        }
    } else if hovered {
        notice_secondary()
    } else {
        notice_surface()
    };
    let border = if primary {
        Color::TRANSPARENT
    } else {
        notice_border()
    };
    let color = if primary {
        t().primary_foreground
    } else {
        t().popover_foreground
    };
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(ACTION_H))
                .radius(ACTION_RADIUS)
                .border(border, 1.0)
                .center()
                .child(
                    El::text(label.to_owned(), ACTION_FONT, color)
                        .medium()
                        .size(Size::Fixed(label_w), Size::Fixed(20.0)),
                ),
            press,
        )
}

/// The look and name of a button that cannot be pressed yet.
fn disabled_button(key: &str, label: &str) -> El {
    let label_w = text_width_px_weight(label, ACTION_FONT, FontWeight::Medium).ceil();
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .access(AccessInfo::default().with_disabled(true))
        .size(Size::Fixed(label_w + 24.0), Size::Fixed(ACTION_H))
        .radius(ACTION_RADIUS)
        .border(notice_border(), 1.0)
        .center()
        .child(
            El::text(label.to_owned(), ACTION_FONT, muted())
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(20.0)),
        )
}
