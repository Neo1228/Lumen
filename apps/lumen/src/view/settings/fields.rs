//! Text fields and small status widgets of the Settings page. A field is painted by the app (the
//! state owns its text); pressing it focuses it, and `State::settings_field_key` edits it.

use crate::state::SettingsField;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::DESC_LINE_H_PX;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_SMALL, control_border, dim, fg_text, muted, select_fill};

/// Height of a field in a settings row (`h-8`).
pub(in crate::view) const FIELD_H: f32 = 32.0;

/// Key of `field`; `State::settings_focus_key_changed` matches on its `settings.field.<slug>` tail.
pub(in crate::view) fn field_key(key_prefix: &str, field: SettingsField) -> String {
    format!("{key_prefix}settings.field.{}", field.slug())
}

/// A single-line input `width` wide.
pub(in crate::view) fn text_field(
    state: &State,
    key_prefix: &str,
    field: SettingsField,
    placeholder: &str,
    width: f32,
) -> El {
    let focused = state.settings_ui().focus() == Some(field);
    let key = field_key(key_prefix, field);
    let placeholder = tr(placeholder).to_string();
    let Some(inner) = state.settings_ui().field(field) else {
        return row().size(Size::Fixed(width), Size::Fixed(FIELD_H));
    };
    let committed = inner.text().to_owned();
    let caret = inner.caret().min(committed.len());
    let look = FieldLook {
        font: FS_BODY,
        color: if inner.is_empty() { dim() } else { fg_text() },
        placeholder_color: dim(),
        height: 18.0,
    };
    let body = single_line_body(
        state,
        &key,
        inner,
        focused,
        &placeholder,
        (width - 22.0).max(24.0),
        look,
        None,
    );
    row()
        .key(key)
        .role("text")
        .label(placeholder)
        .focusable(true)
        .access(
            lumen_framework::AccessInfo::default()
                .with_value(committed)
                .with_selection(caret, caret),
        )
        .size(Size::Fixed(width), Size::Fixed(FIELD_H))
        .fill(select_fill())
        .border(if focused { t().ring } else { control_border() }, 1.0)
        .radius(8.0)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(1.0)
        .on_press(move |s: &mut State| s.settings_focus_field(field))
        .child(body)
}

/// A short status word in a list row (`active`, `untrusted`), `width` px wide.
pub(in crate::view) fn status_word(text: &str, color: Color, width: f32) -> El {
    El::text(tr(text).to_string(), FS_SMALL, color)
        .size(Size::Fixed(width), Size::Fixed(DESC_LINE_H_PX))
}

/// A row-height muted line of text (used for empty lists and read-only notes).
pub(in crate::view) fn muted_line(text: String, budget: f32) -> El {
    // Wraps instead of cutting: a note or an error is read whole. It sits on the card's own
    // inset, in line with the row titles above it.
    let lines = wrap_to_width(&text, FS_SMALL, budget.max(80.0), false);
    let height = lines.len().max(1) as f32 * DESC_LINE_H_PX + 20.0;
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .justify(Justify::Center);
    for line in lines {
        block = block.child(
            El::text(line, FS_SMALL, muted()).size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
        );
    }
    block
}

/// Height of a button in a settings row (`size="sm"`).
pub(in crate::view) const BUTTON_H: f32 = 32.0;

/// An outline button of a settings row (`variant="outline"`): `border-input` on the field fill,
/// `rounded-md`, `px-3`, a 13px medium label; hover swaps the fill to the accent and the
/// border to the ring colour.
pub(in crate::view) fn outline_button(state: &State, label: &str, key: &str, width: f32) -> El {
    let hovered = crate::view::widgets::is_hovered(state, key);
    let shown = fit_text(label, 14.0, (width - 12.0).max(8.0), true);
    let label_w = text_width_px(&shown, 14.0, true) + 1.0;
    row()
        .button(key, label)
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .fill(if hovered { t().accent } else { select_fill() })
        .border(if hovered { t().ring } else { control_border() }, 1.0)
        .radius(8.0)
        .center()
        .child(
            El::text(
                shown,
                14.0,
                if hovered {
                    t().accent_foreground
                } else {
                    fg_text()
                },
            )
            .medium()
            .size(Size::Fixed(label_w), Size::Fixed(20.0)),
        )
}

/// A button in a settings row: `settings.<id>` under the pane's key prefix, width fitted to its
/// translated label.
pub(in crate::view) fn action_button(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let shown = tr(label);
    let width = (text_width_px(&shown, 14.0, true) + 32.0).ceil().max(56.0);
    outline_button(state, &shown, &format!("{key_prefix}settings.{id}"), width).on_press(on_press)
}

/// [`action_button`] with its own accessible name (several rows share one label, such as Remove).
pub(in crate::view) fn named_button(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    name: String,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    action_button(state, key_prefix, id, label, on_press).label(name)
}

/// A button for a destructive action: it reads "Press again to confirm" in the warning colour
/// once armed, and does the work on the second press.
pub(in crate::view) fn danger_button(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    armed: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let shown = tr(if armed {
        "settings.press_again_to_confirm"
    } else {
        label
    });
    let width = (text_width_px(&shown, FS_BODY, true) + 26.0)
        .ceil()
        .max(48.0);
    let key = format!("{key_prefix}settings.{id}");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let color = if armed || hovered {
        t().destructive
    } else {
        muted()
    };
    let tint = t().destructive;
    row()
        .button(key, shown.clone().to_string())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .border(
            if armed || hovered {
                tint
            } else {
                control_border()
            },
            1.0,
        )
        .fill(if armed {
            Color::rgba(tint.r, tint.g, tint.b, 40)
        } else if hovered {
            Color::rgba(tint.r, tint.g, tint.b, 24)
        } else {
            Color::TRANSPARENT
        })
        .radius(8.0)
        .center()
        .on_press(on_press)
        .child(
            El::text(shown.clone().to_string(), FS_BODY, color)
                .medium()
                .size(
                    Size::Fixed(text_width_px(&shown, FS_BODY, true) + 1.0),
                    Size::Fixed(18.0),
                ),
        )
}
