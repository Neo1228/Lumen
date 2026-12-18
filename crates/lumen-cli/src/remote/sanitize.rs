//! Text from a model, a tool, a file or another user's message is data. Written raw to an SSH terminal
//! it could move the cursor, repaint the approval prompt above it, set the window title, or (OSC 52)
//! write the client's clipboard. Everything the REPL prints that Lumen did not write itself goes through
//! here first; Lumen's own colours are added around the result afterwards.

/// Remove terminal control sequences and control characters from `text`, keeping `\n` and `\t`.
///
/// Dropped: C0 controls (including ESC and CR), DEL, C1 controls (U+0080..U+009F, which some terminals
/// treat as CSI/OSC introducers), bidi overrides that visually reorder a command, and complete escape
/// sequences: CSI (`ESC [ ... final`), OSC / DCS / PM / APC / SOS strings (up to BEL or ST), and two-byte
/// escapes. An unterminated string sequence swallows the rest of `text`: nothing after it is printed raw.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // Parameter and intermediate bytes, then a final byte 0x40..=0x7e.
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    chars.next();
                    skip_string(&mut chars);
                }
                // Two-byte escape (`ESC c`, `ESC 7`, `ESC (B` ...): drop the next char too.
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\u{9b}' => {
                for next in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        break;
                    }
                }
            }
            '\u{9d}' | '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars),
            '\n' | '\t' => out.push(ch),
            ch if ch.is_control() => {}
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Consume a string sequence up to and including its terminator (BEL, ST = `ESC \`, or C1 ST).
fn skip_string(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(ch) = chars.next() {
        match ch {
            '\u{7}' | '\u{9c}' => return,
            '\u{1b}' if chars.peek() == Some(&'\\') => {
                chars.next();
                return;
            }
            _ => {}
        }
    }
}

/// [`plain`] for one line of a prompt or a title: newlines become spaces.
pub(super) fn plain_line(text: &str) -> String {
    plain(text).replace(['\n', '\t'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_cursor_and_title_sequences_are_removed() {
        assert_eq!(plain("\u{1b}[31mred\u{1b}[0m text"), "red text");
        assert_eq!(
            plain("a\u{1b}[2K\u{1b}[1Ab"),
            "ab",
            "line erase and cursor up"
        );
        assert_eq!(plain("x\u{1b}]0;pwned title\u{7}y"), "xy", "window title");
        assert_eq!(
            plain("x\u{1b}]52;c;ZXZpbA==\u{1b}\\y"),
            "xy",
            "clipboard write"
        );
        assert_eq!(plain("x\u{1b}Pq#0;2;0;0;0\u{1b}\\y"), "xy", "DCS string");
        assert_eq!(plain("\u{1b}c reset"), " reset");
        assert_eq!(
            plain("a\rb\u{8}c\u{7f}d\u{0}e"),
            "abcde",
            "CR, BS, DEL, NUL"
        );
        assert_eq!(plain("\u{9b}31mC1\u{9d}0;t\u{7}"), "C1");
    }

    #[test]
    fn an_unterminated_string_cannot_smuggle_text_past_the_filter() {
        assert_eq!(plain("ok\u{1b}]0;never closed ... \u{1b}[2J"), "ok");
        assert_eq!(plain("ok\u{1b}"), "ok");
        assert_eq!(plain("ok\u{1b}["), "ok");
    }

    #[test]
    fn newlines_tabs_unicode_and_bidi_are_handled() {
        assert_eq!(plain("a\n\tb 日本語 ✓"), "a\n\tb 日本語 ✓");
        assert_eq!(
            plain("rm \u{202e}fdp.exe"),
            "rm fdp.exe",
            "bidi override removed"
        );
        assert_eq!(plain_line("a\nb\tc"), "a b c");
    }

    #[test]
    fn nothing_but_printable_text_survives_any_byte_soup() {
        // A cheap exhaustive-ish sweep: every char below U+00A0 in front of and inside sequences.
        for code in 0..0xa0u32 {
            let Some(ch) = char::from_u32(code) else {
                continue;
            };
            let out = plain(&format!("a{ch}b\u{1b}{ch}c"));
            assert!(
                out.chars()
                    .all(|c| !c.is_control() || c == '\n' || c == '\t'),
                "U+{code:04X} left a control character in {out:?}"
            );
        }
    }
}
