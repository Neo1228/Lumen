//! Dependency-free message formatting: `{name}` arguments, `{name, plural, one {…} other {…}}`
//! and `{name, josa, after-consonant, after-vowel}` particles.
//!
//! Inside a plural body `#` is the formatted count. English picks `one` for 1 and `other`
//! otherwise; Korean always picks `other`. A `josa` block attaches the particle that matches the
//! last syllable of the rendered argument: the first particle after a final consonant (받침) and
//! the second after a vowel, with a final ㄹ taking `로` in the `으로`/`로` pair. A missing
//! argument or a malformed template is an error the catalog tests catch before a translator sees
//! it.

use super::Language;
use super::numbers::format_number;

/// A value passed to a message template.
#[derive(Clone, Copy, Debug)]
pub enum Arg<'a> {
    /// Verbatim text (paths, names, tool output).
    Str(&'a str),
    /// A count with locale-aware grouping.
    Usize(usize),
    /// A signed integer with locale-aware grouping.
    I64(i64),
    /// A decimal with a fixed number of fraction digits.
    Float(f64, u8),
}

impl Arg<'_> {
    fn text(self, language: Language) -> String {
        match self {
            Self::Str(text) => text.to_owned(),
            Self::Usize(n) => format_number(language, i64::try_from(n).unwrap_or(i64::MAX)),
            Self::I64(n) => format_number(language, n),
            Self::Float(value, decimals) => {
                super::numbers::format_float(language, value, usize::from(decimals))
            }
        }
    }

    fn count(self) -> Option<i64> {
        match self {
            Self::Usize(n) => Some(i64::try_from(n).unwrap_or(i64::MAX)),
            Self::I64(n) => Some(n),
            Self::Float(value, _) => Some(value as i64),
            Self::Str(text) => text.trim().parse().ok(),
        }
    }
}

/// Why a template or its arguments could not be rendered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// The template names an argument that was not passed.
    MissingArgument(String),
    /// A plural block named an argument whose value is not a number.
    NotANumber(String),
    /// A brace was not closed, or an expression was empty or malformed.
    Malformed(String),
    /// A plural block has no `other` form.
    MissingOther(String),
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingArgument(name) => write!(f, "missing argument {{{name}}}"),
            Self::NotANumber(name) => write!(f, "argument {{{name}}} is not a number"),
            Self::Malformed(what) => write!(f, "malformed template: {what}"),
            Self::MissingOther(name) => write!(f, "plural {{{name}}} has no other form"),
        }
    }
}

impl std::error::Error for FormatError {}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl<'a> Parser<'a> {
    fn new(template: &'a str) -> Self {
        Self {
            chars: template.chars().peekable(),
        }
    }

    fn skip_spaces(&mut self) {
        while matches!(self.chars.peek(), Some(c) if c.is_whitespace()) {
            self.chars.next();
        }
    }

    /// Read an identifier up to a delimiter. Unknown characters are kept so a message stays
    /// readable when it uses punctuation in a name.
    fn name(&mut self, stops: &[char]) -> String {
        let mut name = String::new();
        while let Some(&c) = self.chars.peek() {
            if stops.contains(&c) {
                break;
            }
            name.push(c);
            self.chars.next();
        }
        name.trim().to_owned()
    }
}

