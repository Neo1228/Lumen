//! Pseudo-localization: an automatic fake translation of the English source, for finding
//! hard-coded strings and truncated layouts without a translator.
//!
//! Every catalog message is wrapped in brackets, its letters get accents and its length grows by
//! about 35%. Text on screen without brackets did not come from the catalog; a missing closing
//! bracket is truncated text; two bracket pairs in one sentence are a concatenation. The switch
//! is the environment variable [`PSEUDO_ENV`]; nothing in the interface offers it.
//!
//! The technique is the usual one (accents, delimiters, about 40% expansion), as in Android's
//! `en-XA` pseudolocale.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::LazyLock;

/// Set this environment variable to `1` to start with every catalog message pseudo-localized.
pub const PSEUDO_ENV: &str = "LUMEN_PSEUDO_LOCALE";

/// Extra length of a long message, in percent of its literal text.
const EXPANSION_PERCENT: usize = 35;

/// Unaccented filler, as in Android's `en-XA`: words give a layout somewhere to wrap.
const FILLER: &str = "one two three four five six seven eight nine ten ";

/// Words the per-OS key renaming looks for after translation; accenting them would hide them.
const KEY_WORDS: [&str; 2] = ["Cmd", "Ctrl"];

/// The pseudo-localized form of an English `template`. Placeholders, plural selectors and
/// formatter names are copied unchanged, so the result takes the same arguments.
pub fn pseudolocalize(template: &str) -> String {
    let mut out = String::with_capacity(template.len() * 2);
    out.push('[');
    let literal = accent(template, &mut out);
    // The brackets and the space before the filler count towards the expansion.
    let extra = (literal * EXPANSION_PERCENT).div_ceil(100);
    if let Some(filler) = extra.checked_sub(3).filter(|&len| len > 0) {
        out.push(' ');
        out.extend(FILLER.chars().cycle().take(filler));
    }
    out.push(']');
    out
}

/// Accent the literal text of `template` into `out` and return how many literal characters it
/// shows. A plural block counts its longest form.
fn accent(template: &str, out: &mut String) -> usize {
    let mut rest = template;
    let mut literal = 0;
    while let Some(open) = rest.find('{') {
        let (text, block) = rest.split_at(open);
        literal += accent_text(text, out);
        let (block, tail) = split_block(block);
        literal += accent_block(block, out);
        rest = tail;
    }
    literal + accent_text(rest, out)
}

/// Split `text`, which starts with `{`, after the matching `}`. An unbalanced brace keeps the
/// whole text in the block.
fn split_block(text: &str) -> (&str, &str) {
    let mut depth = 0usize;
    for (at, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return text.split_at(at + 1);
                }
            }
            _ => {}
        }
    }
    (text, "")
}

/// Copy one `{…}` block. Only the bodies of a plural hold text for the reader; `{name}` and
/// `{name, josa, …}` stay exactly as written.
fn accent_block(block: &str, out: &mut String) -> usize {
    let inner = block
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'));
    let plural = inner.filter(|inner| {
        inner
            .split_once(',')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with("plural"))
    });
    let Some(mut rest) = plural else {
        out.push_str(block);
        return 0;
    };
    out.push('{');
    let mut longest = 0;
    while let Some(open) = rest.find('{') {
        let (selector, body) = rest.split_at(open);
        out.push_str(selector);
        let (body, tail) = split_block(body);
        match body.strip_prefix('{').and_then(|b| b.strip_suffix('}')) {
            Some(text) => {
                out.push('{');
                longest = longest.max(accent(text, out));
                out.push('}');
            }
            None => out.push_str(body),
        }
        rest = tail;
    }
    out.push_str(rest);
    out.push('}');
    longest
}

/// Accent plain text, keeping [`KEY_WORDS`], and return its length in characters.
fn accent_text(text: &str, out: &mut String) -> usize {
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(word) = KEY_WORDS.iter().find(|word| rest.starts_with(**word)) {
            out.push_str(word);
            rest = &rest[word.len()..];
            continue;
        }
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            out.push(accented(ch));
        }
        rest = chars.as_str();
    }
    text.chars().count()
}

