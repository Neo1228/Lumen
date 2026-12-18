//! Parsing of Ex command lines (`:help cmdline.txt`): the range, the command word, `!`, the rest.

/// One line address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Base {
    /// `.`
    Current,
    /// `$`
    Last,
    /// A 1-based line number.
    Line(usize),
    /// `'x`
    Mark(char),
    /// `/pat/` (forward) or `?pat?` (backward) from the cursor line.
    Search { pattern: String, forward: bool },
    /// `\/` and `\?`: the last search pattern, forward or backward.
    LastSearch { forward: bool },
    /// `\&`: the last substitute pattern, forward.
    LastSubstitute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Address {
    pub base: Base,
    pub offset: isize,
    /// Searches that follow the address (`/a//b/`): each starts on the line before it found.
    pub then: Vec<(String, bool)>,
}

impl Address {
    fn plain(base: Base) -> Self {
        Self {
            base,
            offset: 0,
            then: Vec::new(),
        }
    }
}

/// The range typed before a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RangeSpec {
    /// Nothing typed: the command's own default (usually the cursor line).
    None,
    /// `%`
    All,
    One(Address),
    /// Two addresses; `semicolon` when separated by `;` (the second counts from the first).
    Pair(Address, Address, bool),
}

/// A command line split into its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Parsed {
    pub range: RangeSpec,
    /// Canonical command name (`write` for `:w`), empty for a bare range (`:12`).
    pub name: &'static str,
    pub bang: bool,
    pub arg: String,
}

/// (canonical name, shortest abbreviation length).
const COMMANDS: &[(&str, usize)] = &[
    ("write", 1),
    ("wq", 2),
    ("wall", 2),
    ("xit", 1),
    ("exit", 3),
    ("quit", 1),
    ("qall", 2),
    ("edit", 1),
    ("substitute", 1),
    ("delete", 1),
    ("yank", 1),
    ("put", 2),
    ("join", 1),
    ("nohlsearch", 3),
    ("set", 2),
    ("undo", 1),
    ("redo", 3),
    ("sort", 3),
    ("global", 1),
    ("vglobal", 1),
    ("normal", 4),
    ("move", 1),
    ("copy", 2),
    ("t", 1),
    ("mark", 2),
    ("k", 1),
    ("registers", 3),
    ("display", 2),
    ("marks", 5),
    ("retab", 3),
    ("noautocmd", 3),
    ("fold", 2),
    ("foldopen", 5),
    ("foldclose", 5),
    ("read", 1),
    ("update", 2),
    ("earlier", 2),
    ("later", 3),
    ("print", 1),
    ("number", 2),
    ("list", 1),
    ("left", 2),
    ("right", 2),
    ("center", 2),
    ("startinsert", 4),
    ("stopinsert", 5),
    ("zprint", 1),
];

/// Resolve a typed command word (`wri`, `w`, `s`) to its canonical name.
pub(super) fn canonical(word: &str) -> Option<&'static str> {
    if word.is_empty() {
        return None;
    }
    COMMANDS
        .iter()
        .find(|(name, min)| word.len() >= *min && name.starts_with(word))
        .map(|(name, _)| *name)
}

/// Split `line` (without the leading `:`).
pub(super) fn parse(line: &str) -> Result<Parsed, String> {
    let mut rest = line.trim_start_matches([' ', ':']);
    let range = parse_range(&mut rest)?;
    rest = rest.trim_start();
    if rest.is_empty() {
        return Ok(Parsed {
            range,
            name: "",
            bang: false,
            arg: String::new(),
        });
    }
    // Symbol commands: `>` `<` `&` `~` `=` `!` repeat or are one character.
    let first = rest.chars().next().unwrap_or(' ');
    let (name, tail): (&'static str, &str) = if first.is_ascii_alphabetic() {
        let end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let (word, tail) = rest.split_at(end);
        // `:s#a#b#`-style: a one-letter `s`/`g`/`v` directly followed by its delimiter.
        // `:ka` is `:k a`.
        if word.len() == 2 && word.starts_with('k') && canonical(word).is_none() {
            let rest = &rest[1..];
            let arg = rest.trim().to_owned();
            return Ok(Parsed {
                range,
                name: "k",
                bang: false,
                arg,
            });
        }
        // `:sg`, `:sc`, `:si`, `:sI` and `:sr` are `:s` with those flags.
        let flag_form = word.len() >= 2
            && word.starts_with('s')
            && matches!(word.as_bytes()[1], b'g' | b'c' | b'i' | b'I' | b'r')
            && canonical(word).is_none()
            && word[1..].chars().all(|c| "cgiInpler".contains(c));
        if flag_form {
            let arg = rest[1..].to_owned();
            return Ok(Parsed {
                range,
                name: "substitute",
                bang: false,
                arg,
            });
        }
        let name = canonical(word).ok_or_else(|| format!("E492: Not an editor command: {word}"))?;
        (name, tail)
    } else if first == '>' || first == '<' {
        let name = if first == '>' { ">" } else { "<" };
        (name, &rest[1..])
    } else if first == '&' {
        ("&", &rest[1..])
    } else if first == '~' {
        ("~", &rest[1..])
    } else if first == '#' {
        ("number", &rest[1..])
    } else if first == '=' {
        ("=", &rest[1..])
    } else {
        return Err(format!("E492: Not an editor command: {rest}"));
    };
    let (bang, arg) = match tail.strip_prefix('!') {
        Some(after) if !matches!(name, "substitute" | "vglobal") => (true, after),
        _ => (false, tail),
    };
    let arg = if matches!(
        name,
        "substitute" | "global" | "vglobal" | "normal" | "&" | "~"
    ) {
        arg.to_owned()
    } else {
        arg.trim().to_owned()
    };
    Ok(Parsed {
        range,
        name,
        bang,
        arg,
    })
}

