//! Vim regular expressions (`:help pattern`): the engine behind `/`, `?`, `n`, `*`, `:s`, `:g`
//! and range addresses.
//!
//! A pattern is parsed with Vim's four magic levels (`\v \m \M \V`) into a small tree and matched
//! by backtracking over the whole buffer text, so `\n`, `\_s`, `\_.` and `[\n]` span lines. Supported:
//! literals, `.`, `[]` (ranges, `[:alpha:]` classes, `\e \t \r \b \d123 \x41 \u20AC`), the
//! character classes `\s \d \w \a \l \u \x \o \h \i \k \f \p` with their `\S`-style negations and
//! `\_s`-style forms that also match a line break, `^ $ \< \> \%^ \%$ \%23l \%23c \%23v`, `\zs \ze`,
//! groups `\( \) \%( \)`, `\|`, `\&`, `* \+ \= \? \{n,m} \{-n,m}`, `\@= \@! \@<= \@<! \@>`,
//! `\1`-`\9`, `\%[abc]`, `~` (the last replacement string), `\c \C`.
//! Not supported (they never match): `\%V \%# \%'m \%<'m` and the `\%[l]` position forms that name
//! the cursor, marks or the Visual area.
//!
//! Matching spends a step budget, so a pathological pattern gives up instead of hanging the UI.

mod matcher;
mod parse;

pub(crate) use parse::{Match, Pattern};

use parse::{MAX_PATTERN, Magic, Node, Parser};

// ---- compile -----------------------------------------------------------------------------------

