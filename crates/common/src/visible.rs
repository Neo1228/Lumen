//! Making invisible and direction-changing characters visible wherever a person decides on text:
//! commands, paths, tool arguments, diffs and approval requests.
//!
//! A right-to-left override, a zero-width space or a control character can make a command read as
//! something other than what runs. Each such character is shown as `‹U+202E›`. Only what is shown
//! changes: what is run, opened or copied keeps the original characters.
//!
//! Characters that ordinary writing needs stay as they are: the joiners inside emoji sequences and
//! in Arabic and Indic words, emoji and ideographic variation selectors, and flag tag sequences.

use std::borrow::Cow;
use std::fmt::Write as _;

/// How strictly to read the text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// Commands, paths, arguments and source lines: every direction mark is shown.
    Code,
    /// Sentences: the direction marks right-to-left writing uses are left alone.
    Prose,
}

/// `text` with every hidden character shown, for commands, paths, tool arguments and diffs.
/// Line feeds, tabs and the carriage return of a CRLF line end are layout and stay.
#[must_use]
pub fn reveal(text: &str) -> Cow<'_, str> {
    render(text, Reading::Code)
}

/// [`reveal`] for sentences: in text that holds right-to-left letters, direction marks, embeddings
/// and isolates stay. Overrides and the other hidden characters are still shown.
#[must_use]
pub fn reveal_prose(text: &str) -> Cow<'_, str> {
    render(text, Reading::Prose)
}

/// `text` from a server or an agent as one line of at most `max` characters: line ends and runs of
/// white space become one space, and every hidden character is shown.
#[must_use]
pub fn foreign_line(text: &str, max: usize) -> String {
    let kept = crate::text::ellipsize_chars(text.trim_start(), max.saturating_mul(4));
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::text::ellipsize_chars(&reveal(&line), max)
}

/// Whether [`reveal`] would change `text`.
#[must_use]
pub fn has_hidden(text: &str) -> bool {
    matches!(reveal(text), Cow::Owned(_))
}

/// The characters `from..to` of `shown`, with each `‹U+…›` that stands for a character of
/// `source` turned back into that character, for copying what was selected on screen. A range
/// that cuts a mark takes the whole character. A mark `source` itself spells out stays.
#[must_use]
pub fn restored_slice(shown: &str, from: usize, to: usize, source: &str) -> String {
    let chars: Vec<char> = shown.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len().min(to) {
        let (ch, len) = mark_at(&chars[at..], source).unwrap_or((chars[at], 1));
        if at + len > from {
            out.push(ch);
        }
        at += len;
    }
    out
}

/// The character the mark at the start of `chars` stands for, and the mark's length.
fn mark_at(chars: &[char], source: &str) -> Option<(char, usize)> {
    if !chars.starts_with(&['‹', 'U', '+']) {
        return None;
    }
    let end = chars.iter().take(10).position(|&ch| ch == '›')?;
    let digits: String = chars[3..end].iter().collect();
    let hidden = char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?;
    let mark: String = chars[..=end].iter().collect();
    (source.contains(hidden) && !source.contains(&mark)).then_some((hidden, end + 1))
}

/// The number of characters each character of `text` takes once [`reveal`]ed, for wrapping by
/// columns. `None` when nothing is hidden, so every character takes one.
#[must_use]
pub fn shown_widths(text: &str) -> Option<Vec<usize>> {
    if !has_hidden(text) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    Some(
        (0..chars.len())
            .map(|at| {
                if is_hidden(&chars, at, Reading::Code, false) {
                    escape_len(chars[at])
                } else {
                    1
                }
            })
            .collect(),
    )
}

fn escape_len(ch: char) -> usize {
    // `‹U+` and `›` around at least four hex digits.
    let digits = (32 - u32::from(ch).leading_zeros()).div_ceil(4).max(4);
    digits as usize + 4
}

fn render(text: &str, reading: Reading) -> Cow<'_, str> {
    if !text.chars().any(may_hide) {
        return Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let right_to_left = reading == Reading::Prose && chars.iter().copied().any(is_right_to_left);
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for (at, &ch) in chars.iter().enumerate() {
        if is_hidden(&chars, at, reading, right_to_left) {
            changed = true;
            let _ = write!(out, "‹U+{:04X}›", u32::from(ch));
        } else {
            out.push(ch);
        }
    }
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(text)
    }
}