fn parse_range(rest: &mut &str) -> Result<RangeSpec, String> {
    if let Some(after) = rest.strip_prefix('%') {
        *rest = after;
        return Ok(RangeSpec::All);
    }
    if let Some(after) = rest.strip_prefix('*') {
        *rest = after;
        return Ok(RangeSpec::Pair(
            Address::plain(Base::Mark('<')),
            Address::plain(Base::Mark('>')),
            false,
        ));
    }
    // Any number of addresses may be typed; the last two count (`:help cmdline-ranges`).
    let mut found: Vec<(Address, bool)> = Vec::new();
    let mut typed_any = false;
    loop {
        let address = parse_address(rest)?;
        let separator = rest
            .trim_start()
            .chars()
            .next()
            .filter(|c| matches!(c, ',' | ';'));
        if address.is_none() && separator.is_none() {
            break;
        }
        typed_any = true;
        let address = address.unwrap_or_else(|| Address::plain(Base::Current));
        match separator {
            Some(sep) => {
                *rest = &rest.trim_start()[1..];
                found.push((address, sep == ';'));
            }
            None => {
                found.push((address, false));
                break;
            }
        }
        // A separator with nothing after it means the cursor line (`:5,d`).
        if parse_address_peek(rest) {
            continue;
        }
        found.push((Address::plain(Base::Current), false));
        break;
    }
    if !typed_any {
        return Ok(RangeSpec::None);
    }
    let last = found.pop().map(|(a, _)| a);
    let before = found.pop();
    Ok(match (before, last) {
        (Some((first, semicolon)), Some(second)) => RangeSpec::Pair(first, second, semicolon),
        (None, Some(only)) => RangeSpec::One(only),
        _ => RangeSpec::None,
    })
}

/// Whether another address starts `rest`.
fn parse_address_peek(rest: &str) -> bool {
    let t = rest.trim_start();
    matches!(
        t.chars().next(),
        Some('.' | '$' | '\'' | '/' | '?' | '+' | '-' | '\\' | ',' | ';') | Some('0'..='9')
    )
}

fn parse_address(rest: &mut &str) -> Result<Option<Address>, String> {
    let trimmed = rest.trim_start();
    let mut chars = trimmed.chars();
    let base = match chars.next() {
        Some('.') => {
            *rest = &trimmed[1..];
            Base::Current
        }
        Some('$') => {
            *rest = &trimmed[1..];
            Base::Last
        }
        Some('\'') => {
            let mark = chars.next().ok_or("E20: Mark not set")?;
            *rest = &trimmed[1 + mark.len_utf8()..];
            Base::Mark(mark)
        }
        Some(delim @ ('/' | '?')) => {
            let body = &trimmed[1..];
            let (pattern, after) = split_delimited(body, delim);
            *rest = after;
            Base::Search {
                pattern,
                forward: delim == '/',
            }
        }
        Some('\\') => {
            let base = match chars.next() {
                Some('/') => Base::LastSearch { forward: true },
                Some('?') => Base::LastSearch { forward: false },
                Some('&') => Base::LastSubstitute,
                _ => return Err("E10: \\ should be followed by /, ? or &".into()),
            };
            *rest = &trimmed[2..];
            base
        }
        Some(digit) if digit.is_ascii_digit() => {
            let end = trimmed
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(trimmed.len());
            let n = trimmed[..end]
                .parse::<usize>()
                .map_err(|_invalid| "E16: Invalid range".to_owned())?;
            *rest = &trimmed[end..];
            Base::Line(n)
        }
        Some('+' | '-') => Base::Current,
        _ => return Ok(None),
    };
    let mut offset = 0isize;
    loop {
        let t = rest.trim_start();
        let sign = match t.chars().next() {
            Some('+') => 1,
            Some('-') => -1,
            _ => break,
        };
        let digits = t[1..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(t.len() - 1);
        let n = if digits == 0 {
            1
        } else {
            t[1..=digits]
                .parse::<isize>()
                .map_err(|_invalid| "E16: Invalid range".to_owned())?
        };
        offset += sign * n;
        *rest = &t[1 + digits..];
    }
    let mut then = Vec::new();
    while let Some(delim @ ('/' | '?')) = rest.trim_start().chars().next() {
        let body = &rest.trim_start()[1..];
        let (pattern, after) = split_delimited(body, delim);
        *rest = after;
        then.push((pattern, delim == '/'));
    }
    Ok(Some(Address { base, offset, then }))
}

/// `body` up to the first unescaped `delim`; the rest after it. `\delim` loses its backslash.
pub(super) fn split_delimited(body: &str, delim: char) -> (String, &str) {
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((at, ch)) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some((_, next)) if next == delim => out.push(next),
                Some((_, next)) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            }
        } else if ch == delim {
            return (out, &body[at + ch.len_utf8()..]);
        } else {
            out.push(ch);
        }
    }
    (out, "")
}

