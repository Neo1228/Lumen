//! Chat find bar (Cmd+F): floats at the top right of the transcript, over it, with the query
//! field, active/total count, previous/next and close.

use crate::icons::AppIcon;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{Elevation, ICON_MD, RADIUS_MD};
use crate::view::theme::{FS_SMALL, FS_CAPTION, muted, over, wash};
use crate::view::widgets::enter::{self, Side};
use crate::view::widgets::{elevate, is_hovered};
use lumen_framework::{AccessInfo, Live};
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};

const FIND_W: f32 = 340.0;
const FIND_H: f32 = CONTROL_LARGE;
const BTN: f32 = 24.0;

fn find_button(
    state: &State,
    icon: AppIcon,
    key: &str,
    label: &str,
    disabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{IconButtonSpec, icon_button};
    let spec = IconButtonSpec::new(key, label, crate::icons::svg(icon))
        .size(BTN)
        .icon_size(ICON_MD)
        .enabled(!disabled)
        .rest_ink(muted())
        .disabled_ink(wash(muted(), 110))
        .ink(t().text)
        .fill(if !disabled && is_hovered(state, key) {
            crate::view::widgets::ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        });
    icon_button(state, spec, press)
}

/// The open chat find bar positioned in the transcript row of a pane `pane_w` wide.
pub(in crate::view) fn chat_find_bar(state: &State, pane_w: f32) -> Option<El> {
    let bar = state.chat_find_bar()?;
    let width = FIND_W.min((pane_w - 32.0).max(200.0));
    let x = (pane_w - width - 16.0).max(8.0);
    let page = t().surface;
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
        let natural = text_width_px(&status, FS_CAPTION, false).ceil() + 1.0 + 8.0;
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
        .size(Size::Fixed(field_w), Size::Fixed(CONTROL_COMPACT))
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
            .size(Size::Fixed(field_w), Size::Fixed(LINE_H_SMALL)),
        );
    } else {
        field = field.child(
            El::text(displayed.text.clone(), FS_SMALL, t().text)
                .size(
                    Size::Fixed((total_px + 2.0).max(field_w)),
                    Size::Fixed(LINE_H_SMALL),
                )
                .absolute(-scroll, 4.0),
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
                .fill(t().accent)
                .absolute(left.round(), 18.0),
        );
    }
    if bar.focused {
        field = field.child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(LINE_H_SMALL))
                .fill(t().text)
                .absolute((caret_px - scroll).round(), 4.0),
        );
    }
    let divider = || {
        row()
            .size(Size::Fixed(5.0), Size::Fixed(LINE_H_SMALL))
            .center()
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(LINE_H_SMALL))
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
        .fill(over(wash(t().surface_raised, 242), page))
        .border(over(t().border, page), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .on_press(|s: &mut State| s.chat_find_focus())
        .child(field);
    if status_w > 0.0 {
        let shown = fit_text(&status, FS_CAPTION, (status_w - 8.0).max(8.0), false);
        panel = panel.child(
            row()
                .key("chat.find.status")
                .role("status")
                .label(status.clone())
                .access(AccessInfo::default().with_live(Live::Polite))
                .size(Size::Fixed(status_w), Size::Fixed(LINE_H_SMALL))
                .padding(Edges::xy(SPACE_XS, 0.0))
                .align(Align::Center)
                .child(El::text(shown, FS_CAPTION, muted()).size(
                    Size::Fixed((text_width_px(&status, FS_CAPTION, false) + 1.0).min(status_w - 8.0)),
                    Size::Fixed(LINE_H_SMALL),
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
        .layer(2)
        .enter(enter::panel("chat.find.bar", Side::Bottom));
    for layer in elevate(Elevation::Popover, 0.0, 0.0, width, FIND_H, RADIUS_MD) {
        outer = outer.child(layer);
    }
    Some(outer.child(panel))
}