impl Pattern {
    /// Compile `pattern`. `ignore_case` and `smart_case` are the options; `\c` and `\C` override.
    /// `last_replacement` is what `~` stands for.
    pub(crate) fn new(
        pattern: &str,
        ignore_case: bool,
        smart_case: bool,
        last_replacement: &str,
    ) -> Result<Self, String> {
        if pattern.chars().count() > MAX_PATTERN {
            return Err("E339: Pattern too long".into());
        }
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            at: 0,
            magic: Magic::Plain,
            groups: 0,
            case: None,
            last_replacement,
            depth: 0,
        };
        let root = parser.parse_alt()?;
        if parser.at < parser.chars.len() {
            // A `)` with no `(`.
            return Err("E55: Unmatched \\)".into());
        }
        // Capital letters outside escapes switch `smartcase` off.
        let has_upper = {
            let mut upper = false;
            let mut chars = pattern.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    chars.next();
                } else if c.is_uppercase() {
                    upper = true;
                }
            }
            upper
        };
        let ignore = parser
            .case
            .unwrap_or(ignore_case && !(smart_case && has_upper));
        let has_zs = {
            fn walk(node: &Node) -> bool {
                match node {
                    Node::SetStart => true,
                    Node::Group(inner, _) | Node::Atomic(inner) => walk(inner),
                    Node::Look { node, .. } | Node::Repeat { node, .. } => walk(node),
                    Node::Seq(nodes)
                    | Node::Alt(nodes)
                    | Node::And(nodes)
                    | Node::Optional(nodes) => nodes.iter().any(walk),
                    _ => false,
                }
            }
            walk(&root)
        };
        Ok(Self {
            root,
            ignore_case: ignore,
            has_zs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(pattern: &str, text: &str) -> Option<(usize, usize)> {
        let found = Pattern::new(pattern, false, false, "")
            .ok()?
            .find_at(text, 0)?;
        Some((found.start, found.end))
    }

    #[test]
    fn magic_levels_change_which_characters_are_operators() {
        assert_eq!(find("a\\+", "baaa"), Some((1, 4)));
        assert_eq!(
            find("a+", "baaa+"),
            Some((3, 5)),
            "a plain + is literal in magic mode"
        );
        assert_eq!(find("\\va+", "baaa"), Some((1, 4)));
        assert_eq!(find("\\v(a|b)+", "xabba"), Some((1, 5)));
        assert_eq!(find("\\Va.b", "axb a.b"), Some((4, 7)));
        assert_eq!(find("\\Ma*", "a*"), Some((0, 2)), "no-magic * is literal");
    }

    #[test]
    fn lazy_counts_zs_ze_and_look_arounds() {
        assert_eq!(find("a\\{-1,}", "aaa"), Some((0, 1)));
        assert_eq!(find("a\\{2}", "aaaa"), Some((0, 2)));
        assert_eq!(find("foo\\zsbar", "foobar"), Some((3, 6)));
        assert_eq!(find("foo\\zebar", "foobar"), Some((0, 3)));
        assert_eq!(find("\\(a\\)\\@<=b", "ab cb"), Some((1, 2)));
        assert_eq!(find("b\\(a\\)\\@!", "ba bc"), Some((3, 4)));
        assert_eq!(find("a\\(b\\)\\@=", "ac ab"), Some((3, 4)));
    }

    #[test]
    fn line_breaks_are_part_of_the_text() {
        assert_eq!(find("a\\nb", "xa\nb"), Some((1, 4)));
        assert_eq!(find("a\\_sb", "a\nb"), Some((0, 3)));
        assert_eq!(find("a.b", "a\nb"), None);
        assert_eq!(find("a\\_.b", "a\nb"), Some((0, 3)));
        assert_eq!(find("^b", "a\nb"), Some((2, 3)));
        assert_eq!(find("a$", "a\nb"), Some((0, 1)));
        assert_eq!(find("\\%^a", "a\na"), Some((0, 1)));
        assert_eq!(find("\\%2lb", "b\nb"), Some((2, 3)));
    }

    #[test]
    fn classes_groups_and_back_references() {
        assert_eq!(find("[[:upper:]]\\+", "abCDe"), Some((2, 4)));
        assert_eq!(find("[^a-c]", "abcd"), Some((3, 4)));
        assert_eq!(find("\\(a.\\)\\1", "abab"), Some((0, 4)));
        assert_eq!(find("\\%[abc]x", "abx"), Some((0, 3)));
        assert_eq!(find("\\<foo\\>", "foobar foo"), Some((7, 10)));
        assert_eq!(find("\\d\\+", "ab123"), Some((2, 5)));
        assert_eq!(find("a\\|b", "xb"), Some((1, 2)));
        assert_eq!(find(".*bar\\&foo.*", "foobar"), Some((0, 6)));
    }

    #[test]
    fn case_options_and_overrides() {
        let ic = |p: &str, t: &str, scs| {
            Pattern::new(p, true, scs, "")
                .ok()
                .and_then(|p| p.find_at(t, 0))
                .map(|m| m.start)
        };
        assert_eq!(ic("foo", "FOO", false), Some(0));
        assert_eq!(ic("Foo", "foo", true), None, "smartcase");
        assert_eq!(ic("foo", "Foo", true), Some(0));
        assert_eq!(ic("\\Cfoo", "FOO", false), None);
        assert_eq!(find("\\cfoo", "FOO"), Some((0, 3)));
    }

    #[test]
    fn replacements_expand_groups_case_and_breaks() {
        let pattern =
            Pattern::new("\\(a\\)\\(b\\)", false, false, "").unwrap_or_else(|e| panic!("{e}"));
        let text = "xab";
        let found = pattern
            .find_at(text, 0)
            .unwrap_or_else(|| panic!("no match"));
        assert_eq!(pattern.expand(text, &found, "\\2\\1", ""), "ba");
        assert_eq!(pattern.expand(text, &found, "&&", ""), "abab");
        assert_eq!(pattern.expand(text, &found, "\\U&\\E!", ""), "AB!");
        assert_eq!(pattern.expand(text, &found, "\\u\\1\\2", ""), "Ab");
        assert_eq!(pattern.expand(text, &found, "a\\rb", ""), "a\nb");
        assert_eq!(pattern.expand(text, &found, "\\&~", "Z"), "&Z");
    }

    #[test]
    fn malformed_patterns_say_why_and_runaway_ones_give_up() {
        assert!(Pattern::new("\\(a", false, false, "").is_err());
        assert!(Pattern::new("a\\)", false, false, "").is_err());
        assert!(Pattern::new("\\@=", false, false, "").is_err());
        let hard = Pattern::new("\\(a*\\)*b", false, false, "").unwrap_or_else(|e| panic!("{e}"));
        assert!(hard.find_at(&"a".repeat(40), 0).is_none());
    }

    #[test]
    fn previous_finds_the_closest_match_before_a_position() {
        let pattern = Pattern::new("ab", false, false, "").unwrap_or_else(|e| panic!("{e}"));
        let found = pattern
            .previous("ab ab ab", 6, true)
            .map(|(m, w)| (m.start, w));
        assert_eq!(found, Some((3, false)));
        let wrapped = pattern
            .previous("ab ab ab", 0, true)
            .map(|(m, w)| (m.start, w));
        assert_eq!(wrapped, Some((6, true)));
    }

    #[test]
    fn randomized_patterns_and_texts_never_panic_and_stay_bounded() {
        let pattern_alphabet: Vec<char> = "abc.*+?\\()[]{}|&<>%^$~=@-0123456789svmMVcdxuzn_ \t"
            .chars()
            .collect();
        let text_alphabet: Vec<char> = "abc 123\n\t_é".chars().collect();
        let mut state = 0x7777_aaaa_5555_1111_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        for _ in 0..1_500 {
            let plen = (next() % 60) as usize;
            let pattern: String = (0..plen)
                .map(|_| pattern_alphabet[(next() as usize) % pattern_alphabet.len()])
                .collect();
            let tlen = (next() % 180) as usize;
            let text: String = (0..tlen)
                .map(|_| text_alphabet[(next() as usize) % text_alphabet.len()])
                .collect();
            if let Ok(compiled) = Pattern::new(&pattern, next() % 2 == 0, next() % 2 == 0, "rep") {
                if let Some(found) = compiled.find_at(&text, 0) {
                    let _ = compiled.expand(&text, &found, "\\1&~", "z");
                }
                let _ = compiled.next(&text, 0, false);
                let _ = compiled.previous(&text, text.len(), false);
            }
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "vim pattern engine took {:?}",
            started.elapsed()
        );
    }
}
