//! Preedit, prompt recall and wrapping.

use super::*;

// ---- preedit ----------------------------------------------------------------------------------

#[test]
fn preedit_is_a_slot_cleared_by_commit() {
    let mut f = field("ab");
    f.set_preedit("ㅎ");
    assert_eq!(f.preedit(), "ㅎ");
    assert_eq!(f.text(), "ab", "preedit never enters the text");
    f.insert("하");
    assert_eq!(f.preedit(), "");
    assert_eq!(f.text(), "ab하");
}

// ---- recall -----------------------------------------------------------------------------------

fn prompts() -> Vec<String> {
    ["first", "second", "third"].map(str::to_owned).to_vec()
}

#[test]
fn recall_walks_back_and_forward_and_clears() {
    let prompts = prompts();
    let mut recall = Recall::default();
    assert_eq!(recall.step(RecallDir::Forward, &prompts, ""), None);
    assert_eq!(
        recall.step(RecallDir::Back, &prompts, "").as_deref(),
        Some("third")
    );
    assert!(recall.is_active("third"));
    assert_eq!(
        recall.step(RecallDir::Back, &prompts, "third").as_deref(),
        Some("second")
    );
    assert_eq!(
        recall.step(RecallDir::Back, &prompts, "second").as_deref(),
        Some("first")
    );
    assert_eq!(
        recall.step(RecallDir::Back, &prompts, "first"),
        None,
        "stops at the oldest"
    );
    assert_eq!(
        recall
            .step(RecallDir::Forward, &prompts, "first")
            .as_deref(),
        Some("second")
    );
    assert_eq!(
        recall
            .step(RecallDir::Forward, &prompts, "second")
            .as_deref(),
        Some("third")
    );
    assert_eq!(
        recall
            .step(RecallDir::Forward, &prompts, "third")
            .as_deref(),
        Some("")
    );
    assert!(!recall.is_active(""));
}

#[test]
fn recall_never_starts_from_a_typed_draft_and_ends_on_edit() {
    let prompts = prompts();
    let mut recall = Recall::default();
    assert_eq!(recall.step(RecallDir::Back, &prompts, "typing"), None);
    assert_eq!(
        recall.step(RecallDir::Back, &prompts, "").as_deref(),
        Some("third")
    );
    // Editing the recalled text ends recall: Up no longer walks.
    assert_eq!(recall.step(RecallDir::Back, &prompts, "third!"), None);
    assert_eq!(recall.step(RecallDir::Back, &[], ""), None);
}

// ---- wrap -------------------------------------------------------------------------------------

/// 10 px per grapheme, 0 for combining-only strings is not needed.
fn mono(text: &str) -> f32 {
    boundary::count(text) as f32 * 10.0
}

fn wrap_lines(text: &str, width: f32) -> Vec<&str> {
    layout(text, width, &mono)
        .lines
        .iter()
        .map(|line| &text[line.start..line.end])
        .collect()
}

#[test]
fn wrap_breaks_after_words_and_lets_spaces_hang() {
    assert_eq!(wrap_lines("aaa bbb ccc", 70.0), ["aaa bbb ", "ccc"]);
    assert_eq!(wrap_lines("aaa bbb ccc", 110.0), ["aaa bbb ccc"]);
    assert_eq!(wrap_lines("aaa   bbb", 30.0), ["aaa   ", "bbb"]);
}

#[test]
fn wrap_breaks_a_long_word_between_graphemes() {
    assert_eq!(wrap_lines("abcdefghij", 40.0), ["abcd", "efgh", "ij"]);
    let text = format!("{FAMILY}{FAMILY}{FAMILY}{FAMILY}{FAMILY}");
    assert_eq!(
        wrap_lines(&text, 20.0),
        [
            format!("{FAMILY}{FAMILY}"),
            format!("{FAMILY}{FAMILY}"),
            FAMILY.to_owned()
        ]
    );
    assert_eq!(wrap_lines("한글한글한글", 30.0), ["한글한", "글한글"]);
}

#[test]
fn wrap_keeps_hard_breaks_and_blank_lines() {
    let lay = layout("a\n\nbb\n", 100.0, &mono);
    let lines: Vec<(usize, usize, bool)> =
        lay.lines.iter().map(|l| (l.start, l.end, l.hard)).collect();
    assert_eq!(
        lines,
        [(0, 1, true), (2, 2, true), (3, 5, true), (6, 6, false)]
    );
    assert_eq!(
        layout("", 100.0, &mono).lines,
        [Line {
            start: 0,
            end: 0,
            hard: false
        }]
    );
    let crlf = layout("a\r\nb", 100.0, &mono);
    assert_eq!((crlf.lines[0].end, crlf.lines[1].start), (1, 3));
}

#[test]
fn index_at_snaps_inside_clusters_to_boundaries() {
    let text = format!("{FAMILY}x{E_ACUTE}y");
    let lay = layout(&text, 500.0, &mono);
    let allowed = stops(&text);
    let mut x = -3.0;
    while x < 60.0 {
        assert!(allowed.contains(&lay.index_at(&text, 0, x, &mono)), "x={x}");
        x += 1.5;
    }
}

#[test]
fn undo_history_is_bounded_by_bytes_but_keeps_the_newest_step() {
    let mut f = TextField::new(Lines::Multi);
    // 1 MiB whole-buffer replacements: each step stores the old and the new text.
    for round in 0..40 {
        let text = format!("{round}{}", "x".repeat(1 << 20));
        assert!(f.replace_all(&text));
    }
    let mut steps = 0;
    while f.undo() {
        steps += 1;
    }
    assert!(steps >= 1, "the newest step stays undoable");
    assert!(
        steps <= 8,
        "8 MiB budget must evict long before the 200-step cap, kept {steps}"
    );
}
