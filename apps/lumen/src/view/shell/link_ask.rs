//! "Ask each time" link dialog: where a web link clicked in a terminal, chat or Markdown opens
//! (Settings > Browser > Link routing).

use lumen_state::LinkAsk;

use crate::state::State;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::shell::dialog_kit::{
    PAD, button, footer, frame, panel_height, stacked, title_block,
};
use crate::view::text::fit_text;
use crate::view::theme::FS_SMALL;

/// The dialog and its scrim.
pub(in crate::view) fn overlay(state: &State, ask: &LinkAsk, width: f32, height: f32) -> El {
    let w = crate::view::widgets::frame::DialogWidth::Form.fit(width);
    let inner = w - 2.0 * PAD;
    let title = tr("terminal_browser.link.ask_title");
    let url = fit_text(&ask.url, FS_SMALL, inner, false);
    let (title_el, title_h) = title_block(&title, &url, inner);
    let remember_label = if ask.remember {
        format!("✓ {}", tr("terminal_browser.link.ask_remember"))
    } else {
        tr("terminal_browser.link.ask_remember")
    };
    let (mut remember, remember_h) = footer(
        vec![button(
            state,
            "link.ask.remember",
            &remember_label,
            ask.remember,
            true,
            |s: &mut State| s.browser_link_ask_toggle_remember(),
        )],
        inner,
    );
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "link.ask.cancel",
                &tr("terminal_browser.link.ask_cancel"),
                false,
                true,
                |s: &mut State| {
                    s.browser_link_ask_cancel();
                },
            ),
            button(
                state,
                "link.ask.system",
                &tr("terminal_browser.link.ask_in_system"),
                false,
                true,
                |s: &mut State| s.browser_link_ask_choose(false),
            ),
            button(
                state,
                "link.ask.lumen",
                &tr("terminal_browser.link.ask_in_lumen"),
                true,
                true,
                |s: &mut State| s.browser_link_ask_choose(true),
            ),
        ],
        inner,
    );
    // A choice above the answers, not part of the footer.
    remember.key = None;
    let heights = [title_h, remember_h, buttons_h];
    frame(
        "link.ask.scrim",
        &title,
        stacked("link.ask", vec![title_el, remember, buttons]),
        (w, panel_height(&heights)),
        (width, height),
        |s: &mut State| {
            s.browser_link_ask_cancel();
        },
    )
}
