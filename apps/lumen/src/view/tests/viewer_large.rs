//! The file viewer on a long file: only the rows on screen are built, wherever the scroll is.

use std::time::{Duration, Instant};

use super::bench::viewer_state;
use super::*;
use lumen_framework::{Chord, ChordKey, ChordMods, KeyInput, Position};

const FILE_LINES: usize = 20_000;

fn numbered(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("line {n}")).collect()
}

fn keyed_rows(body: &El, prefix: &str) -> usize {
    let mut count = usize::from(
        body.key
            .as_deref()
            .is_some_and(|key| key.starts_with(prefix)),
    );
    for child in &body.children {
        count += keyed_rows(child, prefix);
    }
    count
}

fn find_node<'a>(el: &'a El, test: &dyn Fn(&El) -> bool) -> Option<&'a El> {
    if test(el) {
        return Some(el);
    }
    el.children.iter().find_map(|child| find_node(child, test))
}

fn goto_chord() -> Chord {
    Chord {
        key: ChordKey::Char('l'),
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    }
}

#[test]
fn a_twenty_thousand_line_viewer_builds_only_the_window_at_line_fifteen_thousand() {
    let (_dir, mut state) = viewer_state("viewer-20k", "big.txt", numbered(FILE_LINES), false);
    let (width, body_h) = (420.0, 760.0);
    // The first frame builds the row index once; the clamp for the scroll below needs it.
    let started = Instant::now();
    let _ = inspector_viewer_body(&state, width, body_h);
    let first = started.elapsed();
    *state.raw().viewer_scroll = 15_000.0 * 20.0;
    let mut body = inspector_viewer_body(&state, width, body_h);
    let started = Instant::now();
    for _ in 0..10 {
        body = std::hint::black_box(inspector_viewer_body(&state, width, body_h));
    }
    let each = started.elapsed() / 10;

    let rows = keyed_rows(&body, "viewline.");
    assert!((30..=200).contains(&rows), "{rows} rows are laid out");
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    // Highlighting splits a line into spans: compare the joined text of the whole body.
    let shown = texts.concat();
    assert!(
        shown.contains("line 15000"),
        "line 15000 is on screen: {shown:.80}"
    );
    assert!(!shown.contains("line 100"), "far rows are not built");
    assert!(
        find_node(&body, &|el| el.key.as_deref() == Some("viewline.15000")).is_some(),
        "the line's row is there to click"
    );
    // A thumb rides the right edge once the file is longer than the pane.
    let thumb = find_node(&body, &|el| {
        matches!(el.style.position, Position::Absolute { .. })
            && matches!(el.style.width, Size::Fixed(w) if (w - 6.0).abs() < 0.01)
            && matches!(el.style.height, Size::Fixed(h) if h >= 28.0)
    });
    let Some(thumb) = thumb else {
        panic!("no scroll thumb in the viewer body");
    };
    let Position::Absolute { y, .. } = thumb.style.position else {
        panic!("thumb is absolute");
    };
    // 15000 of 20000 rows: the thumb sits three quarters down the 744px track.
    assert!(y > 8.0 + 0.7 * 744.0, "thumb y {y}");
    assert!(first < Duration::from_millis(2000), "first frame {first:?}");
    assert!(each < Duration::from_millis(50), "cached frame {each:?}");
}

#[test]
fn the_viewer_footer_reports_a_cut_file_at_the_bottom() {
    let (_dir, mut state) = viewer_state("viewer-cut", "big.txt", numbered(2_000), false);
    if let Some(viewer) = state.raw().viewer.as_mut() {
        viewer.truncated = true;
        viewer.size = 9 * 1024 * 1024;
    }
    let _ = inspector_viewer_body(&state, 420.0, 760.0);
    *state.raw().viewer_scroll = 1.0e9;
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Preview truncated: first 2000 lines of")),
        "{:?}",
        texts.last()
    );
    assert!(
        texts.concat().contains("line 1999"),
        "the last line shows above the footer"
    );
}

fn editing_big(name: &str, lines: usize) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let mut text = numbered(lines).join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(dir.join("big.rs"), text);
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("big.rs");
    for _ in 0..400 {
        if state.inspector().viewer.is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    state.enter_edit_mode();
    assert!(state.inspector().edit_mode, "{}", state.status());
    (dir, runtime_for(state, (1568.0, 1005.0)))
}

