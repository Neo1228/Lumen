//! Text search shared by the editor's find box and Vim's `/`, `?` and `:s`.
//!
//! [`regex`] is the engine; [`Finder`] adds the editor options (case, whole word, literal vs
//! regex) and the walk helpers (next match with wrap-around, replace all).

pub mod regex;

use std::ops::Range;

pub use regex::{Error, Match, Regex};

/// Most matches a highlight pass collects: more than any screen shows, bounded for huge files.
pub const MAX_HIGHLIGHTS: usize = 5_000;

/// Options of one search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// The query is a regular expression; otherwise it is literal text.
    pub regex: bool,
}

/// A compiled query.
#[derive(Clone, Debug)]
pub struct Finder {
    regex: Regex,
}

impl Finder {
    /// Compile `query`. An empty query is an error (it would match everywhere).
    pub fn new(query: &str, options: FindOptions) -> Result<Self, Error> {
        if query.is_empty() {
            return Err(Error::Syntax("empty search".into()));
        }
        let mut pattern = if options.regex {
            query.to_owned()
        } else {
            escape(query)
        };
        if options.whole_word {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        Ok(Self {
            regex: Regex::new(&pattern, !options.case_sensitive)?,
        })
    }

    /// Compile a Vim pattern: magic-mode syntax, `smartcase` when `ignore_case` and the pattern
    /// has no capital letter (`:help 'smartcase'`).
    pub fn from_vim(pattern: &str, ignore_case: bool, smart_case: bool) -> Result<Self, Error> {
        let fold = ignore_case && !(smart_case && pattern.chars().any(char::is_uppercase));
        Ok(Self {
            regex: Regex::new(&vim_to_regex(pattern), fold)?,
        })
    }

    pub fn regex(&self) -> &Regex {
        &self.regex
    }

    /// All match ranges, at most [`MAX_HIGHLIGHTS`]. An over-complex pattern yields none.
    pub fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        self.regex
            .find_all(text, MAX_HIGHLIGHTS)
            .map(|all| {
                all.into_iter()
                    .filter(|found| found.end > found.start)
                    .map(|found| found.range())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// First match starting at or after `from`, wrapping to the top; the bool says it wrapped.
    pub fn next(&self, text: &str, from: usize) -> Option<(Match, bool)> {
        match self.regex.find_at(text, from) {
            Ok(Some(found)) => Some((found, false)),
            Ok(None) if from > 0 => self
                .regex
                .find_at(text, 0)
                .ok()
                .flatten()
                .map(|found| (found, true)),
            _ => None,
        }
    }

    /// Last match starting before `before`, wrapping to the bottom.
    pub fn previous(&self, text: &str, before: usize) -> Option<(Match, bool)> {
        match self.regex.rfind_before(text, before) {
            Ok(Some(found)) => Some((found, false)),
            Ok(None) => self
                .regex
                .rfind_before(text, text.len() + 1)
                .ok()
                .flatten()
                .filter(|found| found.start >= before)
                .map(|found| (found, true)),
            Err(_) => None,
        }
    }

    /// `text` with every match in `within` replaced; the count says how many. Positions outside
    /// `within` are untouched.
    pub fn replace_within(
        &self,
        text: &str,
        within: Range<usize>,
        replacement: &str,
    ) -> (String, usize) {
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        let mut count = 0;
        let mut from = within.start;
        while from <= within.end {
            let Ok(Some(found)) = self.regex.find_at(&text[..within.end], from) else {
                break;
            };
            out.push_str(&text[copied..found.start]);
            out.push_str(&self.regex.expand(text, &found, replacement));
            copied = found.end;
            count += 1;
            from = if found.end > found.start {
                found.end
            } else {
                // An empty match copies the next character and moves on.
                let step = text[found.end..within.end]
                    .chars()
                    .next()
                    .map_or(within.end + 1, char::len_utf8);
                if found.end + step <= within.end {
                    out.push_str(&text[found.end..found.end + step]);
                    copied = found.end + step;
                }
                found.end + step
            };
        }
        out.push_str(&text[copied..]);
        (out, count)
    }
}

/// Escape regex metacharacters so `query` matches itself.
pub fn escape(query: &str) -> String {
    let mut out = String::with_capacity(query.len() + 4);
    for ch in query.chars() {
        if "\\.^$|?*+()[]{}".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Translate Vim's magic-mode pattern syntax into [`Regex`] syntax: `\(` `\)` `\|` `\+` `\=`
/// `\?` `\{` are the operators, their unescaped forms are literal (`:help /magic`). `\<`, `\>`,
/// `\d \w \s`, `.`, `*`, `^`, `$` and `[]` carry over.
pub fn vim_to_regex(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    let mut in_class = false;
    while let Some(ch) = chars.next() {
        if in_class {
            out.push(ch);
            if ch == ']' {
                in_class = false;
            } else if ch == '\\'
                && let Some(next) = chars.next()
            {
                out.push(next);
            }
            continue;
        }
        match ch {
            '\\' => match chars.next() {
                Some('(') => out.push('('),
                Some(')') => out.push(')'),
                Some('|') => out.push('|'),
                Some('+') => out.push('+'),
                Some('=' | '?') => out.push('?'),
                Some('{') => {
                    // `\{n,m}` closes with `}` or `\}`.
                    out.push('{');
                    for inner in chars.by_ref() {
                        match inner {
                            '\\' => {}
                            '}' => {
                                out.push('}');
                                break;
                            }
                            other => out.push(other),
                        }
                    }
                }
                Some('/') => out.push('/'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push_str("\\\\"),
            },
            '(' | ')' | '|' | '+' | '?' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            '[' => {
                in_class = true;
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finder(query: &str, options: FindOptions) -> Finder {
        Finder::new(query, options).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn literal_queries_escape_metacharacters_and_respect_case_and_words() {
        let f = finder("a.b", FindOptions::default());
        assert_eq!(f.ranges("a.b axb A.B"), vec![0..3, 8..11]);
        let cs = finder(
            "a.b",
            FindOptions {
                case_sensitive: true,
                ..FindOptions::default()
            },
        );
        assert_eq!(cs.ranges("a.b A.B"), vec![0..3]);
        let word = finder(
            "cat",
            FindOptions {
                whole_word: true,
                ..FindOptions::default()
            },
        );
        assert_eq!(word.ranges("cat concat cats cat"), vec![0..3, 16..19]);
    }

    #[test]
    fn next_and_previous_wrap_and_report_it() {
        let f = finder("x", FindOptions::default());
        let text = "x_x_x";
        assert_eq!(f.next(text, 1).map(|(m, w)| (m.start, w)), Some((2, false)));
        assert_eq!(f.next(text, 5).map(|(m, w)| (m.start, w)), Some((0, true)));
        assert_eq!(
            f.previous(text, 2).map(|(m, w)| (m.start, w)),
            Some((0, false))
        );
        assert_eq!(
            f.previous(text, 0).map(|(m, w)| (m.start, w)),
            Some((4, true))
        );
        assert!(
            finder("zzz", FindOptions::default())
                .next(text, 0)
                .is_none()
        );
    }

    #[test]
    fn replace_within_touches_only_the_range() {
        let f = finder(
            r"(\d+)",
            FindOptions {
                regex: true,
                ..FindOptions::default()
            },
        );
        let text = "a1 b22 c333";
        let (out, count) = f.replace_within(text, 0..text.len(), "<$1>");
        assert_eq!((out.as_str(), count), ("a<1> b<22> c<333>", 3));
        let (part, n) = f.replace_within(text, 3..6, "#");
        assert_eq!((part.as_str(), n), ("a1 b# c333", 1));
        let empties = finder(
            "x*",
            FindOptions {
                regex: true,
                ..FindOptions::default()
            },
        );
        let (out, _) = empties.replace_within("ab", 0..2, "-");
        assert_eq!(out, "-a-b-");
    }

    #[test]
    fn vim_patterns_follow_magic_mode_and_smartcase() {
        assert_eq!(vim_to_regex(r"\(foo\|bar\)\+"), "(foo|bar)+");
        assert_eq!(vim_to_regex("a(b)|c+"), r"a\(b\)\|c\+");
        assert_eq!(vim_to_regex(r"[(]x\="), r"[(]x?");
        let f = Finder::from_vim("hello", true, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(f.ranges("Hello hello"), vec![0..5, 6..11]);
        let smart = Finder::from_vim("Hello", true, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            smart.ranges("Hello hello"),
            vec![0..5],
            "a capital turns ignorecase off"
        );
        assert!(Finder::new("", FindOptions::default()).is_err());
    }
}
