//! The shared single-line text field widget: paints a [`TextField`] with its caret, selection and
//! IME preedit scrolled into the visible width, and reports its text geometry so pointer presses
//! place the caret with the same text measure.

use crate::view::theme::RADIUS_XS;
use lumen_core::textfield::{Lines, TextField};

use lumen_framework::{Direction, Position};

use crate::state::{FieldBox, field_display, line_scroll};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{dim, fg_text};
use crate::view::theme::LINE_H_BODY;

/// Look of one single-line field.
#[derive(Clone, Copy)]
pub(in crate::view) struct FieldLook {
    pub font: f32,
    pub color: Color,
    pub placeholder_color: Color,
    pub height: f32,
}

impl FieldLook {
    /// A `font`-sized body line (dialog inputs use 14px).
    pub(in crate::view) fn sized(font: f32, color: Color) -> Self {
        Self {
            font,
            color,
            placeholder_color: dim(),
            height: lumen_framework::scale::line_height(font),
        }
    }

    pub(in crate::view) fn small() -> Self {
        Self {
            font: crate::view::theme::FS_SMALL,
            color: fg_text(),
            placeholder_color: dim(),
            height: LINE_H_BODY,
        }
    }
}

fn measure(text: &str, font: f32) -> f32 {
    text_width_px(text, font, false)
}

/// Body of a single-line field `width` wide whose text origin is `(origin_x, origin_y)`.
/// Reports its [`FieldBox`] for pointer and IME mapping.
#[expect(
    clippy::too_many_arguments,
    reason = "a single-line field needs state, key, look, width and origin"
)]
pub(in crate::view) fn single_line_body(
    state: &State,
    key: &str,
    field: &TextField,
    focused: bool,
    placeholder: &str,
    width: f32,
    look: FieldLook,
    origin: Option<(f32, f32)>,
) -> El {
    single_line_body_eased(
        state,
        key,
        field,
        focused,
        placeholder,
        width,
        look,
        origin,
        None,
    )
}

/// [`single_line_body`] with a caret `Flash` that replaces the platform blink (the tab-entry
/// caret is an 850 ms step-end).
#[expect(
    clippy::too_many_arguments,
    reason = "a single-line field needs state, key, look, width, origin and the caret flash"
)]
pub(in crate::view) fn single_line_body_eased(
    state: &State,
    key: &str,
    field: &TextField,
    focused: bool,
    placeholder: &str,
    width: f32,
    look: FieldLook,
    origin: Option<(f32, f32)>,
    caret_flash: Option<lumen_framework::Flash>,
) -> El {
    if let Some((x, y)) = origin {
        state.report_field_box(
            key,
            FieldBox {
                x,
                y,
                w: width.max(8.0),
                h: look.height,
                font: look.font,
            },
        );
    }
    let width = width.max(8.0);
    let display = field_display(field, true);
    let scroll = line_scroll(&display.text, display.caret, width, look.font, focused);
    let mut body = row()
        .size(Size::Fixed(width), Size::Fixed(look.height))
        .clip()
        .gap(0.0)
        .align(Align::Center);
    if display.text.is_empty() {
        if focused {
            body = body.child(caret(key, look.height, caret_flash));
        }
        let hint = fit_text(placeholder, look.font, width - 4.0, false);
        let hint_w = measure(&hint, look.font) + 1.0;
        return body.child(
            El::text(hint, look.font, look.placeholder_color)
                .size(Size::Fixed(hint_w), Size::Fixed(look.height)),
        );
    }
    let selected_range = display
        .selection
        .as_ref()
        .filter(|selection| selection.start < selection.end)
        .cloned();
    if let Some(selection) = &selected_range {
        let before = display.text.get(..selection.start).unwrap_or("");
        let selected = display.text.get(selection.clone()).unwrap_or("");
        let left = measure(before, look.font) - scroll;
        let sel_w = measure(selected, look.font).max(2.0);
        body = body.child(
            row()
                .size(Size::Fixed(sel_w), Size::Fixed(look.height))
                .fill(crate::view::composer::selection_fill())
                .absolute(left, 0.0),
        );
    }
    let text_w = measure(&display.text, look.font) + 2.0;
    if let Some(selection) = selected_range {
        let before = display.text.get(..selection.start).unwrap_or("");
        let selected = display.text.get(selection.clone()).unwrap_or("");
        let after = display.text.get(selection.end..).unwrap_or("");
        let mut line = row()
            .size(Size::Fixed(text_w), Size::Fixed(look.height))
            .absolute(-scroll, 0.0)
            .align(Align::Center);
        if !before.is_empty() {
            line = line.child(El::text(before.to_owned(), look.font, look.color).size(
                Size::Fixed(measure(before, look.font)),
                Size::Fixed(look.height),
            ));
        }
        if !selected.is_empty() {
            line = line.child(
                El::text(
                    selected.to_owned(),
                    look.font,
                    crate::view::composer::selection_ink(),
                )
                .size(
                    Size::Fixed(measure(selected, look.font) + 1.0),
                    Size::Fixed(look.height),
                ),
            );
        }
        if !after.is_empty() {
            line = line.child(El::text(after.to_owned(), look.font, look.color).size(
                Size::Fixed(measure(after, look.font)),
                Size::Fixed(look.height),
            ));
        }
        body = body.child(line);
    } else {
        body = body.child(
            El::text(display.text.clone(), look.font, look.color)
                .size(Size::Fixed(text_w), Size::Fixed(look.height))
                .absolute(-scroll, 0.0),
        );
    }
    if let Some(preedit) = &display.preedit
        && preedit.start < preedit.end
    {
        let left = measure(display.text.get(..preedit.start).unwrap_or(""), look.font) - scroll;
        let pre_w = measure(display.text.get(preedit.clone()).unwrap_or(""), look.font);
        body = body.child(
            row()
                .size(Size::Fixed(pre_w.max(1.0)), Size::Fixed(1.0))
                .fill(fg_text())
                .absolute(left, look.height - 2.0),
        );
    }
    if focused {
        let caret_x = measure(display.text.get(..display.caret).unwrap_or(""), look.font) - scroll;
        // Snapped to the half-pixel grid so the 1.5px bar stays crisp.
        let caret_x = (caret_x * 2.0).round() / 2.0;
        body = body.child(caret(key, look.height, caret_flash).absolute(caret_x, 0.0));
    }
    body
}

