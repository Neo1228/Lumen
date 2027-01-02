//! The one size scale of the interface: type, spacing, radius, icons, control heights and
//! line length, in logical px. Rules and sources: `docs/design/scale.md`.

// ---- Type: six sizes, one line box each, on the 4 px grid ----------------------------------

/// Short metadata, badges and keycaps. Hangul is drawn at [`FS_SMALL`] or more.
pub const FS_CAPTION: f32 = 11.0;
/// Help text, labels and secondary rows.
pub const FS_SMALL: f32 = 12.0;
/// Interface and reading text.
pub const FS_BODY: f32 = 13.0;
/// Emphasis and small titles.
pub const FS_EMPHASIS: f32 = 14.0;
/// Page and dialog titles.
pub const FS_TITLE: f32 = 18.0;
/// Display figures and empty-state headlines.
pub const FS_DISPLAY: f32 = 24.0;

/// Line box of [`FS_CAPTION`] and [`FS_SMALL`].
pub const LINE_H_SMALL: f32 = 16.0;
/// Line box of [`FS_BODY`] and [`FS_EMPHASIS`].
pub const LINE_H_BODY: f32 = 20.0;
/// Line of 12 px text that wraps: 1.5, inside the 1.45 to 1.6 of reading text. 16 (1.33) is for a
/// single line and 20 (1.67) is too loose. An even number of lines stays on the 4 px grid.
pub const LINE_H_READING: f32 = 18.0;
/// Line box of [`FS_TITLE`].
pub const LINE_H_TITLE: f32 = 24.0;
/// Line box of [`FS_DISPLAY`].
pub const LINE_H_DISPLAY: f32 = 32.0;

/// The size `content` is drawn at: Hangul is not set below [`FS_SMALL`], since its syllable
/// blocks stop being legible at 11 px (Windows type ramp: 12 px regular at least).
#[must_use]
pub fn drawn_size(content: &str, size: f32) -> f32 {
    let hangul = |c: char| matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}');
    if (FS_CAPTION..FS_SMALL).contains(&size) && content.chars().any(hangul) {
        FS_SMALL
    } else {
        size
    }
}

/// Code text: its size and the row it is set on.
pub const FS_CODE: f32 = 12.0;
/// Row of a code line.
pub const LINE_H_CODE: f32 = 16.0;

/// Line of a paragraph of `lines` lines drawn at `size`: wrapped 12 px text needs more air than a
/// label, the other sizes are inside the reading range on their own line.
#[must_use]
pub fn reading_line(size: f32, lines: usize) -> f32 {
    if lines > 1 && (size - FS_SMALL).abs() < f32::EPSILON {
        LINE_H_READING
    } else {
        line_height(size)
    }
}

/// Height of that paragraph; an empty one keeps one line.
#[must_use]
pub fn reading_height(size: f32, lines: usize) -> f32 {
    lines.max(1) as f32 * reading_line(size, lines)
}

/// Line box of text drawn at `size`. Sizes outside the scale (terminal, editor font, zoomed
/// previews) keep a proportional box.
#[must_use]
pub fn line_height(size: f32) -> f32 {
    const STEPS: [(f32, f32); 6] = [
        (FS_CAPTION, LINE_H_SMALL),
        (FS_SMALL, LINE_H_SMALL),
        (FS_BODY, LINE_H_BODY),
        (FS_EMPHASIS, LINE_H_BODY),
        (FS_TITLE, LINE_H_TITLE),
        (FS_DISPLAY, LINE_H_DISPLAY),
    ];
    STEPS
        .iter()
        .find(|(step, _)| (step - size).abs() < f32::EPSILON)
        .map_or_else(
            || {
                (size * crate::style::TEXT_LINE_HEIGHT_RATIO)
                    .ceil()
                    .max(1.0)
            },
            |(_, line)| *line,
        )
}

// ---- Spacing: a 4 px base, with 2 px for gaps inside a group -------------------------------

/// Hairline gap inside a group.
pub const SPACE_2XS: f32 = 2.0;
/// Tight gap.
pub const SPACE_XS: f32 = 4.0;
/// Gap between an icon and its label.
pub const SPACE_SM: f32 = 6.0;
/// Default gap and control side padding.
pub const SPACE_MD: f32 = 8.0;
/// Card padding and gap between controls and their labels.
pub const SPACE_LG: f32 = 12.0;
/// Surface edge padding.
pub const SPACE_XL: f32 = 16.0;
/// Dialog and section padding.
pub const SPACE_2XL: f32 = 20.0;
/// Gap between groups.
pub const SPACE_3XL: f32 = 24.0;
/// Gap between page sections.
pub const SPACE_4XL: f32 = 32.0;
/// A border's own width, as an inset.
pub const HAIRLINE: f32 = 1.0;

