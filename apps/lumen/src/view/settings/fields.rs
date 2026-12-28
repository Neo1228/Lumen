//! Text fields and small status widgets of the Settings page. A field is painted by the app (the
//! state owns its text); pressing it focuses it, and `State::settings_field_key` edits it.

use crate::state::SettingsField;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_FS_PX, DESC_LINE_H_PX};
use crate::view::settings::rows::page_content_w;
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, control_border, dim, fg_text, muted, wash};
use crate::view::theme::{FS_SMALL, ICON_MD, RADIUS_MD};

/// Fill of a settings control (`dark:bg-input/30`): a faint wash in dark, none in light.
pub(in crate::view) fn control_fill() -> Color {
    if t().dark {
        let input = t().input;
        wash(input, (f32::from(input.a) * 0.3).round() as u8)
    } else {
        Color::TRANSPARENT
    }
}

/// Height of a field in a settings row (the shared input's `h-9`).
pub(in crate::view) const FIELD_H: f32 = 36.0;
/// Text size of a field (`md:text-sm`).
pub(in crate::view) const FIELD_FS: f32 = 14.0;
/// Horizontal padding of a field (`px-3`), inside its 1px border.
pub(in crate::view) const FIELD_PAD_X: f32 = 12.0;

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
    text_field_sized(
        state,
        key_prefix,
        field,
        placeholder,
        width,
        FIELD_H,
        FIELD_FS,
    )
}

/// A single-line input of a given height and text size (`h-9 text-sm` on a sub-page).
pub(in crate::view) fn text_field_sized(
    state: &State,
    key_prefix: &str,
    field: SettingsField,
    placeholder: &str,
    width: f32,
    height: f32,
    font: f32,
) -> El {
    // A field grows to show its whole hint in every language, as far as the page allows.
    let hint = text_width_px(&tr(placeholder), font, false) + 28.0;
    let width = if hint <= HINT_MAX_W.min(page_content_w() - 8.0) {
        width.max(hint)
    } else {
        width
    };
    input(
        state,
        key_prefix,
        field,
        placeholder,
        width,
        height,
        font,
        false,
    )
}

/// The widest a field grows for its placeholder alone.
const HINT_MAX_W: f32 = 420.0;

/// A search box: one surface and one focus ring around the magnifier and the text.
pub(in crate::view) fn search_field(
    state: &State,
    key_prefix: &str,
    field: SettingsField,
    placeholder: &str,
    width: f32,
    height: f32,
) -> El {
    input(
        state,
        key_prefix,
        field,
        placeholder,
        width,
        height,
        FIELD_FS,
        true,
    )
}

/// Width the magnifier and its gap take inside a search box.
const SEARCH_ICON_W: f32 = 22.0;

#[expect(
    clippy::too_many_arguments,
    reason = "one private body for two field kinds"
)]
fn input(
    state: &State,
    key_prefix: &str,
    field: SettingsField,
    placeholder: &str,
    width: f32,
    height: f32,
    font: f32,
    search: bool,
) -> El {
    let focused = state.settings_ui().focus() == Some(field);
    let key = field_key(key_prefix, field);
    let placeholder = tr(placeholder).to_string();
    let Some(inner) = state.settings_ui().field(field) else {
        return row().size(Size::Fixed(width), Size::Fixed(height));
    };
    // Keys are drawn as dots until the person asks to see them.
    let masked = (field == SettingsField::AccountKeys && !state.settings_ui().keys_revealed())
        .then(|| {
            let mut dots = inner.clone();
            dots.set_text(&"•".repeat(inner.text().chars().count()));
            dots
        });
    let inner = masked.as_ref().unwrap_or(inner);
    let committed = inner.text().to_owned();
    let caret = inner.caret().min(committed.len());
    let look = FieldLook {
        font,
        color: if inner.is_empty() { dim() } else { fg_text() },
        placeholder_color: dim(),
        height: 20.0,
    };
    let body = single_line_body(
        state,
        &key,
        inner,
        focused,
        &placeholder,
        (width - 2.0 - 2.0 * FIELD_PAD_X - if search { SEARCH_ICON_W } else { 0.0 }).max(24.0),
        look,
        None,
    );
    let el = row()
        .key(key)
        .role("text")
        .label(placeholder)
        .focusable(true)
        .access(
            lumen_framework::AccessInfo::default()
                .with_value(committed)
                .with_selection(caret, caret),
        )
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(control_fill())
        .border(if focused { t().ring } else { control_border() }, 1.0)
        .radius(RADIUS_MD)
        .shadow(lumen_framework::Shadow::xs())
        .padding(Edges::xy(FIELD_PAD_X, 0.0))
        .align(Align::Center)
        .gap(1.0)
        .on_press(move |s: &mut State| s.settings_focus_field(field));
    let el = if search {
        el.child(
            row()
                .size(Size::Fixed(SEARCH_ICON_W - 1.0), Size::Fixed(ICON_MD))
                .child(El::icon(
                    crate::icons::svg(crate::icons::AppIcon::Search),
                    ICON_MD,
                    dim(),
                )),
        )
    } else {
        el
    };
    let el = el.child(body);
    if focused {
        crate::view::widgets::input_frame(el, width, height, 8.0)
    } else {
        el
    }
}

