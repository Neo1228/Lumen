//! Pieces shared by this owner's centred dialogs: scrim and frame, title, labelled field, error
//! line and buttons. Every dialog stacks fixed-height blocks, so a caller adds the heights it asks
//! for and passes the total to [`frame`].

use crate::state::State;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_MD, FS_TINY};
use crate::view::theme::{
    FS_SMALL, RADIUS_MD, SCRIM_ALPHA, edges, fg_text, muted, over, red, wash,
};
use crate::view::widgets::{
    dialog_surface, drop_shadow, fixed_label_medium, is_hovered, modal_overlay, scrim,
};

/// `p-6` of the dialog surface.
pub(in crate::view) const PAD: f32 = 24.0;
/// `gap-4` between blocks.
pub(in crate::view) const GAP: f32 = 16.0;
/// Height of a field block: 16px label, 2px gap, 30px input.
pub(in crate::view) const FIELD_BLOCK_H: f32 = 48.0;
/// Button height (`h-8`).
pub(in crate::view) const BUTTON_H: f32 = 32.0;

/// Rows `text` takes when wrapped to `width`, between 1 and `max`.
pub(in crate::view) fn lines(text: &str, size: f32, width: f32, max: usize) -> usize {
    wrap_to_width(text, size, width, false).len().clamp(1, max)
}

/// Total height of a panel whose blocks have the heights `blocks`.
pub(in crate::view) fn panel_height(blocks: &[f32]) -> f32 {
    2.0 * PAD + blocks.iter().sum::<f32>() + GAP * blocks.len().saturating_sub(1) as f32 + 2.0
}

/// Pre-broken lines, so no line starts with the space it was broken at. Text past `rows` lines
/// ends the last one with an ellipsis.
fn wrapped(text: &str, size: f32, color: Color, width: f32, line_h: f32, rows: usize) -> El {
    let mut lines = wrap_to_width(text, size, width, false);
    if lines.len() > rows {
        let rest = lines.split_off(rows.saturating_sub(1)).join(" ");
        lines.push(fit_text(&rest, size, width, false));
    }
    let mut block = col().size(Size::Fixed(width), Size::Fixed(line_h * rows as f32));
    for line in lines {
        block =
            block.child(El::text(line, size, color).size(Size::Fixed(width), Size::Fixed(line_h)));
    }
    block
}

/// The dialog surface with its padding and block gap.
pub(in crate::view) fn surface(key: &str) -> El {
    dialog_surface(key).padding(Edges::all(PAD)).gap(GAP)
}

/// Title (`text-sm`, semibold) and description (`text-xs`, muted, up to three lines).
pub(in crate::view) fn title_block(title: &str, description: &str, inner: f32) -> (El, f32) {
    let shown = fit_text(title, 14.0, inner, true);
    let rows = if description.is_empty() {
        0
    } else {
        lines(description, FS_SMALL, inner, 3)
    };
    let mut block = col().gap(4.0).child(
        El::text(shown, FS_MD, fg_text())
            .semibold()
            .size(Size::Fixed(inner), Size::Fixed(20.0)),
    );
    let mut height = 20.0;
    if rows > 0 {
        // One line of 12px text shapes to 17px (ceil(12 * 1.35)).
        let line_h = (FS_SMALL * 1.35).ceil();
        block = block.child(wrapped(description, FS_SMALL, muted(), inner, line_h, rows));
        height += 4.0 + line_h * rows as f32;
    }
    (block.size(Size::Fixed(inner), Size::Fixed(height)), height)
}

/// A labelled single-line input: 11px muted label above a 30px bordered field.
#[allow(
    clippy::too_many_arguments,
    reason = "key, label, value, hint and the width"
)]
pub(in crate::view) fn field(
    state: &State,
    key: &'static str,
    label: &str,
    value: &str,
    placeholder: &str,
    inner: f32,
    on_input: impl Fn(&mut State, &str) + 'static,
    on_submit: impl Fn(&mut State) + 'static,
) -> El {
    let focused = state.tb_focused(key);
    let fill = t().background;
    let input = El::text_input(key, value.to_owned(), FS_SMALL, fg_text())
        .placeholder(placeholder.to_owned())
        .label(label.to_owned())
        .fill(fill)
        .border(over(if focused { t().ring } else { t().border }, fill), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .on_input(move |s: &mut State, text: &str| on_input(s, text))
        .on_submit(move |s: &mut State, _: &str| on_submit(s))
        .size(Size::Fixed(inner), Size::Fixed(30.0));
    col()
        .gap(2.0)
        .size(Size::Fixed(inner), Size::Fixed(FIELD_BLOCK_H))
        .child(
            El::text(label.to_owned(), FS_TINY, muted())
                .size(Size::Fixed(inner), Size::Fixed(16.0)),
        )
        .child(input)
}

/// Error text in the destructive colour, wrapped to up to three lines.
pub(in crate::view) fn error_block(message: &str, inner: f32) -> (El, f32) {
    let rows = lines(message, 11.0, inner, 3);
    let height = 16.0 * rows as f32;
    (wrapped(message, 11.0, red(), inner, 16.0, rows), height)
}

/// A `size="sm"` button: primary (filled) or outline.
pub(in crate::view) fn button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && enabled;
    let colors = if primary {
        let fill = if hovered {
            over(wash(t().primary, 230), t().background)
        } else {
            t().primary
        };
        (fill, t().primary_foreground, Color::TRANSPARENT)
    } else {
        let fill = if hovered {
            t().accent
        } else {
            over(wash(t().input, 77), t().background)
        };
        (fill, fg_text(), over(t().border, fill))
    };
    sized_button(key, label, colors, enabled, press)
}

