//! Differential tests: the incremental wrap helpers must equal the original one-shot algorithms
//! (kept here verbatim as the reference) for every input, bit for bit.
use super::*;

fn reference_inline_width(text: &str, size: f32) -> f32 {
    let mono_size = (size * (12.0 / 13.0)).round();
    let mut width = 0.0;
    for span in inline_spans(text) {
        if span.mono {
            width += (mono_width(&span.text, mono_size) + 12.0).ceil();
        } else {
            width += text_width(&span.text, size, span.bold) + 0.6;
        }
    }
    width
}

fn reference_split_words(logical: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut mono = false;
    for ch in logical.chars() {
        if ch == '`' {
            mono = !mono;
            current.push(ch);
            continue;
        }
        if ch.is_whitespace() && !mono {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn reference_wrap_inline(text: &str, size: f32, width: f32, hard_w: f32) -> Vec<String> {
    let soft = width.max(size * 2.0);
    let hard = hard_w.max(soft);
    let mut lines = Vec::new();
    for logical in text.lines() {
        if logical.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in reference_split_words(logical) {
            let candidate = if current.is_empty() {
                word.clone()
            } else {
                format!("{current} {word}")
            };
            if reference_inline_width(&candidate, size) <= soft {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if reference_inline_width(&word, size) <= hard {
                current = word;
                continue;
            }
            let mut chunks = styled_word_chunks(&word, size, hard);
            if let Some(last) = chunks.pop() {
                lines.extend(chunks);
                current = last;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// `styled_word_chunks` before it grew its candidate in place (a fresh clone per atom).
fn reference_styled_word_chunks(word: &str, size: f32, max_w: f32) -> Vec<String> {
    use crate::view::chat::inline::atoms_to_raw;
    let mut atoms: Vec<(char, bool, bool)> = Vec::new();
    for span in inline_spans(word) {
        for ch in span.text.chars() {
            atoms.push((ch, span.mono, span.bold));
        }
    }
    let mut chunks: Vec<String> = Vec::new();
    let mut current: Vec<(char, bool, bool)> = Vec::new();
    for atom in atoms {
        let mut candidate = current.clone();
        candidate.push(atom);
        let raw = atoms_to_raw(&candidate);
        if !current.is_empty() && reference_inline_width(&raw, size) > max_w {
            chunks.push(atoms_to_raw(&current));
            current = vec![atom];
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        chunks.push(atoms_to_raw(&current));
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

#[test]
fn styled_word_chunks_match_the_cloning_reference() {
    let words = [
        "",
        "x",
        "supercalifragilisticexpialidocious_and_then_some_more_letters",
        "https://example.invalid/a/very/long/path/that/never/breaks/anywhere?query=1&other=2",
        "`code_span_that_is_quite_long_and_unbroken_by_spaces_at_all`",
        "**bold_and_long_unbroken_run_of_letters_without_any_break**tail",
        "pre`mono_inside_of_a_word_with_more_text`post_and_more_plain_text_here",
    ];
    for word in words {
        for max_w in [20.0, 60.0, 140.0, 400.0] {
            assert_eq!(
                styled_word_chunks(word, 13.0, max_w),
                reference_styled_word_chunks(word, 13.0, max_w),
                "{word:?} at {max_w}"
            );
        }
    }
}

fn reference_wrap_to_width(text: &str, size: f32, width: f32, bold: bool) -> Vec<String> {
    let limit = width.max(size * 2.0);
    let mut lines = Vec::new();
    for logical in text.lines() {
        if logical.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in logical.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if text_width(&candidate, size, bold) <= limit {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if text_width(word, size, bold) <= limit {
                current = word.to_owned();
                continue;
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut next = chunk.clone();
                next.push(ch);
                if !chunk.is_empty() && text_width(&next, size, bold) > limit {
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(ch);
            }
            current = chunk;
        }
        if !current.is_empty() || logical.trim().is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Tiny deterministic generator (no dev-dependency).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[(self.next() as usize) % items.len()]
    }
}

const FRAGMENTS: &[&str] = &[
    "a",
    "bc",
    "word",
    "Wide",
    "iii",
    "é",
    "한글",
    " ",
    " ",
    "  ",
    "`",
    "``",
    "**",
    "*",
    "***",
    "`code`",
    "`two words`",
    "**bold**",
    "*",
    "x*y",
    "path/to/file.rs",
    "https://example.com/a/very/long/url/that/never/ends/by/itself",
    "\u{1F600}",
];

fn random_text(rng: &mut Lcg, pieces: usize, with_newlines: bool) -> String {
    let mut out = String::new();
    for _ in 0..pieces {
        out.push_str(rng.pick(FRAGMENTS));
        if with_newlines && rng.next().is_multiple_of(13) {
            out.push('\n');
        }
    }
    out
}

#[test]
fn inline_scanner_width_equals_one_shot_parse_for_any_split() {
    let mut rng = Lcg(7);
    for case in 0..400 {
        let text = random_text(&mut rng, 1 + (case % 9), false);
        for size in [13.0_f32, 12.0] {
            let reference = reference_inline_width(&text, size);
            assert_eq!(
                inline_line_width(&text, size).to_bits(),
                reference.to_bits(),
                "one-shot {text:?}"
            );
            // Feed in two random-length chunks cut on char boundaries.
            let cut = text
                .char_indices()
                .map(|(at, _)| at)
                .nth((rng.next() as usize) % (text.chars().count() + 1))
                .unwrap_or(text.len());
            let mut scanner = InlineScanner::new(size);
            scanner.feed(&text[..cut]);
            scanner.feed(&text[cut..]);
            assert_eq!(
                scanner.width().to_bits(),
                reference.to_bits(),
                "split at {cut} of {text:?}"
            );
        }
    }
}

#[test]
fn split_inline_words_matches_the_char_loop() {
    let mut rng = Lcg(11);
    for case in 0..400 {
        let text = random_text(&mut rng, 1 + (case % 10), false);
        assert_eq!(
            split_inline_words(&text),
            reference_split_words(&text),
            "{text:?}"
        );
    }
}

#[test]
fn wrap_inline_to_width_matches_the_original_algorithm() {
    let mut rng = Lcg(23);
    for case in 0..160 {
        let text = random_text(&mut rng, 3 + (case % 40), true);
        for (size, width, hard) in [
            (13.0_f32, 300.0_f32, 330.0_f32),
            (13.0, 120.0, 130.0),
            (13.0, 700.0, 740.0),
            (14.5, 60.0, 80.0),
        ] {
            assert_eq!(
                wrap_inline_to_width(&text, size, width, hard),
                reference_wrap_inline(&text, size, width, hard),
                "{text:?} @ {width}"
            );
        }
    }
}

#[test]
fn wrap_to_width_matches_the_original_algorithm() {
    let mut rng = Lcg(31);
    for case in 0..160 {
        let text = random_text(&mut rng, 3 + (case % 40), true);
        for (size, width, bold) in [
            (13.0_f32, 300.0_f32, false),
            (13.0, 90.0, true),
            (12.5, 700.0, false),
            (13.0, 30.0, false),
        ] {
            assert_eq!(
                wrap_to_width(&text, size, width, bold),
                reference_wrap_to_width(&text, size, width, bold),
                "{text:?} @ {width}"
            );
        }
    }
}

#[test]
fn wrap_code_line_count_matches_the_row_count() {
    let mut rng = Lcg(5);
    for case in 0..300 {
        let line = random_text(&mut rng, case % 30, false);
        for max in [0usize, 5, 8, 20, 64, 140] {
            assert_eq!(
                wrap_code_line_count(&line, max),
                wrap_code_line(&line, max).len(),
                "{line:?} @ {max}"
            );
        }
    }
}

#[test]
fn msg_group_hover_matches_prefix_formatting() {
    let dir = temp_dir("grouphover");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let reference = |key: &str, index: usize, session_id: &str| {
        key.starts_with(&format!("msg.hit.{index}.{session_id}."))
            || key.starts_with(&format!("msg.act.{index}.{session_id}."))
    };
    let keys = [
        "msg.hit.3.s1-7.0",
        "msg.act.3.s1-7.copy",
        "msg.hit.13.s1-7.0",
        "msg.hit.3.s1-77.0",
        "msg.hit.3.s1-7",
        "msg.hit.03.s1-7.0",
        "msg.hit.+3.s1-7.0",
        "msg.hit.3.s.1.0",
        "msg.hit.3.s.1",
        "msg.other.3.s1-7.0",
        "msg.hit.",
        "",
    ];
    for key in keys {
        *state.raw().hovered = Some(key.to_owned());
        for (index, session_id) in [
            (3usize, "s1-7"),
            (13, "s1-7"),
            (3, "s"),
            (0, "s1-7"),
            (3, "s.1"),
        ] {
            assert_eq!(
                msg_group_hovered(&state, index, session_id),
                reference(key, index, session_id),
                "{key:?} vs {index}/{session_id}"
            );
        }
    }
    *state.raw().hovered = None;
    assert!(!msg_group_hovered(&state, 3, "s1-7"));
}

#[test]
fn italic_markers_never_reach_the_painted_text() {
    // `_Stopped_` paints italic without its underscores.
    let line = rich_line("_Stopped_ and *this*", 13.0, fg_body(), 400.0);
    let mut painted = String::new();
    for child in &line.children {
        if let lumen_framework::NodeKind::Text(spec) = &child.kind {
            painted.push_str(&spec.content);
        }
    }
    assert!(painted.contains("Stopped") && !painted.contains('_') && !painted.contains('*'));
    let italic_runs: Vec<&str> = line
        .children
        .iter()
        .filter_map(|c| match &c.kind {
            lumen_framework::NodeKind::Text(spec) if spec.italic => Some(spec.content.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(italic_runs, ["Stopped", "this"]);
}