/// A `height`-tall button that opens the pane `message` names as `Settings > Pane`, with its
/// width; `None` when the message names none.
pub(in crate::view) fn open_pane_button(
    state: &State,
    key: &str,
    message: &str,
    height: f32,
) -> Option<(El, f32)> {
    let pane = crate::state::i18n::referenced_pane(message)?;
    let label = crate::state::i18n::open_pane_label(pane);
    let fill = if crate::view::widgets::is_hovered(state, key) {
        t().accent
    } else {
        t().background
    };
    let label_w = text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    let width = 16.0 + label_w;
    let button = crate::view::widgets::press::Pressable::new(key.to_owned(), label.clone())
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(height))
                .border(control_border(), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(label, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(label_w), Size::Fixed(16.0)),
                ),
            move |s: &mut State| s.show_settings_pane(pane),
        );
    Some((button, width))
}

/// A short status word in a list row (`active`, `untrusted`), `width` px wide.
/// The room a status word needs in the current language.
pub(in crate::view) fn status_word_width(text: &str) -> f32 {
    text_width_px(&tr(text), DESC_FS_PX, false) + 2.0
}

pub(in crate::view) fn status_word(text: &str, color: Color, width: f32) -> El {
    let width = width.max(status_word_width(text));
    El::text(tr(text).to_string(), DESC_FS_PX, color)
        .size(Size::Fixed(width), Size::Fixed(DESC_LINE_H_PX))
}

/// A row-height muted line of text (used for empty lists and read-only notes).
pub(in crate::view) fn muted_line(text: String, budget: f32) -> El {
    // Wraps instead of cutting: a note or an error is read whole. It sits on the card's own
    // inset, in line with the row titles above it.
    let lines = wrap_to_width(&text, DESC_FS_PX, budget.max(80.0), false);
    let height = lines.len().max(1) as f32 * DESC_LINE_H_PX + 20.0;
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .justify(Justify::Center);
    for line in lines {
        block = block.child(
            El::text(line, DESC_FS_PX, muted()).size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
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
    use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Md32)
        .height(BUTTON_H)
        .width(width)
        .font(14.0)
        .radius(RADIUS_MD)
        .shadow_xs();
    Button::new(spec).build(state)
}

/// The committing button of a settings form: [`action_button`] filled with the primary colour.
pub(in crate::view) fn primary_action_button(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
    let shown = tr(label);
    let key = format!("{key_prefix}settings.{id}");
    let spec = ButtonSpec::new(&key, &shown)
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::Md32)
        .height(BUTTON_H)
        .width(action_button_width(label))
        .font(14.0)
        .radius(RADIUS_MD);
    Button::new(spec).on_press(on_press).build(state)
}

/// A button in a settings row: `settings.<id>` under the pane's key prefix, width fitted to its
/// translated label.
/// Width [`action_button`] gives a translated label at the current pane width.
pub(in crate::view) fn action_button_width(label: &str) -> f32 {
    let shown = tr(label);
    let natural = (text_width_px(&shown, 14.0, true) + 32.0).ceil().max(56.0);
    natural.min(page_content_w().max(56.0))
}

pub(in crate::view) fn action_button(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let shown = tr(label);
    let natural = (text_width_px(&shown, 14.0, true) + 32.0).ceil().max(56.0);
    // A pane narrower than the button caps it; `outline_button` ellipsizes the label to fit.
    let width = natural.min(page_content_w().max(56.0));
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

/// A settings button the administrator has turned off: drawn and announced as disabled.
pub(in crate::view) fn locked_button(state: &State, key: &str, label: &str) -> El {
    crate::view::widgets::controls::footer_button(
        state,
        key,
        &tr(label),
        crate::view::widgets::controls::ButtonVariant::Outline,
        false,
        |_| {},
    )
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
    use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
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
    let tint = t().destructive;
    let spec = ButtonSpec::new(&key, &shown)
        .variant(ButtonVariant::DangerOutline)
        .size(ButtonSize::Md32)
        .height(BUTTON_H)
        .width(width)
        .font(FS_BODY)
        .radius(RADIUS_MD)
        .ink(if armed || hovered { tint } else { muted() })
        .fill(if armed {
            wash(tint, 40)
        } else if hovered {
            wash(tint, 24)
        } else {
            Color::TRANSPARENT
        })
        .border(if armed || hovered {
            tint
        } else {
            control_border()
        });
    Button::new(spec).on_press(on_press).build(state)
}
