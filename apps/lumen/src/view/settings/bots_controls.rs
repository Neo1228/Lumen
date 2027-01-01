//! Small controls shared by the Bots pane's pages: a button that greys out when its action
//! would do nothing, and the translated "who" label of an item or room.

use crate::view::prelude::*;
use crate::view::settings::fields::BUTTON_H;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::page_content_w;
use crate::view::text::text_width_px;
use crate::view::theme::RADIUS_MD;
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::theme::{FS_EMPHASIS};

/// An outline button like `action_button` that is dimmed and ignores presses while `enabled` is
/// false. `name` is its accessible name when several rows share one label.
pub(super) fn gated_button(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    name: Option<String>,
    enabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let shown = tr(label);
    let natural = (text_width_px(&shown, FS_EMPHASIS, true) + 32.0).ceil().max(56.0);
    let width = natural.min(page_content_w().max(56.0));
    let key = format!("{key_prefix}settings.{id}");
    let spec = ButtonSpec::new(&key, &shown)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Md32)
        .height(BUTTON_H)
        .width(width)
        .font(FS_EMPHASIS)
        .radius(RADIUS_MD)
        .shadow_xs()
        .enabled(enabled);
    let button = Button::new(spec);
    let button = if enabled {
        button.on_press(on_press)
    } else {
        button
    };
    let el = button.build(state);
    match name {
        Some(name) => el.label(name),
        None => el,
    }
}

/// `you` and the empty owner read as words; a bot name stays as typed.
pub(super) fn who_label(who: &str) -> String {
    match who {
        "" => tr("settings_a.bots_ui.nobody"),
        "you" => tr("settings_a.bots_ui.you"),
        other => other.to_owned(),
    }
}
