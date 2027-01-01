//! Code-line helpers shared by chat code blocks, the viewer and approvals: language labels, syntax highlighting runs, stable element keys.

use crate::state::Carry;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::mono_width;
use crate::view::theme::{
    accent, code_cmt, code_constant, code_control, code_fn, code_kw, code_num, code_str, code_text,
    code_type, code_variable, green, red, yellow,
};

mod colours;
mod highlight;
mod languages;

pub(in crate::view) use colours::{Table, arrived, begin_frame, block, diff, file, segments};
#[cfg(test)]
pub(in crate::view) use colours::{doom_next_worker, seen};

pub(in crate::view) use highlight::{highlight_code_line, highlight_with_carry};
pub(in crate::view) use languages::code_fence_language_label;
use languages::{
    allows_backtick, allows_single_quote, identifier_color, is_control_keyword, is_keyword_for,
    syntax_lang, uses_dash_comment, uses_hash_comment, uses_slash_block, uses_slash_comment,
};

pub(in crate::view) fn stable_key(prefix: &str, source: &str, lang: &str, seq: usize) -> String {
    stable_key_of(prefix, std::iter::once(source), lang, seq)
}

/// [`stable_key`] over a source made of several pieces: hashes their bytes back to back, so the
/// key equals `stable_key` of the pieces concatenated, without building that string.
pub(in crate::view) fn stable_key_of<'a>(
    prefix: &str,
    sources: impl IntoIterator<Item = &'a str>,
    lang: &str,
    seq: usize,
) -> String {
    let hash = sources.into_iter().fold(STABLE_KEY_SEED, |hash, source| {
        stable_key_feed(hash, source.bytes())
    });
    stable_key_from(prefix, hash, lang, seq)
}

/// Where [`stable_key`] starts, and the pieces it is made of: the state after the source can be
/// kept and fed only what a streaming source gained.
pub(in crate::view) const STABLE_KEY_SEED: u64 = 1469598103934665603;

pub(in crate::view) fn stable_key_feed(hash: u64, bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
    })
}

/// [`stable_key`] of a source whose bytes are already in `hash`.
pub(in crate::view) fn stable_key_from(prefix: &str, hash: u64, lang: &str, seq: usize) -> String {
    let hash = stable_key_feed(hash, lang.bytes().chain(seq.to_le_bytes()));
    format!("{prefix}.{hash:x}")
}

pub(in crate::view) fn code_line_el_sized(line: &str, lang: &str, size: f32, height: f32) -> El {
    code_line_el_carried(line, lang, Carry::None, size, height)
}

/// [`code_line_el_sized`] for a line that starts inside `carry`.
pub(in crate::view) fn code_line_el_carried(
    line: &str,
    lang: &str,
    carry: Carry,
    size: f32,
    height: f32,
) -> El {
    code_segments_el(highlight_with_carry(line, lang, carry), size, height)
}

/// A code row of already coloured pieces, side by side.
pub(in crate::view) fn code_segments_el(
    segments: Vec<(String, Color)>,
    size: f32,
    height: f32,
) -> El {
    let mut out = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .gap(0.0)
        .align(Align::Start);
    for (text, color) in segments {
        if text.is_empty() {
            continue;
        }
        let width = mono_width(&text, size) + 0.35;
        out = out.child(
            El::mono(text, size, color).size(Size::Fixed(width.max(1.0)), Size::Fixed(height)),
        );
    }
    out
}

/// Width `code_line_el_sized` lays `line` out at: the highlighted segments side by side.
pub(in crate::view) fn code_line_width(line: &str, lang: &str, size: f32) -> f32 {
    highlight_code_line(&lumen_core::visible::reveal(line), lang)
        .iter()
        .filter(|(text, _)| !text.is_empty())
        .map(|(text, _)| (mono_width(text, size) + 0.35).max(1.0))
        .sum()
}

