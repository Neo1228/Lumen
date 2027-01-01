//! The reply footer of an approval or plan card: a hairline, a one-line field ("Or tell the agent
//! what to do instead…") and the answers, the default last. With words typed only the decline
//! stays, relabelled "Deny and send", beside a Cancel + Esc.
//!
//! Geometry: quiet cards inset 30px left, 8px right and 6px above and below, 24px field line and
//! buttons, gap 8 / 4 / 6; full cards inset 16px at the sides and 8px above and below, 32px field
//! line and buttons, gap 8 / 4 / 8. The answers wrap into right-aligned rows when the field's 192px
//! minimum and the group do not fit one line.

use crate::icons::{self, AppIcon};
use crate::theme_tokens::{SPACE_MD, SPACE_SM};
use crate::view::prelude::*;
use crate::view::text::text_width_px_weight;
use crate::view::theme::{FS_CAPTION, ICON_SM, RADIUS_XS};
use crate::view::theme::{FS_BODY, accent, accent_ink, dim, edges, fg_body, fg_text, wash};
use crate::view::widgets::is_hovered;
use lumen_framework::FontWeight;
use lumen_state::APPROVAL_REPLY_KEY;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_INNER};

/// Minimum width of the field: less than this shows too few words of a reply.
const FIELD_MIN_W: f32 = 192.0;
/// Width of the Enter keycap: a 12px glyph, 6px sides and the 1px borders.
const HINT_W: f32 = 26.0;

/// How one answer reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// The default: filled with the primary colour.
    Primary,
    /// The footer's quiet Deny: text only.
    Ghost,
    /// Any other answer: a wash (quiet) or a bordered face (full).
    Plain,
    /// An answer that cannot be given yet: faded, whatever it would look like.
    Blocked,
}

/// Measurements of one footer variant.
#[derive(Clone, Copy)]
struct Metrics {
    pad_l: f32,
    pad_r: f32,
    pad_y: f32,
    field_h: f32,
    button_h: f32,
    gap_x: f32,
    gap_y: f32,
    gap_buttons: f32,
}

impl Metrics {
    fn of(quiet: bool) -> Self {
        if quiet {
            Self {
                pad_l: 30.0,
                pad_r: 8.0,
                pad_y: 6.0,
                field_h: 24.0,
                button_h: 24.0,
                gap_x: 8.0,
                gap_y: 4.0,
                gap_buttons: 6.0,
            }
        } else {
            Self {
                pad_l: 16.0,
                pad_r: 16.0,
                pad_y: 8.0,
                field_h: 32.0,
                button_h: 32.0,
                gap_x: 8.0,
                gap_y: 4.0,
                gap_buttons: 8.0,
            }
        }
    }
}

/// One answer button with its width.
pub(super) struct Answer {
    pub el: El,
    pub w: f32,
}

impl Answer {
    pub(super) fn on_press(mut self, handler: impl Fn(&mut State) + 'static) -> Self {
        self.el = self.el.on_press(handler);
        self
    }

    /// [`Self::on_press`] while `enabled`; otherwise the button reads as disabled.
    pub(super) fn press_if(
        mut self,
        enabled: bool,
        handler: impl Fn(&mut State) + 'static,
    ) -> Self {
        self.el = crate::view::widgets::press::gate(self.el, enabled, handler);
        self
    }
}

fn label_size(quiet: bool) -> f32 {
    if quiet { 12.0 } else { FS_BODY }
}

fn label_weight(quiet: bool) -> FontWeight {
    if quiet {
        FontWeight::Medium
    } else {
        FontWeight::SemiBold
    }
}

/// An answer of the footer: 24px high with a 12px medium label (quiet) or 32px high with a 14px
/// semibold label (full), the default optionally with the Enter keycap.
pub(super) fn answer(
    state: &State,
    key: String,
    label: &str,
    look: Look,
    quiet: bool,
    hint: bool,
) -> Answer {
    answer_keyed(state, key, label, look, quiet, hint, "")
}

/// [`answer`] that also names the shortcut pressing it (`""` for none).
pub(super) fn answer_keyed(
    state: &State,
    key: String,
    label: &str,
    look: Look,
    quiet: bool,
    hint: bool,
    chord: &str,
) -> Answer {
    answer_drawn(state, key, (label, label), look, quiet, hint, chord)
}

/// An answer that says `name` to assistive technology and draws the shorter `shown`.
pub(super) fn answer_shortened(
    state: &State,
    key: String,
    (name, shown): (&str, &str),
    look: Look,
    quiet: bool,
) -> Answer {
    answer_drawn(state, key, (name, shown), look, quiet, false, "")
}

