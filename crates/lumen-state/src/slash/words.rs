//! One shell-like tokenizer for every slash command that takes paths.
//!
//! Rules (a small subset of POSIX `sh`, no expansion of any kind):
//! - words are separated by whitespace;
//! - `'...'` is literal, `"..."` honours `\"` and `\\` only;
//! - outside quotes a backslash makes the next space, tab, quote or backslash literal; before any
//!   other character it stays a backslash, so `C:\Users\me` survives untouched;
//! - `""` is an empty word, adjacent pieces join (`a" b"c` is `a bc`).

use std::fmt;

/// Why a command line could not be split into words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WordsError {
    /// A quote was opened and never closed.
    UnterminatedQuote(char),
}

impl fmt::Display for WordsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnterminatedQuote(quote) => write!(
                f,
                "{}",
                crate::i18n::tr_args(
                    "state.msg.unterminated_quote_quote",
                    &[(
                        "quote",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&quote))
                    )]
                )
            ),
        }
    }
}

impl std::error::Error for WordsError {}

/// Split `input` into words.
pub(crate) fn split_words(input: &str) -> Result<Vec<String>, WordsError> {
    let mut words = Vec::new();
    let mut current = String::new();
    // A quoted piece makes a word even when it is empty.
    let mut in_word = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(inner) => current.push(inner),
                        None => return Err(WordsError::UnterminatedQuote('\'')),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                            current.extend(chars.next());
                        }
                        Some(inner) => current.push(inner),
                        None => return Err(WordsError::UnterminatedQuote('"')),
                    }
                }
            }
            '\\' => {
                in_word = true;
                match chars.peek() {
                    Some(next) if next.is_whitespace() || matches!(next, '\'' | '"' | '\\') => {
                        current.extend(chars.next());
                    }
                    _ => current.push('\\'),
                }
            }
            other => {
                in_word = true;
                current.push(other);
            }
        }
    }
    if in_word {
        words.push(current);
    }
    Ok(words)
}

/// The single path argument of `rest`.
///
/// Text without a quote or backslash is taken whole, so `/newfile my notes.txt` keeps working;
/// anything else goes through [`split_words`] and must give exactly one word. The error is the
/// sentence to show the user (it names `usage`).
pub(crate) fn one_path(rest: &str, usage: &str) -> Result<String, String> {
    let rest = rest.trim();
    if !rest.contains(['\'', '"', '\\']) {
        return if rest.is_empty() {
            Err(crate::i18n::tr_args(
                "state.msg.usage_usage",
                &[(
                    "usage",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&usage)),
                )],
            ))
        } else {
            Ok(rest.to_owned())
        };
    }
    let mut words = split_words(rest).map_err(|err| {
        crate::i18n::tr_args(
            "state.msg.usage_err",
            &[
                (
                    "usage",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&usage)),
                ),
                (
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                ),
            ],
        )
    })?;
    match (words.pop(), words.is_empty()) {
        (Some(word), true) if !word.is_empty() => Ok(word),
        _ => Err(crate::i18n::tr_args(
            "state.msg.usage_usage_quote_a_path_that_contains_spaces",
            &[(
                "usage",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&usage)),
            )],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(input: &str) -> Vec<String> {
        split_words(input).unwrap_or_else(|err| vec![format!("ERR {err}")])
    }

    #[test]
    fn plain_words_split_on_any_whitespace() {
        assert_eq!(words("  a  b\tc "), ["a", "b", "c"]);
        assert!(words("").is_empty());
        assert!(words("   ").is_empty());
    }

    #[test]
    fn quotes_group_and_join_adjacent_pieces() {
        assert_eq!(words(r#""my notes.txt" 'a b'"#), ["my notes.txt", "a b"]);
        assert_eq!(words(r#"a" b"c"#), ["a bc"]);
        assert_eq!(words(r#""" x"#), ["", "x"]);
        assert_eq!(words("''"), [""]);
    }

    #[test]
    fn single_quotes_are_literal_and_double_quotes_escape_only_quote_and_backslash() {
        assert_eq!(words(r#"'a\b "c"'"#), [r#"a\b "c""#]);
        assert_eq!(words(r#""say \"hi\" \\ \n""#), [r#"say "hi" \ \n"#]);
        assert_eq!(words(r#""it's""#), ["it's"]);
    }

    #[test]
    fn backslash_escapes_space_quotes_and_itself_only() {
        assert_eq!(words(r"my\ notes.txt"), ["my notes.txt"]);
        assert_eq!(words(r#"it\'s \"q\""#), ["it's", "\"q\""]);
        assert_eq!(words(r"a\\b"), [r"a\b"]);
        assert_eq!(words(r"C:\Users\me"), [r"C:\Users\me"]);
        assert_eq!(words(r"tail\"), [r"tail\"]);
    }

    #[test]
    fn unicode_and_tabs_survive() {
        assert_eq!(words("'日本 語.md'\té"), ["日本 語.md", "é"]);
    }

    #[test]
    fn unterminated_quotes_are_errors() {
        assert_eq!(
            split_words("a 'b"),
            Err(WordsError::UnterminatedQuote('\''))
        );
        assert_eq!(split_words("\"b"), Err(WordsError::UnterminatedQuote('"')));
        assert_eq!(
            split_words(r#""b\""#),
            Err(WordsError::UnterminatedQuote('"'))
        );
        assert_eq!(
            WordsError::UnterminatedQuote('"').to_string(),
            "unterminated \" quote"
        );
    }

    #[test]
    fn one_path_keeps_unquoted_spaces_and_unwraps_quotes() {
        assert_eq!(
            one_path("my notes.txt", "/x <p>").as_deref(),
            Ok("my notes.txt")
        );
        assert_eq!(
            one_path(r#""my notes.txt""#, "/x <p>").as_deref(),
            Ok("my notes.txt")
        );
        assert_eq!(
            one_path(r"my\ notes.txt", "/x <p>").as_deref(),
            Ok("my notes.txt")
        );
        assert_eq!(one_path("  a/b.rs  ", "/x <p>").as_deref(), Ok("a/b.rs"));
    }

    #[test]
    fn one_path_rejects_empty_extra_and_broken_input() {
        assert_eq!(one_path("  ", "/x <p>"), Err("Usage: /x <p>".into()));
        assert_eq!(
            one_path("''", "/x <p>"),
            Err("Usage: /x <p> (quote a path that contains spaces)".into())
        );
        assert_eq!(
            one_path(r#""a" "b""#, "/x <p>"),
            Err("Usage: /x <p> (quote a path that contains spaces)".into())
        );
        assert_eq!(
            one_path("\"a", "/x <p>"),
            Err("/x <p>: unterminated \" quote".into())
        );
    }

    #[test]
    fn randomized_inputs_never_panic_and_stay_fast() {
        let alphabet: Vec<char> = "ab '\"\\\t\n/._-~é日本語".chars().collect();
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        for case in 0..2_000 {
            let len = (next() % 64) as usize;
            let input: String = (0..len)
                .map(|_| alphabet[(next() as usize) % alphabet.len()])
                .collect();
            let _ = split_words(&input);
            let _ = one_path(&input, "/x <p>");
            if case % 50 == 0 {
                let _ = split_words(&"x".repeat(4096));
            }
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "tokenizer took {:?}",
            started.elapsed()
        );
    }
}