/// The characters [`is_hidden`] has to look at.
fn may_hide(ch: char) -> bool {
    match ch {
        '\n' | '\t' => false,
        _ => {
            ch.is_control()
                || matches!(
                    u32::from(ch),
                    0x00AD
                        | 0x034F
                        | 0x061C
                        | 0x115F
                        | 0x1160
                        | 0x17B4
                        | 0x17B5
                        | 0x180B..=0x180F
                        | 0x200B..=0x200F
                        | 0x2028..=0x202E
                        | 0x2060..=0x206F
                        | 0x3164
                        | 0xFE00..=0xFE0F
                        | 0xFEFF
                        | 0xFFA0
                        | 0xFFF9..=0xFFFB
                        | 0x1D173..=0x1D17A
                        | 0xE0000..=0xE0FFF
                )
        }
    }
}

fn is_hidden(chars: &[char], at: usize, reading: Reading, right_to_left: bool) -> bool {
    let ch = chars[at];
    if !may_hide(ch) {
        return false;
    }
    let before = at.checked_sub(1).map(|i| chars[i]);
    let after = chars.get(at + 1).copied();
    match u32::from(ch) {
        // A CRLF line end; anywhere else a carriage return overwrites what came before it.
        0x000D => after.is_some_and(|next| next != '\n'),
        // Marks, embeddings and isolates.
        0x061C | 0x200E | 0x200F | 0x202A..=0x202C | 0x2066..=0x2069 => {
            !(reading == Reading::Prose && right_to_left)
        }
        // Zero-width non-joiner and joiner.
        0x200C => !joins_script(before, after),
        0x200D => !(joins_script(before, after) || joins_emoji(before, after)),
        // Variation selectors: one, on something that has variants.
        0xFE00..=0xFE0F => !before.is_some_and(|base| {
            (!base.is_ascii() && !base.is_whitespace() && !is_variation_selector(base))
                || (ch == '\u{FE0F}' && (base.is_ascii_digit() || matches!(base, '#' | '*')))
        }),
        0xE0100..=0xE01EF => !before.is_some_and(is_ideograph),
        // Tag characters spell the region of a subdivision flag after a black flag.
        0xE0020..=0xE007F => !in_flag_tags(chars, at),
        0x180B..=0x180F => !before.is_some_and(|base| ('\u{1800}'..='\u{18AF}').contains(&base)),
        _ => true,
    }
}

/// A joiner between letters of a script that shapes with it (Arabic, Syriac, Indic, Khmer), or at
/// the end of such a word.
fn joins_script(before: Option<char>, after: Option<char>) -> bool {
    let shaped = |ch: char| {
        matches!(
            u32::from(ch),
            0x0600..=0x061B
                | 0x061D..=0x08FF
                | 0x0900..=0x0DFF
                | 0x1000..=0x109F
                | 0x1780..=0x17FF
                | 0xFB50..=0xFDFF
                | 0xFE70..=0xFEFC
        )
    };
    before.is_some_and(shaped) && after.is_none_or(|next| next.is_whitespace() || shaped(next))
}

/// A joiner inside an emoji sequence such as a family or a profession.
fn joins_emoji(before: Option<char>, after: Option<char>) -> bool {
    let pictograph = |ch: char| {
        matches!(
            u32::from(ch),
            0x00A9
                | 0x00AE
                | 0x203C
                | 0x2049
                | 0x2122
                | 0x2139
                | 0x2194..=0x21AA
                | 0x2300..=0x23FF
                | 0x2600..=0x27BF
                | 0x2B00..=0x2BFF
                | 0x1F000..=0x1FAFF
        )
    };
    before.is_some_and(|ch| pictograph(ch) || ch == '\u{FE0F}') && after.is_none_or(pictograph)
}

