//! Dependency-free message formatting: `{name}` arguments and `{name, plural, one {…} other {…}}`.
//!
//! Inside a plural body `#` is the formatted count. English picks `one` for 1 and `other`
//! otherwise; Korean always picks `other`. A missing argument or a malformed template is an error
//! the catalog tests catch before a translator sees it.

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
                        if kind != "plural" {
                            return Err(FormatError::Malformed(format!(
                                "unknown formatter {kind:?}"
                            )));
                        }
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
    match language {
        Language::En if count == 1 => "one",
        Language::En | Language::Ko => "other",
    }
}

fn lookup<'a>(args: &'a [(&str, Arg<'a>)], name: &str) -> Option<Arg<'a>> {
    args.iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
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
                        if kind != "plural" {
                            return Err(FormatError::Malformed(format!(
                                "unknown formatter {kind:?}"
                            )));
                        }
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
