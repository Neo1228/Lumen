//! Chat find bar (Cmd+F): floats at the top right of the transcript, over it, with the query
//! field, active/total count, previous/next and close.

use crate::icons::AppIcon;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_SMALL, FS_TINY, muted, over};
use crate::view::widgets::icon_button;

const FIND_W: f32 = 340.0;
const FIND_H: f32 = 34.0;
const SUMMARY_W: f32 = 64.0;

/// The open chat find bar positioned in the transcript row of a pane `pane_w` wide.
pub(in crate::view) fn chat_find_bar(state: &State, pane_w: f32) -> Option<El> {
    let bar = state.chat_find_bar()?;
    let width = FIND_W.min((pane_w - 32.0).max(200.0));
    let x = (pane_w - width - 16.0).max(8.0);
    let page = t().chat_canvas;
    let field_w = (width - 16.0 - SUMMARY_W - 3.0 * 24.0 - 4.0 * 4.0).max(60.0);
    let displayed = &bar.display;
    let query_shown = fit_text(&displayed.text, FS_SMALL, field_w - 12.0, false);
    let truncated = query_shown.chars().count() < displayed.text.chars().count();
    let caret = displayed.caret.min(displayed.text.len());
    let prefix = displayed.text.get(..caret).unwrap_or("");
    let caret_x = if truncated {
        None
    } else {
        Some(text_width_px(prefix, FS_SMALL, false).round())
    };
    let mut field = row()
        .key("chat.find.field")
        .role("searchbox")
        .label(tr("chat.find_in"))
        .focusable(true)
        .size(Size::Fixed(field_w), Size::Fixed(24.0))
        .padding(Edges::xy(6.0, 0.0))
        .border(
            if bar.focused {
                t().primary
            } else {
                over(t().border, page)
            },
            1.0,
        )
        .radius(6.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.chat_find_focus());
    field = if displayed.text.is_empty() {
        field.child(
            El::text(tr("chat.find_in"), FS_SMALL, muted())
                .size(Size::Fixed(140.0), Size::Fixed(16.0)),
        )
    } else {
        field.child(
            El::text(query_shown, FS_SMALL, t().foreground)
                .size(Size::Fixed(field_w - 12.0), Size::Fixed(16.0)),
        )
    };
    if !truncated && let Some(preedit) = &displayed.preedit {
        let before = displayed.text.get(..preedit.start).unwrap_or("");
        let marked = displayed.text.get(preedit.clone()).unwrap_or("");
        let left = text_width_px(before, FS_SMALL, false);
        let width = text_width_px(marked, FS_SMALL, false);
        field = field.child(
            row()
                .size(Size::Fixed(width.max(2.0)), Size::Fixed(1.0))
                .fill(t().primary)
                .absolute(6.0 + left.round(), 18.0),
        );
    }
    if bar.focused
        && let Some(caret_x) = caret_x
    {
        field = field.child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(16.0))
                .fill(t().foreground)
                .absolute(6.0 + caret_x, 4.0),
        );
    }
    let summary = fit_text(&bar.summary, FS_TINY, SUMMARY_W, false);
    Some(
        row()
            .key("chat.find")
            .role("search")
            .label(tr("chat.find_title"))
            .size(Size::Fixed(width), Size::Fixed(FIND_H))
            .absolute(x, 8.0)
            .layer(2)
            .fill(over(t().popover, page))
            .border(over(t().border, page), 1.0)
            .radius(8.0)
            .padding(Edges::xy(6.0, 0.0))
            .gap(4.0)
            .align(Align::Center)
            .child(field)
            .child(
                El::text(summary, FS_TINY, muted()).size(Size::Fixed(SUMMARY_W), Size::Fixed(16.0)),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ArrowUp,
                    "chat.find.prev",
                    &tr("chat.find_prev"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.chat_find_step(false)),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ArrowDown,
                    "chat.find.next",
                    &tr("chat.find_next"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.chat_find_step(true)),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::Close,
                    "chat.find.close",
                    &tr("chat.find_close"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.close_chat_find()),
            ),
    )
}