/// The flags of `:s` (`:help :s_flags`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SubFlags {
    /// `g`: every match in a line.
    pub global: bool,
    /// `i` (Some(true)) and `I` (Some(false)) override 'ignorecase'.
    pub ignore_case: Option<bool>,
    /// `n`: only count the matches.
    pub count_only: bool,
    /// `e`: no error when nothing matches.
    pub no_error: bool,
    /// `c`: ask before each substitution.
    pub confirm: bool,
    /// `r`: use the last used search pattern instead of the last substitute pattern (`:&r`).
    pub last_search: bool,
    /// `&`: keep the flags of the previous substitute.
    pub keep: bool,
}

/// A parsed `:s` argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Substitute {
    pub pattern: String,
    pub replacement: String,
    pub flags: SubFlags,
    /// `[count]` after the flags: that many lines, starting at the last of the range.
    pub count: Option<usize>,
}

/// What follows `:s`: a new substitution or a repeat of the last one with other flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SubCmd {
    New(Substitute),
    Repeat {
        flags: SubFlags,
        count: Option<usize>,
    },
}

/// Flags and count after `/pat/rep/` (or after `:&`): `&`, `c e g i I n p # l r`, a count.
pub(super) fn parse_sub_flags(text: &str) -> Result<(SubFlags, Option<usize>), String> {
    let mut flags = SubFlags::default();
    let mut count = None;
    let mut chars = text.trim().chars().peekable();
    let mut first = true;
    while let Some(flag) = chars.next() {
        match flag {
            '&' if first => flags.keep = true,
            'g' => flags.global = !flags.global,
            'i' => flags.ignore_case = Some(true),
            'I' => flags.ignore_case = Some(false),
            'n' => flags.count_only = true,
            'e' => flags.no_error = true,
            'c' => flags.confirm = true,
            'r' => flags.last_search = true,
            'p' | '#' | 'l' | ' ' | '\t' => {}
            digit if digit.is_ascii_digit() => {
                let mut number = String::from(digit);
                while let Some(next) = chars.peek().filter(|c| c.is_ascii_digit()) {
                    number.push(*next);
                    chars.next();
                }
                count = number.parse().ok();
            }
            other => return Err(format!("E488: Trailing characters: {other}")),
        }
        first = false;
    }
    Ok((flags, count))
}