/// The accented look-alike of a Latin letter, from Latin-1 and Latin Extended-A, which the
/// bundled fonts cover.
fn accented(ch: char) -> char {
    match ch {
        'a' => 'á',
        'c' => 'ç',
        'd' => 'đ',
        'e' => 'é',
        'g' => 'ĝ',
        'h' => 'ĥ',
        'i' => 'í',
        'j' => 'ĵ',
        'k' => 'ķ',
        'l' => 'ļ',
        'n' => 'ñ',
        'o' => 'ö',
        'r' => 'ŕ',
        's' => 'š',
        't' => 'ţ',
        'u' => 'ü',
        'w' => 'ŵ',
        'y' => 'ý',
        'z' => 'ž',
        'A' => 'Å',
        'C' => 'Ç',
        'D' => 'Đ',
        'E' => 'É',
        'G' => 'Ĝ',
        'H' => 'Ĥ',
        'I' => 'Í',
        'J' => 'Ĵ',
        'K' => 'Ķ',
        'L' => 'Ļ',
        'N' => 'Ñ',
        'O' => 'Ö',
        'R' => 'Ŕ',
        'S' => 'Š',
        'T' => 'Ţ',
        'U' => 'Ü',
        'W' => 'Ŵ',
        'Y' => 'Ý',
        'Z' => 'Ž',
        other => other,
    }
}

fn switched_on(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

/// Whether this process started with [`PSEUDO_ENV`] set, read once.
pub(crate) fn enabled() -> bool {
    #[allow(
        clippy::disallowed_methods,
        reason = "a developer switch given on the command line; this crate has no login-shell overlay"
    )]
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| switched_on(std::env::var_os(PSEUDO_ENV).as_deref()));
    *ENABLED
}

/// The pseudo-localized template of message `id`, built for the whole catalog on first use.
pub(crate) fn template(id: &str, source: &'static str) -> &'static str {
    static PSEUDO: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
        super::catalog::catalog()
            .iter()
            .map(|message| (message.id, pseudolocalize(message.source)))
            .collect()
    });
    PSEUDO.get(id).map_or(source, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Arg, Language, argument_names, catalog, plural_selectors, render};

    #[test]
    fn every_message_keeps_its_placeholders() {
        for message in catalog() {
            let pseudo = template(message.id, message.source);
            assert_eq!(pseudo, pseudolocalize(message.source), "{}", message.id);
            assert!(
                pseudo.starts_with('[') && pseudo.ends_with(']'),
                "{}: {pseudo}",
                message.id
            );
            assert_eq!(
                argument_names(pseudo),
                argument_names(message.source),
                "{}: {pseudo}",
                message.id
            );
            assert_eq!(
                plural_selectors(pseudo),
                plural_selectors(message.source),
                "{}: {pseudo}",
                message.id
            );
            let names = argument_names(message.source).unwrap_or_default();
            for count in [1, 2] {
                let args: Vec<(&str, Arg<'_>)> = names
                    .iter()
                    .map(|name| (name.as_str(), Arg::Usize(count)))
                    .collect();
                assert!(
                    render(Language::En, pseudo, &args).is_ok(),
                    "{}: {pseudo}",
                    message.id
                );
            }
        }
    }

    #[test]
    fn text_is_accented_bracketed_and_longer() {
        assert_eq!(pseudolocalize("Save"), "[Šávé]");
        let source = "Check the configured release feed for a newer version of the application.";
        let pseudo = pseudolocalize(source);
        let growth = (pseudo.chars().count() - source.chars().count()) * 100 / source.len();
        assert!((30..=40).contains(&growth), "{growth}%: {pseudo}");
        assert!(!pseudo.contains("release"), "{pseudo}");
    }

    #[test]
    fn placeholders_selectors_and_key_names_stay_as_written() {
        let source = "{n, plural, one {# file in {path}} other {# files}} · Cmd+K";
        let pseudo = pseudolocalize(source);
        assert!(
            pseudo.starts_with("[{n, plural, one {# fíļé íñ {path}} other {# fíļéš}} · Cmd+"),
            "{pseudo}"
        );
        assert_eq!(
            pseudolocalize("{name, josa, 이, 가} {settings_a}"),
            "[{name, josa, 이, 가} {settings_a}]"
        );
        // A malformed template is copied, not cut.
        assert!(pseudolocalize("open {path").starts_with("[öpéñ {path"));
    }

    #[test]
    fn only_the_value_one_switches_it_on() {
        assert!(switched_on(Some(OsStr::new("1"))));
        for value in [None, Some(""), Some("0"), Some("true")] {
            assert!(!switched_on(value.map(OsStr::new)), "{value:?}");
        }
    }
}
