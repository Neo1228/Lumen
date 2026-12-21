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
    "https://app.invalid/a/very/long/url/that/never/ends/by/itself",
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
