//! Chat find bar (Cmd+F): floats at the top right of the transcript, over it, with the query
//! field, active/total count, previous/next and close.

use crate::icons::AppIcon;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_SMALL, FS_TINY, muted, over};
use crate::view::widgets::{drop_shadow, is_hovered};
use lumen_framework::{AccessInfo, Live};

const FIND_W: f32 = 340.0;
const FIND_H: f32 = 34.0;
const BTN: f32 = 24.0;

fn find_button(
    state: &State,
    icon: AppIcon,
    key: &str,
    label: &str,
    disabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = !disabled && is_hovered(state, key);
    let color = if disabled {
        let m = muted();
        Color::rgba(m.r, m.g, m.b, 110)
    } else {
        muted()
    };
    let mut button = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(!disabled)
        .access(AccessInfo::default().with_disabled(disabled))
        .size(Size::Fixed(BTN), Size::Fixed(BTN))
        .fill(if hovered {
            crate::view::widgets::ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .radius(8.0)
        .center()
        .child(El::icon(
            crate::icons::svg(icon),
            14.0,
            if hovered {
                t().accent_foreground
            } else {
                color
            },
        ));
    if !disabled {
        button = button.on_press(press);
    }
    button
}

/// The open chat find bar positioned in the transcript row of a pane `pane_w` wide.
pub(in crate::view) fn chat_find_bar(state: &State, pane_w: f32) -> Option<El> {
    let bar = state.chat_find_bar()?;
    let width = FIND_W.min((pane_w - 32.0).max(200.0));
    let x = (pane_w - width - 16.0).max(8.0);
    let page = t().chat_canvas;
    let status = if bar.incomplete {
        tr("chat_agents.find.incomplete")
    } else if !bar.query.is_empty() && bar.match_count == 0 {
        tr("chat_agents.find.no_results")
    } else {
        bar.summary.clone()
    };
    let status_w = if status.is_empty() {
        0.0
    } else {
        let natural = text_width_px(&status, FS_TINY, false).ceil() + 1.0 + 8.0;
        natural.min((width * 0.55).floor())
    };
    // Inner width: bar padding 8 each side and the 1px border inside the fixed width. Children:
    // status, two 5px divider slots, three 24px buttons and six 4px gaps.
    let inner_w = (width - 18.0).max(60.0);
    let dividers_w = 10.0;
    let buttons_w = BTN * 3.0;
    let gaps = 4.0 * 6.0;
    let field_w = (inner_w - status_w - dividers_w - buttons_w - gaps).max(40.0);
    let displayed = &bar.display;
    let caret = displayed.caret.min(displayed.text.len());
    let prefix = displayed.text.get(..caret).unwrap_or("");
    let caret_px = text_width_px(prefix, FS_SMALL, false);
    let total_px = text_width_px(&displayed.text, FS_SMALL, false);
    let scroll = if bar.focused {
        (caret_px - field_w + 8.0)
            .clamp(0.0, (total_px - field_w + 8.0).max(0.0))
            .round()
    } else {
        0.0
    };
    let mut field = row()
        .key("chat.find.field")
        .role("searchbox")
        .label(tr("chat.find_in"))
        .focusable(true)
        .size(Size::Fixed(field_w), Size::Fixed(24.0))
        .clip()
        .align(Align::Center)
        .on_press(|s: &mut State| s.chat_find_focus());
    if displayed.text.is_empty() {
        field = field.child(
            El::text(
                fit_text(&tr("chat.find_in"), FS_SMALL, field_w, false),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(field_w), Size::Fixed(16.0)),
        );
    } else {
        field = field.child(
            El::text(displayed.text.clone(), FS_SMALL, t().foreground)
                .size(
                    Size::Fixed((total_px + 2.0).max(field_w)),
                    Size::Fixed(16.0),
                )
                .absolute(-scroll, 0.0),
        );
    }
    if let Some(preedit) = &displayed.preedit {
        let before = displayed.text.get(..preedit.start).unwrap_or("");
        let marked = displayed.text.get(preedit.clone()).unwrap_or("");
        let left = text_width_px(before, FS_SMALL, false) - scroll;
        let width = text_width_px(marked, FS_SMALL, false);
        field = field.child(
            row()
                .size(Size::Fixed(width.max(2.0)), Size::Fixed(1.0))
                .fill(t().primary)
                .absolute(left.round(), 18.0),
        );
    }
    if bar.focused {
        field = field.child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(16.0))
                .fill(t().foreground)
                .absolute((caret_px - scroll).round(), 4.0),
        );
    }
    let divider = || {
        row()
            .size(Size::Fixed(5.0), Size::Fixed(16.0))
            .center()
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(16.0))
                    .fill(over(t().border, page)),
            )
    };
    let no_matches = bar.match_count == 0;
    let mut panel = row()
        .key("chat.find")
        .role("search")
        .label(tr("chat.find_title"))
        .size(Size::Fixed(width), Size::Fixed(FIND_H))
        .absolute(0.0, 0.0)
        .fill(over(
            Color::rgba(t().popover.r, t().popover.g, t().popover.b, 242),
            page,
        ))
        .border(over(t().border, page), 1.0)
        .radius(8.0)
        .padding(Edges::xy(8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.chat_find_focus())
        .child(field);
    if status_w > 0.0 {
        let shown = fit_text(&status, FS_TINY, (status_w - 8.0).max(8.0), false);
        panel = panel.child(
            row()
                .key("chat.find.status")
                .role("status")
                .label(status.clone())
                .access(AccessInfo::default().with_live(Live::Polite))
                .size(Size::Fixed(status_w), Size::Fixed(16.0))
                .padding(Edges::xy(4.0, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_TINY, muted()).size(
                    Size::Fixed((text_width_px(&status, FS_TINY, false) + 1.0).min(status_w - 8.0)),
                    Size::Fixed(16.0),
                )),
        );
    }
    panel = panel
        .child(divider())
        .child(find_button(
            state,
            AppIcon::ChevronUp,
            "chat.find.prev",
            &tr("chat.find_prev"),
            no_matches,
            |s: &mut State| s.chat_find_step(false),
        ))
        .child(find_button(
            state,
            AppIcon::ChevronDown,
            "chat.find.next",
            &tr("chat.find_next"),
            no_matches,
            |s: &mut State| s.chat_find_step(true),
        ))
        .child(divider())
        .child(find_button(
            state,
            AppIcon::Close,
            "chat.find.close",
            &tr("chat.find_close"),
            false,
            |s: &mut State| s.close_chat_find(),
        ));
    let mut outer = row()
        .size(Size::Fixed(width), Size::Fixed(FIND_H))
        .absolute(x, 8.0)
        .layer(2);
    for layer in drop_shadow(0.0, 0.0, width, FIND_H, 8.0, 8.0, 24.0, (0.45, 0.16)) {
        outer = outer.child(layer);
    }
    Some(outer.child(panel))
}
