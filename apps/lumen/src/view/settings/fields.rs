//! Text fields and small status widgets of the Settings page. A field is painted by the app (the
//! state owns its text); pressing it focuses it, and `State::settings_field_key` edits it.

use crate::state::SettingsField;
use crate::theme_tokens::HAIRLINE;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_FS_PX, DESC_LINE_H_PX};
use crate::view::settings::rows::page_content_w;
use crate::view::text::text_width_px;
use crate::view::theme::{
    CONTROL_LARGE, Elevation, FS_EMPHASIS, FS_SMALL, ICON_MD, ICON_XL, RADIUS_MD, SPACE_LG,
    control_border, dim, fg_text, muted, reading_height, reading_line, wash,
};
use unicode_segmentation::UnicodeSegmentation;

/// Fill of a settings control: a faint wash in dark, none in light.
pub(in crate::view) fn control_fill() -> Color {
    if t().dark {
        let input = t().wash;
        wash(input, (f32::from(input.a) * 0.3).round() as u8)
    } else {
        Color::TRANSPARENT
    }
}

/// Height of a field in a settings row.
pub(in crate::view) const FIELD_H: f32 = CONTROL_LARGE;
/// Text size of a field.
pub(in crate::view) const FIELD_FS: f32 = FS_EMPHASIS;
/// Horizontal padding of a field, inside its 1px border.
pub(in crate::view) const FIELD_PAD_X: f32 = SPACE_LG;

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

/// A single-line input of a given height and text size.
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
const SEARCH_ICON_W: f32 = ICON_XL;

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
    let placeholder = tr(placeholder);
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
        .shadow(Elevation::Card.shadow())
        .padding(Edges::xy(FIELD_PAD_X, 0.0))
        .align(Align::Center)
        .gap(HAIRLINE)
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
        crate::view::widgets::input_frame(el, width, height, RADIUS_MD)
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
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let pane = crate::state::i18n::referenced_pane(message)?;
    let label = crate::state::i18n::open_pane_label(pane);
    let width = 16.0 + text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    let spec = ButtonSpec::new(key, &label)
        .variant(ButtonVariant::Outline)
        .height(height)
        .width(width)
        .font(FS_SMALL);
    let button = Button::new(spec)
        .on_press(move |s: &mut State| s.show_settings_pane(pane))
        .build(state);
    Some((button, width))
}

/// A short status word in a list row (`active`, `untrusted`), `width` px wide.
/// The room a status word needs in the current language.
pub(in crate::view) fn status_word_width(text: &str) -> f32 {
    text_width_px(&tr(text), DESC_FS_PX, false) + 2.0
}

pub(in crate::view) fn status_word(text: &str, color: Color, width: f32) -> El {
    let width = width.max(status_word_width(text));
    El::text(tr(text), DESC_FS_PX, color).size(Size::Fixed(width), Size::Fixed(DESC_LINE_H_PX))
}

/// `text`, or its longest prefix plus an ellipsis that fits `max_width` as shaped. Unlike
/// `fit_text`, which adds up cluster widths, a long unbroken name leaves no gap before the end.
pub(in crate::view) fn fill_text(text: &str, size: f32, max_width: f32) -> String {
    if text_width_px(text, size, false) <= max_width {
        return text.to_owned();
    }
    let ends: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(index, _)| index)
        .collect();
    let cut = |end: usize| format!("{}…", &text[..end]);
    let fitting = ends.partition_point(|&end| text_width_px(&cut(end), size, false) <= max_width);
    fitting
        .checked_sub(1)
        .map_or_else(String::new, |index| cut(ends[index]))
}

/// A row-height muted line of text (used for empty lists and read-only notes).
pub(in crate::view) fn muted_line(text: String, budget: f32) -> El {
    // Wraps instead of cutting: a note or an error is read whole. It sits on the card's own
    // inset, in line with the row titles above it.
    let lines = crate::view::text::wrap_help(&text, DESC_FS_PX, budget.max(80.0));
    let height = reading_height(DESC_FS_PX, lines.len()) + 20.0;
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .justify(Justify::Center);
    let line_h = reading_line(DESC_FS_PX, lines.len());
    for line in lines {
        block = block
            .child(El::text(line, DESC_FS_PX, muted()).size(Size::Grow(1.0), Size::Fixed(line_h)));
    }
    block
}

/// Height of a button in a settings row.
pub(in crate::view) const BUTTON_H: f32 = CONTROL_LARGE;

/// An outline button of a settings row: the input border on the field fill, 12px sides, a 13px
/// medium label; hover swaps the fill to the accent and the border to the ring colour.
pub(in crate::view) fn outline_button(state: &State, label: &str, key: &str, width: f32) -> El {
    use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Md32)
        .height(BUTTON_H)
        .width(width)
        .font(FS_EMPHASIS)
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
        .font(FS_EMPHASIS)
        .radius(RADIUS_MD);
    Button::new(spec).on_press(on_press).build(state)
}

/// A button in a settings row: `settings.<id>` under the pane's key prefix, width fitted to its
/// translated label.
/// Width [`action_button`] gives a translated label at the current pane width.
pub(in crate::view) fn action_button_width(label: &str) -> f32 {
    let shown = tr(label);
    let natural = (text_width_px(&shown, FS_EMPHASIS, true) + 32.0)
        .ceil()
        .max(56.0);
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
    let natural = (text_width_px(&shown, FS_EMPHASIS, true) + 32.0)
        .ceil()
        .max(56.0);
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

/// A settings button for a destructive action: the shared confirm button under the pane's key
/// prefix.
pub(in crate::view) fn destructive_action(
    state: &State,
    key_prefix: &str,
    id: &str,
    label: &str,
    armed: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    crate::view::widgets::controls::ConfirmButton {
        key: &format!("{key_prefix}settings.{id}"),
        label: &tr(label),
        confirm: &tr("settings.press_again_to_confirm"),
        armed,
        height: BUTTON_H,
    }
    .build(state, on_press)
}