#[test]
fn the_caret_at_line_fifteen_thousand_is_laid_out_and_on_screen() {
    let (_dir, mut runtime) = editing_big("viewer-20k-caret", FILE_LINES);
    runtime.state_mut().handle_chord(goto_chord());
    for ch in "15000".chars() {
        runtime
            .state_mut()
            .handle_key(KeyInput::Text(ch.to_string()));
    }
    runtime.state_mut().handle_key(KeyInput::Enter);
    let started = Instant::now();
    runtime.frame(0.0);
    let took = started.elapsed();
    let tree = runtime.tree_text().to_owned();
    assert!(
        tree.contains("key=edit.14999.0."),
        "the caret line's row is keyed for clicks"
    );
    let rows = tree.matches("key=edit.gutter.").count();
    assert!((10..=200).contains(&rows), "{rows} rows are laid out");
    assert!(
        !tree.contains("key=edit.gutter.5000 "),
        "rows far above are not built"
    );
    assert_eq!(
        runtime.state().editor_marks().map(|m| m.caret),
        Some((14_999, 0))
    );
    assert!(took < Duration::from_millis(500), "frame took {took:?}");
    // The unkeyed caret bar (1.5 x 16) is in the body next to the caret line's text; the body is
    // taller than the window's pane, so it holds every row the pane does.
    let body = inspector_viewer_body(runtime.state(), 420.0, 1200.0);
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    assert!(
        texts.concat().contains("line 14999"),
        "the caret line's text is shown"
    );
    let caret = find_node(&body, &|el| {
        matches!(el.style.width, Size::Fixed(w) if (w - 1.5).abs() < 0.01)
            && matches!(el.style.height, Size::Fixed(h) if (h - 16.0).abs() < 0.01)
    });
    assert!(caret.is_some(), "the caret is drawn");

    // Typing keeps the window and stays fast: no rescan of 20k lines per key.
    // The fastest frame: a rescan of 20k lines per key costs far more than the bound on every
    // frame, while a preempted frame on a loaded machine costs more on only some of them.
    let mut each = Duration::MAX;
    for _ in 0..10 {
        let started = Instant::now();
        runtime.state_mut().handle_key(KeyInput::Text("z".into()));
        runtime.frame(0.0);
        each = each.min(started.elapsed());
    }
    let body = inspector_viewer_body(runtime.state(), 420.0, 1200.0);
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    assert!(texts.concat().contains("zzzzzzzzzzline 14999"));
    assert!(each < Duration::from_millis(100), "typing frame {each:?}");
}

/// A document of headings, paragraphs, lists and fenced blocks, `lines` long, with a marker
/// word per section so a test can tell which part is on screen.
fn long_markdown(lines: usize) -> Vec<String> {
    let mut out = Vec::with_capacity(lines);
    let mut section = 0usize;
    while out.len() < lines {
        out.push(format!("## Section {section}"));
        out.push(String::new());
        out.push(format!(
            "Paragraph of section {section} with `code`, **bold** text and enough words to wrap \
             across more than one line in a narrow pane."
        ));
        out.push(String::new());
        out.push(format!("- first item of {section}"));
        out.push("- second item".to_owned());
        out.push(String::new());
        out.push("```rust".to_owned());
        out.push(format!("let value = {section};"));
        out.push("```".to_owned());
        out.push(String::new());
        section += 1;
    }
    out.truncate(lines);
    out
}

#[test]
fn a_twenty_thousand_line_markdown_preview_builds_only_the_window() {
    let (_dir, mut state) =
        viewer_state("viewer-md-20k", "big.md", long_markdown(FILE_LINES), true);
    assert!(state.inspector().viewer_preview, "preview is on");
    let (width, body_h) = (420.0, 760.0);
    let started = Instant::now();
    let _ = inspector_viewer_body(&state, width, body_h);
    let first = started.elapsed();
    // 300,000 px is far past where the old 1,200-line cap (about 109 sections) ended.
    *state.raw().viewer_scroll = 300_000.0;
    let mut body = inspector_viewer_body(&state, width, body_h);
    let started = Instant::now();
    for _ in 0..10 {
        body = std::hint::black_box(inspector_viewer_body(&state, width, body_h));
    }
    let each = started.elapsed() / 10;
    // Breadcrumbs name the path and the enclosing heading, not the preview window itself.
    fn preview_texts(el: &El, out: &mut Vec<String>) {
        if el.key.as_deref() == Some("viewer.breadcrumbs") {
            return;
        }
        if let lumen_framework::NodeKind::Text(spec) = &el.kind {
            out.push(spec.content.clone());
        }
        for child in &el.children {
            preview_texts(child, out);
        }
    }
    let mut texts = Vec::new();
    preview_texts(&body, &mut texts);
    let shown = texts.concat();
    let numbers = section_numbers(&shown);
    let (low, high) = (
        numbers.iter().min().copied().unwrap_or(0),
        numbers.iter().max().copied().unwrap_or(0),
    );
    // The old cap stopped the preview at section 109; three quarters down is about 1,300.
    assert!(
        low > 600 && high - low < 40,
        "sections {low}..={high} are built"
    );
    let laid_out = count_nodes(&body);
    assert!(laid_out < 2_000, "{laid_out} nodes are laid out");
    assert!(first < Duration::from_millis(3000), "first frame {first:?}");
    assert!(each < Duration::from_millis(50), "cached frame {each:?}");

    // The end of the file is reachable.
    *state.raw().viewer_scroll = 1.0e9;
    let body = inspector_viewer_body(&state, width, body_h);
    let mut texts = Vec::new();
    preview_texts(&body, &mut texts);
    assert!(
        texts.concat().contains("Section 1818"),
        "{:?}",
        texts.last()
    );
}