// ---- Radius: four steps; a nested corner is its parent minus the gap -----------------------

/// Chips, keycaps and corners nested in a control or a menu.
pub const RADIUS_XS: f32 = 4.0;
/// Controls.
pub const RADIUS_SM: f32 = 6.0;
/// Cards, rows and menus.
pub const RADIUS_MD: f32 = 8.0;
/// Popovers, dialogs and sheets.
pub const RADIUS_LG: f32 = 12.0;
/// Fully round ends.
pub const RADIUS_PILL: f32 = 999.0;
/// Square corners.
pub const RADIUS_NONE: f32 = 0.0;

/// Radius of a corner nested `gap` inside a corner of radius `outer`.
#[must_use]
pub fn nested_radius(outer: f32, gap: f32) -> f32 {
    (outer - gap).max(RADIUS_XS)
}

// ---- Icons: four sizes, each beside its own text size --------------------------------------

/// Beside [`FS_CAPTION`] text.
pub const ICON_SM: f32 = 12.0;
/// Beside [`FS_SMALL`] and [`FS_BODY`] text.
pub const ICON_MD: f32 = 14.0;
/// Beside [`FS_BODY`] and [`FS_EMPHASIS`] text, and alone in an icon button.
pub const ICON_LG: f32 = 16.0;
/// Beside [`FS_TITLE`] text and in empty states.
pub const ICON_XL: f32 = 20.0;

// ---- Heights -------------------------------------------------------------------------------

/// A control drawn inside another control; its target is the outer control.
pub const CONTROL_INNER: f32 = 20.0;
/// Compact control; also the smallest pointer target (WCAG 2.2 SC 2.5.8).
pub const CONTROL_COMPACT: f32 = 24.0;
/// Regular control.
pub const CONTROL: f32 = 28.0;
/// Large control and toolbar rows.
pub const CONTROL_LARGE: f32 = 32.0;
/// Smallest pointer target.
pub const TARGET_MIN: f32 = CONTROL_COMPACT;
/// One-line row of a dense list.
pub const ROW_H: f32 = CONTROL;
/// Two-line row.
pub const ROW_DETAIL_H: f32 = 44.0;
/// A title line over its detail line. The line boxes carry the air between them, so the pair has
/// no gap of its own and sits 4 px inside a [`ROW_DETAIL_H`] row.
pub const TEXT_PAIR_H: f32 = LINE_H_BODY + LINE_H_SMALL;

// ---- Line length ---------------------------------------------------------------------------

/// Widest help text at [`FS_SMALL`]: 79 Latin or 40 Hangul characters, the limit of WCAG 1.4.8.
pub const HELP_MAX_W: f32 = 448.0;
/// Widest chat paragraph at [`FS_BODY`]: 98 Latin or 50 Hangul characters. A transcript mixes
/// prose with code and is scanned more than read, so its limit is longer than that of help text.
pub const PROSE_MAX_W: f32 = 600.0;

/// Widest line of help or dialog text drawn at `size`: as many characters as [`HELP_MAX_W`]
/// holds at [`FS_SMALL`].
#[must_use]
pub fn help_measure(size: f32) -> f32 {
    (HELP_MAX_W * size / FS_SMALL).round()
}

/// Widest line of chat text drawn at `size`: as many characters as [`PROSE_MAX_W`] holds at
/// [`FS_BODY`].
#[must_use]
pub fn prose_measure(size: f32) -> f32 {
    (PROSE_MAX_W * size / FS_BODY).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reading text stays between 1.45 and 1.6; 14 px text has the 20 px line of its label.
    #[test]
    fn wrapped_text_has_a_reading_line() {
        for size in [FS_CAPTION, FS_SMALL, FS_BODY] {
            let ratio = reading_line(size, 3) / size;
            assert!((1.45..=1.6).contains(&ratio), "{size} px: {ratio}");
        }
        assert_eq!(reading_line(FS_SMALL, 1), LINE_H_SMALL);
        assert_eq!(reading_height(FS_SMALL, 2), 36.0);
        assert_eq!(reading_height(FS_SMALL, 0), LINE_H_SMALL);
    }
}