/// A `size="sm"` button that destroys something: filled in the destructive colour.
pub(in crate::view) fn danger_button(
    state: &State,
    key: &str,
    label: &str,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let fill = if is_hovered(state, key) {
        over(wash(t().destructive, 230), t().background)
    } else {
        t().destructive
    };
    let colors = (fill, t().destructive_foreground, Color::TRANSPARENT);
    sized_button(key, label, colors, true, press)
}

fn sized_button(
    key: &str,
    label: &str,
    (fill, text, border): (Color, Color, Color),
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let width = (text_width_px(label, FS_SMALL, true) + 26.0).ceil();
    let alpha = if enabled { 255 } else { 128 };
    let faded = |c: Color| wash(c, (u16::from(c.a) * alpha / 255) as u8);
    let mut button = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .radius(RADIUS_MD)
        .fill(faded(fill))
        .border(faded(border), 1.0)
        .center()
        .child(fixed_label_medium(label, FS_SMALL, faded(text), 16.0));
    if enabled {
        button = button.on_press(press);
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}

/// Right-aligned button row.
pub(in crate::view) fn footer(buttons: Vec<El>, inner: f32) -> (El, f32) {
    let mut line = row()
        .size(Size::Fixed(inner), Size::Fixed(BUTTON_H))
        .gap(8.0)
        .justify(Justify::End)
        .align(Align::Center);
    for button in buttons {
        line = line.child(button);
    }
    (line, BUTTON_H)
}

/// The centred panel over a scrim; pressing the scrim runs `close`.
pub(in crate::view) fn frame(
    scrim_key: &str,
    label: &str,
    panel: El,
    (panel_w, panel_h): (f32, f32),
    (width, height): (f32, f32),
    close: impl Fn(&mut State) + 'static,
) -> El {
    frame_role(
        scrim_key,
        "dialog",
        label,
        panel,
        (panel_w, panel_h),
        (width, height),
        close,
    )
}

/// Like [`frame`] but with an explicit overlay role: dialogs are `dialog`, the quick-commands
/// menu is `menu` (its rows are `menuitem`s).
#[allow(
    clippy::too_many_arguments,
    reason = "scrim, role, label, panel, size, window and close callback"
)]
pub(in crate::view) fn frame_role(
    scrim_key: &str,
    role: &str,
    label: &str,
    panel: El,
    (panel_w, panel_h): (f32, f32),
    (width, height): (f32, f32),
    close: impl Fn(&mut State) + 'static,
) -> El {
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let scrim_el = scrim(
        scrim_key,
        &tr("common.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        close,
    );
    let panel = panel
        .role(role)
        .label(label.to_owned())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top);
    let mut overlay = modal_overlay(width, height, scrim_el, panel);
    let shadow = drop_shadow(left, top, panel_w, panel_h, 10.0, 12.0, 32.0, (0.55, 0.20));
    let at = overlay.children.len().saturating_sub(1);
    for (offset, layer) in shadow.into_iter().enumerate() {
        overlay.children.insert(at + offset, layer);
    }
    overlay
}

/// Like [`frame_role`] with the menu surface shadow (`MENU_SURFACE_CLASS`: light
/// `0 1px 2px rgba(0,0,0,.04), 0 8px 24px rgba(0,0,0,.08)`; dark `0 12px 32px rgba(0,0,0,.45)`)
/// and the 12px menu radius.
pub(in crate::view) fn menu_frame(
    scrim_key: &str,
    label: &str,
    panel: El,
    (panel_w, panel_h): (f32, f32),
    (width, height): (f32, f32),
    close: impl Fn(&mut State) + 'static,
) -> El {
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let scrim_el = scrim(
        scrim_key,
        &tr("common.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        close,
    );
    let panel = panel
        .role("menu")
        .label(label.to_owned())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top);
    let mut overlay = modal_overlay(width, height, scrim_el, panel);
    let stacks: [(f32, f32, f32, f32); 2] = if t().dark {
        [(12.0, 32.0, 0.45, 0.45), (0.0, 0.0, 0.0, 0.0)]
    } else {
        [(8.0, 24.0, 0.08, 0.08), (1.0, 2.0, 0.04, 0.04)]
    };
    let mut layers = Vec::new();
    for (dy, blur, dark_alpha, light_alpha) in stacks {
        if dark_alpha <= 0.0 && light_alpha <= 0.0 {
            continue;
        }
        layers.extend(drop_shadow(
            left,
            top,
            panel_w,
            panel_h,
            12.0,
            dy,
            blur,
            (dark_alpha, light_alpha),
        ));
    }
    let at = overlay.children.len().saturating_sub(1);
    for (offset, layer) in layers.into_iter().enumerate() {
        overlay.children.insert(at + offset, layer);
    }
    overlay
}

/// Dialog body helper: the panel with its blocks added.
pub(in crate::view) fn stacked(key: &str, blocks: Vec<El>) -> El {
    let mut panel = surface(key);
    for block in blocks {
        panel = panel.child(block);
    }
    panel
}