fn caret(key: &str, height: f32, caret_flash: Option<lumen_framework::Flash>) -> El {
    let base = row()
        .size(Size::Fixed(1.5), Size::Fixed((height - 2.0).max(10.0)))
        .fill(fg_text())
        .radius(RADIUS_XS);
    match caret_flash {
        Some(flash) => base.key(format!("{key}.caret")).flash(flash),
        None => base.blink(),
    }
}

/// The shared field drawn for a query that is not a [`TextField`] itself (the pickers and the
/// sidebar filter keep their own buffer): the caret touches the text and precedes the placeholder.
pub(in crate::view) fn query_line(
    state: &State,
    query: &str,
    preedit: &str,
    placeholder: &str,
    width: f32,
    look: FieldLook,
) -> El {
    let mut field = TextField::with_text(Lines::Single, query);
    field.set_preedit(preedit);
    // No origin is passed, so no pointer geometry is reported for this copy.
    single_line_body(
        state,
        "query.line",
        &field,
        true,
        placeholder,
        width,
        look,
        None,
    )
}

/// Find the laid-out rectangle `(x, y, w, h)` of the element keyed `key` inside `root`, in
/// `root`'s coordinates. Handles the fixed/grow columns and rows the dialog and settings views
/// build (padding, borders, gaps, absolute placement and cross-axis centering).
pub(in crate::view) fn key_rect(root: &El, key: &str) -> Option<(f32, f32, f32, f32)> {
    key_rects(root, &[key]).into_iter().next().flatten()
}

/// Lay out `root` once and collect the rectangles of every key in `keys` in the same pass.
pub(in crate::view) fn key_rects(root: &El, keys: &[&str]) -> Vec<Option<(f32, f32, f32, f32)>> {
    let mut found = vec![None; keys.len()];
    if keys.is_empty() {
        return found;
    }
    let w = match root.style.width {
        Size::Fixed(w) => w,
        Size::Percent(p) => p,
        _ => 0.0,
    };
    let h = match root.style.height {
        Size::Fixed(h) => h,
        _ => 0.0,
    };
    let mut remaining = keys.len();
    walk_rects(root, keys, &mut found, &mut remaining, (0.0, 0.0, w, h));
    found
}

fn fixed_size(size: Size, parent: f32, fill: f32) -> Option<f32> {
    match size {
        Size::Fixed(v) => Some(v),
        Size::Percent(p) => Some(parent * p),
        Size::Grow(_) => Some(fill),
        Size::Auto => None,
    }
}

type KeyRect = (f32, f32, f32, f32);