fn is_variation_selector(ch: char) -> bool {
    matches!(u32::from(ch), 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

fn is_ideograph(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF
    )
}

fn in_flag_tags(chars: &[char], at: usize) -> bool {
    chars[..at]
        .iter()
        .rev()
        .find(|ch| !('\u{E0020}'..='\u{E007E}').contains(*ch))
        .is_some_and(|&base| base == '\u{1F3F4}')
}

fn is_right_to_left(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x0590..=0x061B
            | 0x061D..=0x08FF
            | 0xFB1D..=0xFDFF
            | 0xFE70..=0xFEFC
            | 0x10800..=0x10FFF
            | 0x1E800..=0x1EFFF
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_overrides_and_isolates_are_shown_in_commands() {
        assert_eq!(reveal("rm \u{202E}fdp.exe"), "rm ‹U+202E›fdp.exe");
        assert_eq!(
            reveal("a \u{2066}b\u{2069} \u{200F}c"),
            "a ‹U+2066›b‹U+2069› ‹U+200F›c"
        );
    }

    #[test]
    fn invisible_and_control_characters_are_shown() {
        for (raw, shown) in [
            ("cur\u{200B}l", "cur‹U+200B›l"),
            ("a\u{FEFF}b", "a‹U+FEFF›b"),
            ("a\u{00AD}b", "a‹U+00AD›b"),
            ("a\u{3164}b", "a‹U+3164›b"),
            ("a\u{2028}b", "a‹U+2028›b"),
            ("\u{1b}[2Kls", "‹U+001B›[2Kls"),
            ("rm -rf /\rls", "rm -rf /‹U+000D›ls"),
            ("a\u{0}b\u{7f}c\u{9b}", "a‹U+0000›b‹U+007F›c‹U+009B›"),
            // Tag characters and stacked selectors smuggle text nothing draws.
            ("ok\u{E0072}\u{E006D}", "ok‹U+E0072›‹U+E006D›"),
            ("ls\u{FE01}", "ls‹U+FE01›"),
            ("\u{1F600}\u{FE0F}\u{FE0F}", "\u{1F600}\u{FE0F}‹U+FE0F›"),
            // A joiner between Latin letters joins nothing.
            ("pass\u{200D}wd \u{200C}x", "pass‹U+200D›wd ‹U+200C›x"),
        ] {
            assert_eq!(reveal(raw), shown, "{raw:?}");
            assert!(has_hidden(raw));
        }
    }

    #[test]
    fn text_from_elsewhere_is_one_bounded_line() {
        assert_eq!(
            foreign_line("a\r\n\n b\u{202E}c\u{7}", 80),
            "a b‹U+202E›c‹U+0007›"
        );
        let long = "x".repeat(5_000_000);
        let cut = foreign_line(&long, 300);
        assert_eq!(cut.chars().count(), 300);
        assert!(cut.ends_with('\u{2026}'));
        // Marks take more room than what they stand for, and count too.
        let hidden = "\u{202E}".repeat(200);
        assert_eq!(foreign_line(&hidden, 300).chars().count(), 300);
    }

    #[test]
    fn ordinary_writing_is_left_alone() {
        for text in [
            "",
            "cargo test -p lumen\n\tdone",
            "crlf line\r\nnext\r",
            "git commit -m '한글 메시지와 자모'",
            // Decomposed Hangul, as macOS file names are.
            "\u{1112}\u{1161}\u{11AB}.md",
            // Family, professions, skin tones, keycap, flags.
            "👨\u{200D}👩\u{200D}👧 👩🏽\u{200D}💻 🏳\u{FE0F}\u{200D}🌈 1\u{FE0F}\u{20E3}",
            "🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F} 🇰🇷 ❤\u{FE0F}",
            // Persian with a non-joiner, Hindi with a joiner, Hebrew.
            "می\u{200C}روم क्\u{200D}ष שלום",
            "葛\u{E0100} 漢字",
        ] {
            assert_eq!(reveal(text), Cow::Borrowed(text), "{text:?}");
            assert_eq!(reveal_prose(text), text);
            assert!(!has_hidden(text));
        }
    }

    #[test]
    fn right_to_left_prose_keeps_its_marks_but_not_overrides() {
        let arabic = "\u{2067}مرحبا\u{2069} (v2)\u{200F}";
        assert_eq!(reveal_prose(arabic), arabic);
        assert!(has_hidden(arabic), "in a command the marks are shown");
        assert_eq!(reveal_prose("שלום \u{202E}abc"), "שלום ‹U+202E›abc");
        // Without right-to-left letters a mark has no honest job.
        assert_eq!(reveal_prose("read \u{2067}me"), "read ‹U+2067›me");
    }

    #[test]
    fn a_copied_selection_holds_the_real_characters() {
        let source = "```sh\nls \u{202E}a\u{200B}\n```";
        let shown = "ls ‹U+202E›a‹U+200B›";
        assert_eq!(
            restored_slice(shown, 0, usize::MAX, source),
            "ls \u{202E}a\u{200B}"
        );
        // A range that cuts a mark takes the character it stands for.
        assert_eq!(restored_slice(shown, 5, 12, source), "\u{202E}a");
        // Text that spells a mark itself is copied as written.
        let written = "write ‹U+202E› here";
        assert_eq!(restored_slice(written, 0, usize::MAX, written), written);
    }

    #[test]
    fn widths_count_what_is_shown() {
        assert_eq!(shown_widths("abc 👨\u{200D}👩"), None);
        let widths = shown_widths("a\u{202E}\u{E0001}").expect("hidden");
        assert_eq!(widths, [1, 8, 9]);
        assert_eq!(
            widths.iter().sum::<usize>(),
            reveal("a\u{202E}\u{E0001}").chars().count()
        );
    }
}
