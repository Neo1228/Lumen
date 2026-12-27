//! Text search shared by the editor's find box, the workspace search and the agent's search.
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
    /// The query without the whole-word wrapper, in the engine's syntax.
    source: String,
    literal: bool,
}

impl Finder {
    /// Compile `query`. An empty query is an error (it would match everywhere).
    pub fn new(query: &str, options: FindOptions) -> Result<Self, Error> {
        if query.is_empty() {
            return Err(Error::Syntax("empty search".into()));
        }
        let pattern = if options.regex {
            query.to_owned()
        } else {
            escape(query)
        };
        let ignore_case = !options.case_sensitive;
        let mut regex = Regex::new(&pattern, ignore_case)?;
        let source = regex.source().to_owned();
        if options.whole_word {
            regex = regex.whole_word(ignore_case)?;
        }
        Ok(Self {
            regex,
            source,
            literal: !options.regex,
        })
    }

    /// The query in the `regex` crate's syntax, without the whole-word condition.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The text that replaces `found`: the replacement itself for a literal search, else with
    /// its group references filled in (see [`Regex::expand`]).
    pub fn expand(&self, text: &str, found: &Match, replacement: &str) -> String {
        if self.literal {
            replacement.to_owned()
        } else {
            self.regex.expand(text, found, replacement)
        }
    }

    pub fn regex(&self) -> &Regex {
        &self.regex
    }

    /// All non-empty match ranges, at most [`MAX_HIGHLIGHTS`].
    pub fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        self.regex.find_ranges(text, MAX_HIGHLIGHTS)
    }

    /// First match starting at or after `from`, wrapping to the top; the bool says it wrapped.
    pub fn next(&self, text: &str, from: usize) -> Option<(Match, bool)> {
        match self.regex.find_at(text, from) {
            Some(found) => Some((found, false)),
            None if from > 0 => self.regex.find_at(text, 0).map(|found| (found, true)),
            None => None,
        }
    }

    /// Last match starting before `before`, wrapping to the bottom.
    pub fn previous(&self, text: &str, before: usize) -> Option<(Match, bool)> {
        match self.regex.rfind_before(text, before) {
            Some(found) => Some((found, false)),
            None => self
                .regex
                .rfind_before(text, text.len() + 1)
                .filter(|found| found.start >= before)
                .map(|found| (found, true)),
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
            let Some(found) = self.regex.find_at(&text[..within.end], from) else {
                break;
            };
            out.push_str(&text[copied..found.start]);
            out.push_str(&self.expand(text, &found, replacement));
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
    fn a_literal_search_replaces_with_the_text_as_typed() {
        let f = finder("a+b", FindOptions::default());
        let (out, count) = f.replace_within("a+b c", 0..5, r"$0 & \1 $$");
        assert_eq!((out.as_str(), count), (r"$0 & \1 $$ c", 1));
    }

    #[test]
    fn whole_word_works_for_queries_that_start_with_punctuation() {
        let word = FindOptions {
            whole_word: true,
            ..FindOptions::default()
        };
        assert_eq!(finder("-v", word).ranges("run -v now -vv"), vec![4..6]);
        let either = FindOptions {
            regex: true,
            ..word
        };
        assert_eq!(finder("cat|dog", either).ranges("dogs cat"), vec![5..8]);
        assert!(Finder::new("a)(b", either).is_err());
    }

    #[test]
    fn vim_patterns_follow_magic_mode_and_smartcase() {
        assert_eq!(vim_to_regex(r"\(foo\|bar\)\+"), "(foo|bar)+");
        assert_eq!(vim_to_regex("a(b)|c+"), r"a\(b\)\|c\+");
        assert_eq!(vim_to_regex(r"[(]x\="), r"[(]x?");
    }
}