/// Whether every requested key was found; stops descending once none is left.
fn walk_rects(
    el: &El,
    keys: &[&str],
    found: &mut [Option<KeyRect>],
    pending: &mut usize,
    (x, y, w, h): KeyRect,
) -> bool {
    if let Some(key) = el.key.as_deref() {
        for (slot, wanted) in found.iter_mut().zip(keys) {
            if slot.is_none() && *wanted == key {
                *slot = Some((x, y, w, h));
                *pending -= 1;
                if *pending == 0 {
                    return true;
                }
            }
        }
    }
    let pad = el.style.padding;
    let bw = if el.style.border.is_some() {
        el.style.border_width
    } else {
        0.0
    };
    let cx = x + bw + pad.left;
    let cy = y + bw + pad.top;
    let cw = (w - 2.0 * bw - pad.left - pad.right).max(0.0);
    let ch = (h - 2.0 * bw - pad.top - pad.bottom).max(0.0);
    let gap = el.style.gap;
    match el.style.direction {
        Direction::Column => {
            // Fixed heights first; Grow children share what is left.
            let fixed: f32 = el
                .children
                .iter()
                .filter(|c| !matches!(c.style.position, Position::Absolute { .. }))
                .filter_map(|c| match c.style.height {
                    Size::Fixed(v) => Some(v),
                    _ => None,
                })
                .sum();
            let in_flow = el
                .children
                .iter()
                .filter(|c| !matches!(c.style.position, Position::Absolute { .. }))
                .count();
            let gaps = gap * in_flow.saturating_sub(1) as f32;
            let grow_weight: f32 = el
                .children
                .iter()
                .filter(|c| !matches!(c.style.position, Position::Absolute { .. }))
                .map(|c| match c.style.height {
                    Size::Grow(weight) => weight,
                    _ => 0.0,
                })
                .sum();
            let remaining = (ch - fixed - gaps).max(0.0);
            let mut cursor = cy;
            for child in &el.children {
                let (px, py) = match child.style.position {
                    Position::Absolute { x: ax, y: ay } | Position::Backdrop { x: ax, y: ay } => {
                        (cx + ax, cy + ay)
                    }
                    _ => (cx, cursor),
                };
                let cwid = fixed_size(child.style.width, cw, cw).unwrap_or(cw).min(cw);
                let chgt = match child.style.height {
                    Size::Fixed(v) => v,
                    Size::Percent(p) => ch * p,
                    Size::Grow(weight) if grow_weight > 0.0 => remaining * weight / grow_weight,
                    _ => 0.0,
                };
                let x_off = match el.style.align {
                    Align::Center => (cw - cwid) * 0.5,
                    Align::End => cw - cwid,
                    Align::Start => 0.0,
                };
                if walk_rects(child, keys, found, pending, (px + x_off, py, cwid, chgt)) {
                    return true;
                }
                if !matches!(child.style.position, Position::Absolute { .. }) {
                    cursor += chgt + gap;
                }
            }
        }
        Direction::Row => {
            let fixed: f32 = el
                .children
                .iter()
                .filter(|c| treats_in_flow(c))
                .filter_map(|c| match c.style.width {
                    Size::Fixed(v) => Some(v),
                    _ => None,
                })
                .sum();
            let in_flow = el.children.iter().filter(|c| treats_in_flow(c)).count();
            let gaps = gap * in_flow.saturating_sub(1) as f32;
            let grow_weight: f32 = el
                .children
                .iter()
                .filter(|c| treats_in_flow(c))
                .map(|c| match c.style.width {
                    Size::Grow(weight) => weight,
                    _ => 0.0,
                })
                .sum();
            let remaining = (cw - fixed - gaps).max(0.0);
            let mut cursor = cx;
            for child in &el.children {
                let (px, py) = match child.style.position {
                    Position::Absolute { x: ax, y: ay } | Position::Backdrop { x: ax, y: ay } => {
                        (cx + ax, cy + ay)
                    }
                    _ => (cursor, cy),
                };
                let cwid = match child.style.width {
                    Size::Fixed(v) => v,
                    Size::Percent(p) => cw * p,
                    Size::Grow(weight) if grow_weight > 0.0 => remaining * weight / grow_weight,
                    _ => remaining,
                }
                .min(cw);
                let chgt = fixed_size(child.style.height, ch, ch).unwrap_or(ch).min(ch);
                let y_off = match el.style.align {
                    Align::Center => (ch - chgt) * 0.5,
                    Align::End => ch - chgt,
                    Align::Start => 0.0,
                };
                if walk_rects(child, keys, found, pending, (px, py + y_off, cwid, chgt)) {
                    return true;
                }
                if treats_in_flow(child) {
                    cursor += cwid + gap;
                }
            }
        }
    }
    false
}

fn treats_in_flow(child: &El) -> bool {
    !matches!(child.style.position, Position::Absolute { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_rects_matches_single_key_geometry() {
        let root = row()
            .key("root")
            .size(Size::Fixed(120.0), Size::Fixed(50.0))
            .padding(Edges::xy(4.0, 2.0))
            .gap(3.0)
            .child(
                row()
                    .key("first")
                    .size(Size::Fixed(30.0), Size::Fixed(10.0)),
            )
            .child(
                col()
                    .key("middle")
                    .size(Size::Grow(1.0), Size::Fixed(20.0))
                    .padding(Edges::xy(2.0, 1.0))
                    .child(
                        row()
                            .key("nested")
                            .size(Size::Fixed(18.0), Size::Fixed(8.0)),
                    ),
            );
        let keys = ["first", "nested", "missing"];
        let found = key_rects(&root, &keys);
        assert_eq!(found[0], key_rect(&root, "first"));
        assert_eq!(found[1], key_rect(&root, "nested"));
        assert_eq!(found[2], None);
        assert!(found[0].is_some() && found[1].is_some());
    }
}
