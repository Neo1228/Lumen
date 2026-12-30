//! The round send button, which turns into Stop or Queue.

use super::composer_replaced;
use crate::icons::{self, AppIcon};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::ICON_LG;
use crate::view::theme::RADIUS_2XL;
use crate::view::theme::{accent, accent_ink, composer_fill, fg_text, muted};
use crate::view::widgets::is_hovered;
use lumen_framework::AccessInfo;

fn composer_is_empty(state: &State) -> bool {
    state.composer().draft.trim().is_empty() && state.pending_images().is_empty()
}

/// Whether the composer's round button is Stop. It belongs to the chat whose turn it is, and
/// gives way to Queue once there is a draft. No other control on screen offers Stop while it
/// does.
pub(in crate::view) fn composer_offers_stop(state: &State) -> bool {
    state.turn_is_here() && composer_is_empty(state) && !composer_replaced(state)
}

/// The round send button, which turns into Stop while a turn runs.
///
/// Composer action buttons: `size-8 rounded-full`;
/// Send is `composer-primary` (`bg-primary text-primary-foreground hover:bg-primary/90`), Stop is
/// `composer-secondary` (`bg-secondary text-secondary-foreground hover:bg-secondary/80`) with a
/// `size-3.5 fill-current` square, and a disabled button is `bg-foreground/12 text-muted-foreground`
/// with no border (measured flat `#373737` on the `#1e1e1e` card).
pub(super) fn send_button(state: &State) -> El {
    let send_hovered = is_hovered(state, "ctrl.send");
    let surface = composer_fill();
    let empty = composer_is_empty(state);
    let stops = composer_offers_stop(state);
    let send_disabled = empty && !stops;
    let (send_bg, send_color) = if stops {
        (
            if send_hovered {
                crate::theme_tokens::mix(t().secondary, surface, 80.0)
            } else {
                t().secondary
            },
            t().secondary_foreground,
        )
    } else if empty {
        (crate::theme_tokens::mix(fg_text(), surface, 12.0), muted())
    } else {
        (
            if send_hovered {
                crate::theme_tokens::mix(accent(), surface, 90.0)
            } else {
                accent()
            },
            accent_ink(),
        )
    };
    let label = if send_disabled {
        tr("chat_agents.send.blocked")
    } else if stops {
        tr("chat.composer.stop_agent")
    } else if state.enter_queues() {
        tr("chat.composer.queue")
    } else {
        tr("chat.composer.send")
    };
    let mut button = row()
        .key("ctrl.send")
        .focusable(!send_disabled)
        .access(AccessInfo::default().with_disabled(send_disabled))
        .size(Size::Fixed(32.0), Size::Fixed(32.0))
        .fill(send_bg)
        .radius(RADIUS_2XL)
        .center()
        .role("button")
        .label(label);
    if !send_disabled {
        button = button.on_press(|s: &mut State| {
            // `stops = isWorking && !hasDraft`: a typed draft sends while the agent works.
            if s.turn_is_here() && s.composer().draft.trim().is_empty() {
                s.stop();
            } else {
                s.submit_from_composer();
            }
        });
    }
    button.child(if stops {
        El::icon(icons::svg(AppIcon::Stop), ICON_LG, send_color)
    } else if state.enter_queues() {
        // A draft typed while a turn runs queues behind it (Cmd+Enter steers).
        El::icon(icons::svg(AppIcon::ListEnd), ICON_LG, send_color)
    } else {
        El::icon(icons::svg(AppIcon::ArrowUp), ICON_LG, send_color)
    })
}