/// Parse `/pat/rep/flags` (any delimiter). Without a delimiter the argument holds flags and a
/// count for a repeat (`:s`, `:s g`, `:&&`).
pub(super) fn parse_substitute(arg: &str) -> Result<SubCmd, String> {
    let Some(delim) = arg.chars().next() else {
        return Ok(SubCmd::Repeat {
            flags: SubFlags::default(),
            count: None,
        });
    };
    if delim.is_alphanumeric() || delim == '&' || delim.is_whitespace() {
        let (flags, count) = parse_sub_flags(arg)?;
        return Ok(SubCmd::Repeat { flags, count });
    }
    if delim == '\\' || delim == '"' || delim == '|' {
        return Err("E146: Regular expressions can't be delimited by letters".into());
    }
    let (pattern, rest) = split_delimited(&arg[delim.len_utf8()..], delim);
    // The replacement keeps its backslashes (`\1`, `\n`) except an escaped delimiter.
    let (replacement, flags) = split_delimited(rest, delim);
    let (flags, count) = parse_sub_flags(flags)?;
    Ok(SubCmd::New(Substitute {
        pattern,
        replacement,
        flags,
        count,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: &str) -> Parsed {
        parse(line).unwrap_or_else(|e| panic!("{line}: {e}"))
    }

    #[test]
    fn ranges_addresses_and_offsets() {
        assert_eq!(p("w").range, RangeSpec::None);
        assert_eq!(p("%s/a/b/").range, RangeSpec::All);
        let pair = p("2,5d");
        assert_eq!(pair.name, "delete");
        assert!(matches!(
            pair.range,
            RangeSpec::Pair(
                Address {
                    base: Base::Line(2),
                    offset: 0,
                    ..
                },
                Address {
                    base: Base::Line(5),
                    offset: 0,
                    ..
                },
                false
            )
        ));
        let rel = p(".+2,$-1y");
        assert!(matches!(
            rel.range,
            RangeSpec::Pair(
                Address {
                    base: Base::Current,
                    offset: 2,
                    ..
                },
                Address {
                    base: Base::Last,
                    offset: -1,
                    ..
                },
                false
            )
        ));
        assert!(matches!(
            p("'a,'bd").range,
            RangeSpec::Pair(
                Address {
                    base: Base::Mark('a'),
                    ..
                },
                Address {
                    base: Base::Mark('b'),
                    ..
                },
                false
            )
        ));
        let search = p("/foo/,/bar/d");
        assert!(matches!(
            search.range,
            RangeSpec::Pair(
                Address {
                    base: Base::Search { forward: true, .. },
                    ..
                },
                _,
                false
            )
        ));
        assert_eq!(p("12").name, "");
        assert_eq!(p("'<,'>s/a/b/").name, "substitute");
    }

    #[test]
    fn command_words_abbreviate_like_vim() {
        for (typed, name) in [
            ("w", "write"),
            ("wri", "write"),
            ("q", "quit"),
            ("q!", "quit"),
            ("wq", "wq"),
            ("x", "xit"),
            ("e", "edit"),
            ("s", "substitute"),
            ("se", "set"),
            ("noh", "nohlsearch"),
            ("sor", "sort"),
            ("g", "global"),
            ("norm", "normal"),
            ("pu", "put"),
            ("u", "undo"),
        ] {
            assert_eq!(p(typed).name, name, ":{typed}");
        }
        assert!(p("q!").bang && !p("q").bang);
        assert_eq!(
            parse("frobnicate").err().as_deref(),
            Some("E492: Not an editor command: frobnicate")
        );
    }

    fn sub(arg: &str) -> Substitute {
        match parse_substitute(arg) {
            Ok(SubCmd::New(sub)) => sub,
            other => panic!("{arg}: {other:?}"),
        }
    }

    #[test]
    fn substitute_arguments_use_any_delimiter_and_flags() {
        let first = sub("/foo/bar/gi");
        assert_eq!(
            (first.pattern.as_str(), first.replacement.as_str()),
            ("foo", "bar")
        );
        assert!(first.flags.global && first.flags.ignore_case == Some(true));
        let hash = sub("#a/b#c#");
        assert_eq!(
            (hash.pattern.as_str(), hash.replacement.as_str()),
            ("a/b", "c")
        );
        let esc = sub(r"/a\/b/x\1/");
        assert_eq!(
            (esc.pattern.as_str(), esc.replacement.as_str()),
            ("a/b", r"x\1")
        );
        assert_eq!(
            sub("/x/y").replacement,
            "y",
            "closing delimiter is optional"
        );
        let counted = sub("/a/b/g 3");
        assert_eq!((counted.flags.global, counted.count), (true, Some(3)));
        assert!(sub("/a/b/c").flags.confirm);
        assert!(parse_substitute("/a/b/z").is_err());
        assert!(
            parse_substitute("\\a\\b").is_err(),
            "a backslash cannot delimit"
        );
    }

    #[test]
    fn a_substitute_without_delimiter_repeats_with_new_flags() {
        assert_eq!(
            parse_substitute(""),
            Ok(SubCmd::Repeat {
                flags: SubFlags::default(),
                count: None
            })
        );
        let Ok(SubCmd::Repeat { flags, count }) = parse_substitute("&") else {
            panic!("not a repeat");
        };
        assert!(flags.keep && count.is_none());
        let Ok(SubCmd::Repeat { flags, count }) = parse_substitute("g 2") else {
            panic!("not a repeat");
        };
        assert!(flags.global && count == Some(2));
        assert_eq!(p("sg").name, "substitute");
        assert_eq!(p("sr").name, "substitute");
    }
}