/// X of every char boundary of a row of `segments` as [`code_segments_el`] draws it: each
/// segment starts where the ones before it end, their slack included, so a selection covers its
/// own chars.
pub(in crate::view) fn code_segment_boundaries(
    segments: &[(String, Color)],
    size: f32,
) -> Vec<f32> {
    let cell = mono_width("0", size);
    let mut out = vec![0.0];
    let mut left = 0.0;
    for (text, _) in segments {
        if text.is_empty() {
            continue;
        }
        let ascii = text.is_ascii();
        let mut end = 0;
        for ch in text.chars() {
            end += ch.len_utf8();
            out.push(
                left + if ascii {
                    cell * end as f32
                } else {
                    mono_width(&text[..end], size)
                },
            );
        }
        left += (mono_width(text, size) + 0.35).max(1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(segments: &[(String, Color)]) -> String {
        segments.iter().map(|(text, _)| text.as_str()).collect()
    }

    fn has_color(segments: &[(String, Color)], text_part: &str, color: Color) -> bool {
        segments
            .iter()
            .any(|(text, c)| text.contains(text_part) && *c == color)
    }

    #[test]
    fn twenty_languages_keep_every_character_and_tint_comments_keywords_strings_numbers() {
        let cases: &[(&str, &str)] = &[
            ("rust", "fn f<'a>(x: &'a str) -> u32 { 42 } // note"),
            ("typescript", "const x: string = \"hi\"; // note"),
            ("javascript", "let n = 12; /* block */ return n;"),
            ("python", "def f(x):\n"),
            ("go", "package main // note"),
            ("json", "{\"a\": true, \"n\": 1}"),
            ("toml", "key = \"v\" # note"),
            ("yaml", "flag: true # note"),
            ("sql", "SELECT * FROM t -- note"),
            ("lua", "local x = 1 -- note"),
            ("shell", "echo \"$x\" # note"),
            ("ruby", "def f; \"s\"; end"),
            ("c", "int main() { return 0; } // note"),
            ("cpp", "auto x = 1; /* note */"),
            ("java", "public class A { int x = 1; } // note"),
            ("kotlin", "fun main() { val x = 1 }"),
            ("swift", "let x = \"s\" // note"),
            ("csharp", "var x = 1; // note"),
            ("php", "$x = 1; // note"),
            ("haskell", "main = putStrLn \"hi\" -- note"),
            ("html", "<!-- note --><div class=\"x\">1</div>"),
            ("ini", "[sec]; note"),
        ];
        for (lang, line) in cases {
            let segments = highlight_code_line(line, lang);
            assert_eq!(
                joined(&segments),
                *line,
                "{lang} round-trips every character"
            );
            assert!(
                segments.iter().all(|(text, _)| !text.is_empty()),
                "{lang} emits no empty segment"
            );
        }
        let comment = code_cmt();
        let kw = code_kw();
        for (lang, line, part) in [
            ("rust", "fn f() {} // note", "// note"),
            ("typescript", "const x = 1; // note", "// note"),
            ("python", "def f(): pass # note", "# note"),
            ("go", "package main // note", "// note"),
            ("sql", "SELECT * FROM t -- note", "-- note"),
            ("lua", "local x = 1 -- note", "-- note"),
            ("shell", "echo \"$x\" # note", "# note"),
            ("haskell", "main = putStrLn \"hi\" -- note", "-- note"),
            ("html", "<!-- note --><div>1</div>", "<!-- note -->"),
            ("ini", "[sec]; note", "; note"),
        ] {
            let segments = highlight_code_line(line, lang);
            assert!(has_color(&segments, part, comment), "{lang}: {segments:?}");
        }
        for (lang, line, part) in [
            ("rust", "fn f() {}", "fn"),
            ("typescript", "const x = 1;", "const"),
            ("python", "def f(): pass", "pass"),
            ("go", "package main", "package"),
            ("json", "{\"a\": true}", "true"),
            ("sql", "SELECT * FROM t", "SELECT"),
            ("lua", "local x = 1", "local"),
            ("ruby", "def f; end", "def"),
            ("c", "int main() {}", "int"),
            ("kotlin", "fun main() {}", "fun"),
            ("csharp", "var x = 1;", "var"),
            ("php", "$x = null;", "null"),
        ] {
            let segments = highlight_code_line(line, lang);
            assert!(has_color(&segments, part, kw), "{lang}: {segments:?}");
        }
        let str_color = code_str();
        let num_color = code_num();
        assert!(has_color(
            &highlight_code_line("let s = \"x\";", "rust"),
            "\"x\"",
            str_color
        ));
        assert!(has_color(
            &highlight_code_line("let n = 42;", "rust"),
            "42",
            num_color
        ));
    }

    #[test]
    fn rust_lifetimes_are_not_swallowed_as_strings() {
        let line = "fn f<'a>(x: &'a str) -> &'a str";
        let segments = highlight_code_line(line, "rust");
        assert_eq!(joined(&segments), line);
        assert!(
            !has_color(&segments, "'a>(x", code_str()),
            "lifetime must not start a string: {segments:?}"
        );
        assert!(
            has_color(&segments, "fn", code_kw()),
            "keywords after lifetimes still highlight: {segments:?}"
        );
        let char_line = "let c = 'x';";
        let chars = highlight_code_line(char_line, "rust");
        assert!(has_color(&chars, "'x'", code_str()), "{chars:?}");
    }

    #[test]
    fn markdown_headings_and_inline_code_colour() {
        let heading = highlight_code_line("# Title", "markdown");
        assert_eq!(joined(&heading), "# Title");
        assert!(has_color(&heading, "#", code_kw()));
        let code = highlight_code_line("use `foo` now", "markdown");
        assert!(has_color(&code, "`foo`", code_str()));
        let plain = highlight_code_line("x = 'unterminated", "plaintext");
        assert_eq!(joined(&plain), "x = 'unterminated");
    }
}
