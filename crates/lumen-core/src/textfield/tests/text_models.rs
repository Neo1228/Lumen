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
fn wrap_tiny_width_still_terminates_with_one_grapheme_per_line() {
    assert_eq!(wrap_lines("abc", 1.0), ["a", "b", "c"]);
    assert_eq!(wrap_lines("a b", 0.0), ["a", " ", "b"]);
}

#[test]
fn wrap_lines_tile_the_text() {
    let text = "the quick brown fox\njumps  over the lazy dog 한글 한글 한글\n\nend";
    for width in [10.0, 25.0, 60.0, 95.0, 400.0] {
        let lay = layout(text, width, &mono);
        let mut rebuilt = String::new();
        for (i, line) in lay.lines.iter().enumerate() {
            rebuilt.push_str(&text[line.start..line.end]);
            if line.hard && i + 1 < lay.lines.len() {
                rebuilt.push('\n');
            }
        }
        assert_eq!(rebuilt, text, "width {width}");
    }
}

#[test]
fn x_and_index_mapping_agree() {
    let text = "aaa bbb ccc";
    let lay = layout(text, 70.0, &mono);
    assert_eq!(lay.lines.len(), 2);
    // caret after "bbb " is the start of line 2
    assert_eq!(lay.line_of(8), 1);
    assert_eq!(lay.x_of(text, 8, &mono), 0.0);
    assert_eq!(lay.x_of(text, 10, &mono), 20.0);
    for caret in stops(text) {
        let line = lay.line_of(caret);
        let x = lay.x_of(text, caret, &mono);
        assert_eq!(lay.index_at(text, line, x, &mono), caret);
    }
    assert_eq!(lay.index_at(text, 0, -5.0, &mono), 0);
    assert_eq!(lay.index_at(text, 0, 14.0, &mono), 1);
    assert_eq!(lay.index_at(text, 0, 16.0, &mono), 2);
    assert_eq!(lay.index_at(text, 1, 999.0, &mono), 11);
    // past the end of a soft line the caret stays on that line
    assert_eq!(lay.index_at(text, 0, 999.0, &mono), 7);
    assert_eq!(lay.visual_end(text, 0), 7);
    assert_eq!(lay.visual_start(10), 8);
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
fn vertical_moves_follow_visual_lines() {
    let text = "aaa bbb ccc ddd";
    let lay = layout(text, 70.0, &mono);
    assert_eq!(wrap_lines(text, 70.0), ["aaa bbb ", "ccc ddd"]);
    // caret in "ccc" at column 2 -> up lands at column 2 of the first line
    let (up, goal) = lay
        .vertical(text, 10, true, None, &mono)
        .unwrap_or((0, 0.0));
    assert_eq!((up, goal), (2, 20.0));
    assert_eq!(lay.vertical(text, 2, true, None, &mono), None);
    let (down, _) = lay
        .vertical(text, 2, false, Some(goal), &mono)
        .unwrap_or((0, 0.0));
    assert_eq!(down, 10);
    assert_eq!(lay.vertical(text, 10, false, None, &mono), None);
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