/// Numbers of the "Section N" headings found in `shown`.
fn section_numbers(shown: &str) -> Vec<usize> {
    shown
        .split("Section ")
        .skip(1)
        .filter_map(|tail| {
            let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect()
}

fn count_nodes(el: &El) -> usize {
    1 + el.children.iter().map(count_nodes).sum::<usize>()
}

#[test]
fn the_viewer_large_scene_shows_line_fifteen_thousand_with_the_thumb_three_quarters_down() {
    let dir = temp_dir("viewer-large-scene");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("viewer-large");
    // The width the scene wrapped at: the pane the viewer lives in, which the app lays the body
    // out with.
    let width = state.viewer_pane_width();
    let body = inspector_viewer_body(&state, width, 760.0);
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    let shown = texts.concat();
    assert!(shown.contains("line_15000 ="), "{shown:.100}");
    assert!(
        !shown.contains("line_14990 ="),
        "the window starts at line 15000"
    );
    let thumb = find_node(&body, &|el| {
        matches!(el.style.position, Position::Absolute { .. })
            && matches!(el.style.width, Size::Fixed(w) if (w - 6.0).abs() < 0.01)
            && matches!(el.style.height, Size::Fixed(h) if h >= 28.0)
    });
    let Some(Position::Absolute { y, .. }) = thumb.map(|t| t.style.position) else {
        panic!("no scroll thumb");
    };
    // Rows wrap, so line 15000 sits at about 75% of the track, not at row 15000 of 20000.
    assert!((0.65..0.85).contains(&((y - 8.0) / 744.0)), "thumb y {y}");
}

#[test]
fn png_viewer_draws_the_image_and_reports_it_in_the_header() {
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5,
        1, 1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let (_dir, mut state) = viewer_state("viewer-png", "pixel.png", Vec::new(), false);
    if let Some(viewer) = state.raw().viewer.as_mut() {
        viewer.image_png = Some(PNG.to_vec());
        viewer.is_binary = true;
        viewer.size = PNG.len() as u64;
        viewer.lines = vec!["00000000  89 50 4e 47".into()];
    }
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    assert!(
        find_node(&body, &|el| el.key.as_deref() == Some("viewer.image")).is_some(),
        "the decoded image element is drawn"
    );
    let header = crate::view::inspector::viewer_header::inspector_viewer_header(&state, 420.0);
    let mut texts = Vec::new();
    texts_of(&header, &mut texts);
    let shown = texts.concat();
    assert!(shown.contains("PNG image"), "header meta: {shown}");
}

#[test]
fn indentation_folds_render_a_placeholder_and_scroll_markers_land_in_the_lane() {
    let lines: Vec<String> = "fn main() {\n    let x = 1;\n\n    x\n}\nend\n"
        .lines()
        .map(str::to_owned)
        .collect();
    let (_dir, mut state) = viewer_state("viewer-fold", "main.rs", lines, false);
    state.toggle_fold(0);
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    let mut texts = Vec::new();
    texts_of(&body, &mut texts);
    let shown = texts.concat();
    assert!(
        shown.contains("+-- 5 lines"),
        "fold placeholder shown: {shown}"
    );
    assert!(!shown.contains("let x = 1"), "folded lines are hidden");
    // Search match markers appear in the scrollbar lane.
    if let Some(viewer) = state.raw().viewer.as_mut() {
        viewer.search = "x".into();
        viewer.search_matches = vec![1, 3];
        viewer.search_index = 0;
    }
    let body = inspector_viewer_body(&state, 420.0, 760.0);
    assert!(
        find_node(&body, &|el| el
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("viewer.mark.search.")))
        .is_some(),
        "search hit marker in the scrollbar lane"
    );
}