fn answer_drawn(
    state: &State,
    key: String,
    (name, label): (&str, &str),
    look: Look,
    quiet: bool,
    hint: bool,
    chord: &str,
) -> Answer {
    let m = Metrics::of(quiet);
    let hovered = is_hovered(state, &key);
    let size = label_size(quiet);
    let label_w = text_width_px_weight(label, size, label_weight(quiet)).ceil() + 1.0;
    let pad = if quiet { 10.0 } else { 16.0 };
    // The label, then 10px to the keycap.
    let chord_w = if chord.is_empty() {
        0.0
    } else {
        text_width_px_weight(chord, FS_CAPTION, FontWeight::Medium).ceil() + 1.0
    };
    let inner_w = label_w
        + if hint { 10.0 + HINT_W } else { 0.0 }
        + if chord.is_empty() {
            0.0
        } else {
            10.0 + chord_w
        };
    let w = (inner_w + 2.0 * pad).ceil();
    let base = t().text_body;
    let fill = match look {
        Look::Primary => {
            if hovered {
                crate::theme_tokens::mix(accent(), t().surface_raised, 90.0)
            } else {
                accent()
            }
        }
        Look::Ghost => {
            if hovered {
                t().selected
            } else {
                Color::TRANSPARENT
            }
        }
        Look::Plain if quiet => wash(base, if hovered { 26 } else { 13 }),
        Look::Plain => {
            if hovered {
                t().selected
            } else {
                t().surface
            }
        }
        Look::Blocked => wash(base, 13),
    };
    let ink = match look {
        Look::Primary => accent_ink(),
        Look::Ghost if hovered => t().text,
        Look::Ghost => dim(),
        Look::Plain if quiet => fg_body(),
        Look::Plain if hovered => t().text,
        Look::Plain => fg_text(),
        Look::Blocked => wash(base, 110),
    };
    let mut button = crate::view::widgets::press::Pressable::new(key, name)
        .frame(row())
        .size(Size::Fixed(w), Size::Fixed(m.button_h))
        .fill(fill)
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .gap(SPACE_MD)
        .child(El::text(label, size, ink).weight(label_weight(quiet)).size(
            Size::Fixed(label_w),
            Size::Fixed(if quiet { 16.0 } else { 20.0 }),
        ));
    if look == Look::Plain && !quiet {
        button = button.border(t().border, 1.0);
    }
    if hint {
        button = button.child(enter_keycap(ink));
    }
    if !chord.is_empty() {
        // The faint ink of the quiet answers has no room to be faded further.
        let chord_ink = if look == Look::Primary {
            wash(ink, 178)
        } else {
            ink
        };
        button = button.child(
            El::text(chord, FS_CAPTION, chord_ink)
                .weight(FontWeight::Medium)
                .size(Size::Fixed(chord_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    Answer { el: button, w }
}

/// The Enter keycap: a rounded chip with a faint white border and a 12px return glyph.
fn enter_keycap(ink: Color) -> El {
    row()
        .size(Size::Fixed(HINT_W), Size::Fixed(LINE_H_SMALL))
        .radius(RADIUS_XS)
        .border(crate::view::brand::white(51), 1.0)
        .center()
        .child(El::icon(
            icons::svg(AppIcon::CornerDownLeft),
            ICON_SM,
            wash(ink, 204),
        ))
}

/// The Cancel button of a footer with words typed: `Cancel` and a faint `Esc`.
pub(super) fn cancel_note(
    state: &State,
    id: u64,
    quiet: bool,
    cancel: &str,
    esc: &str,
    label: &str,
) -> Answer {
    let m = Metrics::of(quiet);
    let key = format!("approval.reply.cancel.{id}");
    let hovered = is_hovered(state, &key);
    let size = label_size(quiet);
    let cancel_w = text_width_px_weight(cancel, size, label_weight(quiet)).ceil() + 1.0;
    let esc_w = text_width_px_weight(esc, FS_CAPTION, FontWeight::Medium).ceil() + 1.0;
    let pad = if quiet { 8.0 } else { 12.0 };
    let w = (cancel_w + 6.0 + esc_w + 2.0 * pad).ceil();
    let ink = if hovered {
        t().text
    } else {
        crate::view::theme::muted()
    };
    let el = crate::view::widgets::press::Pressable::new(key, label)
        .rest(if hovered {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(w), Size::Fixed(m.button_h))
                .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                .center()
                .gap(SPACE_SM)
                .child(
                    El::text(cancel, size, ink)
                        .weight(label_weight(quiet))
                        .size(
                            Size::Fixed(cancel_w),
                            Size::Fixed(if quiet { 16.0 } else { 20.0 }),
                        ),
                )
                .child(
                    El::text(esc, FS_CAPTION, ink)
                        .medium()
                        .size(Size::Fixed(esc_w), Size::Fixed(LINE_H_SMALL)),
                ),
            move |s: &mut State| s.clear_approval_reply(id),
        );
    Answer { el, w }
}

/// Rows the answers fill when each row may be `avail` wide.
fn pack(widths: &[f32], avail: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0_f32;
    for (index, w) in widths.iter().enumerate() {
        let fits = rows.last().is_some() && used + gap + w <= avail + 0.01;
        if fits {
            used += gap + w;
            if let Some(last) = rows.last_mut() {
                last.push(index);
            }
        } else {
            used = *w;
            rows.push(vec![index]);
        }
    }
    rows
}

/// Where the field and the answers sit for a footer whose content is `avail` wide.
struct Plan {
    same_line: bool,
    rows: Vec<Vec<usize>>,
}

fn plan(m: &Metrics, widths: &[f32], avail: f32) -> Plan {
    let total: f32 =
        widths.iter().sum::<f32>() + m.gap_buttons * widths.len().saturating_sub(1) as f32;
    let same_line = FIELD_MIN_W + m.gap_x + total <= avail;
    let rows = if same_line {
        vec![(0..widths.len()).collect()]
    } else {
        pack(widths, avail, m.gap_buttons)
    };
    Plan { same_line, rows }
}

fn body_h(m: &Metrics, plan: &Plan) -> f32 {
    let n = plan.rows.len() as f32;
    let group = if n == 0.0 {
        0.0
    } else {
        n * m.button_h + (n - 1.0) * m.gap_buttons
    };
    if plan.same_line {
        m.field_h.max(group)
    } else {
        m.field_h + if n == 0.0 { 0.0 } else { m.gap_y + group }
    }
}

/// Height of the footer (its hairline included) for a card `inner_w` wide holding answers of the
/// given widths.
pub(super) fn footer_height(quiet: bool, inner_w: f32, widths: &[f32]) -> f32 {
    let m = Metrics::of(quiet);
    let avail = (inner_w - m.pad_l - m.pad_r).max(40.0);
    let plan = plan(&m, widths, avail);
    1.0 + 2.0 * m.pad_y + body_h(&m, &plan)
}

/// The footer: hairline, reply field, answers.
pub(super) fn reply_footer(
    state: &State,
    id: u64,
    quiet: bool,
    inner_w: f32,
    placeholder: &str,
    answers: Vec<Answer>,
) -> El {
    let m = Metrics::of(quiet);
    let avail = (inner_w - m.pad_l - m.pad_r).max(40.0);
    let widths: Vec<f32> = answers.iter().map(|a| a.w).collect();
    let plan = plan(&m, &widths, avail);
    let height = 1.0 + 2.0 * m.pad_y + body_h(&m, &plan);
    let value = state.approval_reply(id);
    let group_w: f32 =
        widths.iter().sum::<f32>() + m.gap_buttons * widths.len().saturating_sub(1) as f32;
    let field_w = if plan.same_line {
        avail - m.gap_x - group_w
    } else {
        avail
    };
    let placeholder =
        crate::view::text::fit_text(placeholder, FS_BODY, (field_w - 14.0).max(40.0), false);
    let placeholder = placeholder.as_str();
    let line_pad = (m.field_h - 20.0) / 2.0;
    let field = El::text_input(APPROVAL_REPLY_KEY, value, FS_BODY, fg_text())
        .placeholder(placeholder)
        .label(placeholder)
        .fill(Color::TRANSPARENT)
        .border(Color::TRANSPARENT, 0.0)
        .padding(edges(0.0, 0.0, 0.0, 0.0))
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
        .on_input(move |s: &mut State, text: &str| s.set_approval_reply(id, text))
        .on_submit(move |s: &mut State, _text: &str| s.send_approval_reply(id));
    let field_row = row()
        .size(Size::Grow(1.0), Size::Fixed(m.field_h))
        .padding(edges(0.0, line_pad, 0.0, line_pad))
        .align(Align::Center)
        .child(field);
    let mut slots: Vec<Option<El>> = answers.into_iter().map(|a| Some(a.el)).collect();
    let mut group = |indices: &[usize]| -> El {
        let mut line = row()
            .size(Size::Grow(1.0), Size::Fixed(m.button_h))
            .gap(m.gap_buttons)
            .justify(Justify::End);
        for index in indices {
            if let Some(el) = slots.get_mut(*index).and_then(Option::take) {
                line = line.child(el);
            }
        }
        line
    };
    let hairline = row()
        .size(Size::Grow(1.0), Size::Fixed(1.0))
        .fill(t().border);
    let body = if plan.same_line {
        let first = plan.rows.first().cloned().unwrap_or_default();
        let group_w: f32 = first.iter().map(|i| widths[*i]).sum::<f32>()
            + m.gap_buttons * first.len().saturating_sub(1) as f32;
        let buttons = group(&first).size(Size::Fixed(group_w), Size::Fixed(m.button_h));
        row()
            .size(Size::Grow(1.0), Size::Fixed(body_h(&m, &plan)))
            .gap(m.gap_x)
            .align(Align::Center)
            .child(field_row)
            .child(buttons)
    } else {
        let mut stack = col()
            .size(Size::Grow(1.0), Size::Fixed(body_h(&m, &plan)))
            .gap(m.gap_y)
            .child(field_row);
        let mut lines = col().size(
            Size::Grow(1.0),
            Size::Fixed(
                plan.rows.len() as f32 * m.button_h
                    + plan.rows.len().saturating_sub(1) as f32 * m.gap_buttons,
            ),
        );
        lines = lines.gap(m.gap_buttons);
        for indices in &plan.rows {
            lines = lines.child(group(indices));
        }
        if !plan.rows.is_empty() {
            stack = stack.child(lines);
        }
        stack
    };
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .child(hairline)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(height - 1.0))
                .padding(edges(m.pad_l, m.pad_y, m.pad_r, m.pad_y))
                .child(body),
        )
}
