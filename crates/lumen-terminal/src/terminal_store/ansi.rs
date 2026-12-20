//! ANSI/VT escape stripping for scrollback text.

use std::iter::Peekable;

const MAX_STRIP_CHARS: usize = 65_536;

/// Strip ANSI escape sequences and carriage-return progress overwrites.
///
/// Input processing is capped at `MAX_STRIP_CHARS` characters. Carriage
/// returns keep the latest text written to the line; other C0 controls are
/// dropped, while tab and newline are preserved.
pub fn strip_ansi(input: &str) -> String {
    let trimmed = input.trim_end_matches('\r');
    let mut out = String::with_capacity(trimmed.len().min(1_024));
    let mut chars = trimmed.chars().take(MAX_STRIP_CHARS).peekable();
    let mut line_start = 0usize;
    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => skip_escape(&mut chars),
            '\u{009b}' => skip_csi(&mut chars),
            '\u{0090}' | '\u{0098}' | '\u{009d}' | '\u{009e}' | '\u{009f}' => {
                skip_string_sequence(&mut chars);
            }
            '\u{0080}'..='\u{009f}' => {}
            '\r' => {
                if !matches!(chars.peek(), Some(&'\n')) {
                    out.truncate(line_start);
                }
            }
            '\n' => {
                out.push('\n');
                line_start = out.len();
            }
            '\t' => out.push('\t'),
            '\u{7f}' => {}
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn skip_escape<I: Iterator<Item = char>>(chars: &mut Peekable<I>) {
    let Some(&next) = chars.peek() else {
        return;
    };
    match next {
        '[' => {
            let _ = chars.next();
            skip_csi(chars);
        }
        ']' | 'P' | 'X' | '^' | '_' => {
            let _ = chars.next();
            skip_string_sequence(chars);
        }
        _ => {
            while let Some(&c) = chars.peek() {
                if (' '..='/').contains(&c) {
                    let _ = chars.next();
                    continue;
                }
                if ('0'..='~').contains(&c) {
                    let _ = chars.next();
                }
                return;
            }
        }
    }
}

fn skip_csi<I: Iterator<Item = char>>(chars: &mut Peekable<I>) {
    while let Some(&c) = chars.peek() {
        if ('@'..='~').contains(&c) {
            let _ = chars.next();
            return;
        }
        if c == '\x1b' || c == '\n' || c == '\r' || c == '\x07' || c == '\u{009c}' {
            return;
        }
        let _ = chars.next();
    }
}

fn skip_string_sequence<I: Iterator<Item = char>>(chars: &mut Peekable<I>) {
    while let Some(&c) = chars.peek() {
        match c {
            '\x07' | '\u{009c}' => {
                let _ = chars.next();
                return;
            }
            '\n' | '\r' => return,
            '\x1b' => {
                let _ = chars.next();
                if matches!(chars.peek(), Some(&'\\')) {
                    let _ = chars.next();
                }
                return;
            }
            _ => {
                let _ = chars.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_color_osc_and_cr() {
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m plain"), "red plain");
        assert_eq!(strip_ansi("\x1b[1;38;5;196mbold\x1b[m"), "bold");
        assert_eq!(strip_ansi("\x1b]0;window title\x07prompt$ "), "prompt$ ");
        assert_eq!(
            strip_ansi("\x1b]8;;https://docs.invalid\x1b\\link\x1b]8;;\x1b\\"),
            "link"
        );
        assert_eq!(strip_ansi("10%\r50%\r100%"), "100%");
        assert_eq!(strip_ansi("done\r"), "done");
        assert_eq!(strip_ansi("a\r\nb"), "a\nb");
        assert_eq!(strip_ansi("\x1b[2K\x1b[1Gclean"), "clean");
        assert_eq!(strip_ansi("\u{009b}32mgreen\u{009b}0m"), "green");
        assert_eq!(strip_ansi("x\x1b]0;unterminated"), "x");
        assert_eq!(strip_ansi("keep\ttab"), "keep\ttab");
    }
}