/// Render `template` in `language` with `args`, replacing `#` inside a plural body with the
/// formatted count.
pub fn render(
    language: Language,
    template: &str,
    args: &[(&str, Arg<'_>)],
) -> Result<String, FormatError> {
    let mut parser = Parser::new(template);
    let mut out = String::new();
    render_into(language, &mut parser, args, None, false, &mut out)?;
    Ok(out)
}

fn render_into(
    language: Language,
    parser: &mut Parser<'_>,
    args: &[(&str, Arg<'_>)],
    plural: Option<(&str, i64)>,
    stop_at_brace: bool,
    out: &mut String,
) -> Result<(), FormatError> {
    while let Some(c) = parser.chars.next() {
        match c {
            '}' if stop_at_brace => return Ok(()),
            '}' => return Err(FormatError::Malformed("unexpected }".to_owned())),
            '#' if plural.is_some() => {
                if let Some((_, count)) = plural {
                    out.push_str(&format_number(language, count));
                }
            }
            '{' => {
                let name = parser.name(&[',', '}']);
                match parser.chars.next() {
                    Some('}') => {
                        if name.is_empty() {
                            return Err(FormatError::Malformed("empty argument".to_owned()));
                        }
                        let value = lookup(args, &name)
                            .ok_or_else(|| FormatError::MissingArgument(name.clone()))?;
                        out.push_str(&value.text(language));
                    }
                    Some(',') => {
                        let kind = parser.name(&[',', '}']);
                        match kind.as_str() {
                            "plural" => {
                                match parser.chars.next() {
                                    Some(',') => {}
                                    _ => {
                                        return Err(FormatError::Malformed(format!(
                                            "plural {{{name}}} needs selectors"
                                        )));
                                    }
                                }
                                let value = lookup(args, &name)
                                    .ok_or_else(|| FormatError::MissingArgument(name.clone()))?;
                                let count = value
                                    .count()
                                    .ok_or_else(|| FormatError::NotANumber(name.clone()))?;
                                let want = plural_category(language, count);
                                render_plural(language, parser, args, &name, count, want, out)?;
                            }
                            "josa" => {
                                let value = lookup(args, &name)
                                    .ok_or_else(|| FormatError::MissingArgument(name.clone()))?;
                                let word = value.text(language);
                                let particles = parse_josa(parser, &name)?;
                                out.push_str(&attach_particle(&word, &particles.0, &particles.1));
                            }
                            _ => {
                                return Err(FormatError::Malformed(format!(
                                    "unknown formatter {kind:?}"
                                )));
                            }
                        }
                    }
                    _ => {
                        return Err(FormatError::Malformed(format!(
                            "unclosed argument {{{name}"
                        )));
                    }
                }
            }
            other => out.push(other),
        }
    }
    if stop_at_brace {
        return Err(FormatError::Malformed("unclosed brace".to_owned()));
    }
    Ok(())
}

/// Parse the selector list of a plural block, rendering `want` and discarding the rest.
fn render_plural(
    language: Language,
    parser: &mut Parser<'_>,
    args: &[(&str, Arg<'_>)],
    name: &str,
    count: i64,
    want: &str,
    out: &mut String,
) -> Result<(), FormatError> {
    let mut chosen: Option<String> = None;
    let mut other: Option<String> = None;
    let mut has_other = false;
    loop {
        parser.skip_spaces();
        match parser.chars.peek() {
            Some('}') => {
                parser.chars.next();
                break;
            }
            Some(',') => {
                parser.chars.next();
                continue;
            }
            Some(_) => {}
            None => {
                return Err(FormatError::Malformed(format!(
                    "unclosed plural {{{name}}}"
                )));
            }
        }
        let selector = parser.name(&['{', ' ', '\t', '\n', '\r', ',', '}']);
        if selector.is_empty() {
            return Err(FormatError::Malformed(format!(
                "empty plural selector in {{{name}}}"
            )));
        }
        parser.skip_spaces();
        if parser.chars.next() != Some('{') {
            return Err(FormatError::Malformed(format!(
                "plural selector {selector:?} needs a body"
            )));
        }
        let mut body = String::new();
        render_into(language, parser, args, Some((name, count)), true, &mut body)?;
        if selector == "other" {
            has_other = true;
            other = Some(body);
        } else if selector == want {
            chosen = Some(body);
        }
    }
    if !has_other {
        return Err(FormatError::MissingOther(name.to_owned()));
    }
    let body = match chosen.or(other) {
        Some(body) => body,
        None => return Err(FormatError::MissingOther(name.to_owned())),
    };
    out.push_str(&body);
    Ok(())
}

fn plural_category(language: Language, count: i64) -> &'static str {
    language.plural_rule().category(count)
}

/// Parse `{name, josa, after-consonant, after-vowel}` selectors; the two particles are
/// attached directly to the rendered value according to the value's last syllable.
fn parse_josa(parser: &mut Parser<'_>, name: &str) -> Result<(String, String), FormatError> {
    if parser.chars.next() != Some(',') {
        return Err(FormatError::Malformed(format!(
            "josa {{{name}}} needs two particles"
        )));
    }
    let after_consonant = parser.name(&[',', '}']).trim().to_owned();
    if parser.chars.next() != Some(',') {
        return Err(FormatError::Malformed(format!(
            "josa {{{name}}} needs two particles"
        )));
    }
    let after_vowel = parser.name(&['}']).trim().to_owned();
    if parser.chars.next() != Some('}') {
        return Err(FormatError::Malformed(format!("unclosed josa {{{name}}}")));
    }
    if after_consonant.is_empty() || after_vowel.is_empty() {
        return Err(FormatError::Malformed(format!(
            "empty josa particle in {{{name}}}"
        )));
    }
    Ok((after_consonant, after_vowel))
}

/// Whether a rendered value ends in a final consonant, and whether that consonant is ㄹ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ending {
    batchim: bool,
    rieul: bool,
}

fn ending_of(text: &str) -> Ending {
    let trimmed = text.trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, ')' | ']' | '}' | '"' | '\'' | '”' | '’' | '`')
    });
    let Some(ch) = trimmed.chars().last() else {
        return Ending {
            batchim: false,
            rieul: false,
        };
    };
    let code = u32::from(ch);
    if (0xAC00..=0xD7A3).contains(&code) {
        let final_index = (code - 0xAC00) % 28;
        return Ending {
            batchim: final_index != 0,
            rieul: final_index == 8,
        };
    }
    if ch.is_ascii_digit() {
        let batchim = matches!(ch, '0' | '1' | '3' | '6' | '7' | '8');
        return Ending {
            batchim,
            rieul: matches!(ch, '1' | '7' | '8'),
        };
    }
    if ch.is_ascii_alphabetic() {
        // Loanwords end in the sound of the last letter: l, m, n and ng carry a final
        // consonant; every other letter takes a vowel (request is read 리퀘스트, cargo 카고).
        let lower = ch.to_ascii_lowercase();
        let ng = lower == 'g' && trimmed.to_ascii_lowercase().ends_with("ng");
        return Ending {
            batchim: matches!(lower, 'l' | 'm' | 'n') || ng,
            rieul: lower == 'l',
        };
    }
    Ending {
        batchim: false,
        rieul: false,
    }
}

/// Join a word and the matching Korean particle: `after_consonant` follows a final consonant
/// (받침) and `after_vowel` follows a vowel. For the `으로`/`로` pair a final ㄹ takes `로`.
/// Non-Hangul endings use the pronunciation of the final digit or Latin letter (l, m, n and ng end in a consonant); an empty or
/// symbol-only value takes the vowel form.
pub fn attach_particle(word: &str, after_consonant: &str, after_vowel: &str) -> String {
    let ending = ending_of(word);
    let particle = if after_consonant == "으로" && after_vowel == "로" && ending.rieul {
        after_vowel
    } else if ending.batchim {
        after_consonant
    } else {
        after_vowel
    };
    format!("{word}{particle}")
}
fn lookup<'a>(args: &'a [(&str, Arg<'a>)], name: &str) -> Option<Arg<'a>> {
    args.iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

/// The selector lists of every plural block in a template, in source order.
///
/// Catalog validation checks that a translated plural supplies every category its language's
/// CLDR rule can select, and that `other` is always present.
pub fn plural_selectors(template: &str) -> Result<Vec<Vec<String>>, FormatError> {
    let mut parser = Parser::new(template);
    let mut blocks = Vec::new();
    collect_plural_selectors(&mut parser, &mut blocks, false)?;
    Ok(blocks)
}

fn collect_plural_selectors(
    parser: &mut Parser<'_>,
    blocks: &mut Vec<Vec<String>>,
    stop_at_brace: bool,
) -> Result<(), FormatError> {
    while let Some(c) = parser.chars.next() {
        match c {
            '}' if stop_at_brace => return Ok(()),
            '}' => return Err(FormatError::Malformed("unexpected }".to_owned())),
            '{' => {
                let name = parser.name(&[',', '}']);
                if name.is_empty() {
                    return Err(FormatError::Malformed("empty argument".to_owned()));
                }
                match parser.chars.next() {
                    Some('}') => {}
                    Some(',') => {
                        let kind = parser.name(&[',', '}']);
                        match kind.as_str() {
                            "josa" => {
                                let _ = parse_josa(parser, &name)?;
                            }
                            "plural" => {
                                if parser.chars.next() != Some(',') {
                                    return Err(FormatError::Malformed(format!(
                                        "plural {{{name}}} needs selectors"
                                    )));
                                }
                                let mut selectors = Vec::new();
                                let mut has_other = false;
                                loop {
                                    parser.skip_spaces();
                                    match parser.chars.peek() {
                                        Some('}') => {
                                            parser.chars.next();
                                            break;
                                        }
                                        Some(',') => {
                                            parser.chars.next();
                                            continue;
                                        }
                                        Some(_) => {}
                                        None => {
                                            return Err(FormatError::Malformed(format!(
                                                "unclosed plural {{{name}}}"
                                            )));
                                        }
                                    }
                                    let selector =
                                        parser.name(&['{', ' ', '\t', '\n', '\r', ',', '}']);
                                    if selector.is_empty() {
                                        return Err(FormatError::Malformed(format!(
                                            "empty plural selector in {{{name}}}"
                                        )));
                                    }
                                    parser.skip_spaces();
                                    if parser.chars.next() != Some('{') {
                                        return Err(FormatError::Malformed(format!(
                                            "plural selector {selector:?} needs a body"
                                        )));
                                    }
                                    if selector == "other" {
                                        has_other = true;
                                    }
                                    selectors.push(selector);
                                    collect_plural_selectors(parser, blocks, true)?;
                                }
                                if !has_other {
                                    return Err(FormatError::MissingOther(name));
                                }
                                blocks.push(selectors);
                            }
                            _ => {
                                return Err(FormatError::Malformed(format!(
                                    "unknown formatter {kind:?}"
                                )));
                            }
                        }
                    }
                    _ => {
                        return Err(FormatError::Malformed(format!(
                            "unclosed argument {{{name}"
                        )));
                    }
                }
            }
            _ => {}
        }
    }
    if stop_at_brace {
        return Err(FormatError::Malformed("unclosed brace".to_owned()));
    }
    Ok(())
}

/// The argument names a template reads, in first-seen order, or a syntax error.
/// Catalog validation compares the source and translated lists so a translation cannot drop or
/// rename an argument.
pub fn argument_names(template: &str) -> Result<Vec<String>, FormatError> {
    let mut parser = Parser::new(template);
    let mut names = Vec::new();
    collect_args(&mut parser, &mut names, false)?;
    Ok(names)
}

fn collect_args(
    parser: &mut Parser<'_>,
    names: &mut Vec<String>,
    stop_at_brace: bool,
) -> Result<(), FormatError> {
    while let Some(c) = parser.chars.next() {
        match c {
            '}' if stop_at_brace => return Ok(()),
            '}' => return Err(FormatError::Malformed("unexpected }".to_owned())),
            '{' => {
                let name = parser.name(&[',', '}']);
                if name.is_empty() {
                    return Err(FormatError::Malformed("empty argument".to_owned()));
                }
                if !names.contains(&name) {
                    names.push(name.clone());
                }
                match parser.chars.next() {
                    Some('}') => {}
                    Some(',') => {
                        let kind = parser.name(&[',', '}']);
                        match kind.as_str() {
                            "josa" => {
                                let _ = parse_josa(parser, &name)?;
                            }
                            "plural" => {
                                if parser.chars.next() != Some(',') {
                                    return Err(FormatError::Malformed(format!(
                                        "plural {{{name}}} needs selectors"
                                    )));
                                }
                                let mut has_other = false;
                                loop {
                                    parser.skip_spaces();
                                    match parser.chars.peek() {
                                        Some('}') => {
                                            parser.chars.next();
                                            break;
                                        }
                                        Some(',') => {
                                            parser.chars.next();
                                            continue;
                                        }
                                        Some(_) => {}
                                        None => {
                                            return Err(FormatError::Malformed(format!(
                                                "unclosed plural {{{name}}}"
                                            )));
                                        }
                                    }
                                    let selector =
                                        parser.name(&['{', ' ', '\t', '\n', '\r', ',', '}']);
                                    if selector.is_empty() {
                                        return Err(FormatError::Malformed(format!(
                                            "empty plural selector in {{{name}}}"
                                        )));
                                    }
                                    parser.skip_spaces();
                                    if parser.chars.next() != Some('{') {
                                        return Err(FormatError::Malformed(format!(
                                            "plural selector {selector:?} needs a body"
                                        )));
                                    }
                                    if selector == "other" {
                                        has_other = true;
                                    }
                                    collect_args(parser, names, true)?;
                                }
                                if !has_other {
                                    return Err(FormatError::MissingOther(name));
                                }
                            }
                            _ => {
                                return Err(FormatError::Malformed(format!(
                                    "unknown formatter {kind:?}"
                                )));
                            }
                        }
                    }
                    _ => {
                        return Err(FormatError::Malformed(format!(
                            "unclosed argument {{{name}"
                        )));
                    }
                }
            }
            _ => {}
        }
    }
    if stop_at_brace {
        return Err(FormatError::Malformed("unclosed brace".to_owned()));
    }
    Ok(())
}
