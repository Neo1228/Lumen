//! The composer field: pointer mapping in `lumen-state` and painting in the view share one
//! geometry; these tests pin that they agree on the laid-out scene.

use super::*;
use crate::state::{COMPOSER_LINE_H, composer_measure};

fn laid_out(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut runtime = Runtime::new(state, view, size, Env::default());
    runtime.frame(0.0);
    runtime
}

fn state_with_draft(name: &str, draft: &str) -> State {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_key(lumen_framework::KeyInput::Text(draft.into()));
    state
}

fn text_rect(runtime: &Runtime<State>, content: &str) -> Option<lumen_framework::Rect> {
    runtime
        .scene()
        .texts
        .iter()
        .find(|text| text.content == content)
        .map(|text| text.rect)
}

#[test]
fn state_text_origin_matches_the_painted_first_row() {
    for size in [(1568.0, 1005.0), (1200.0, 800.0), (960.0, 700.0)] {
        let mut state = state_with_draft("origin", "first row\nsecond row");
        state.handle_resize(size.0, size.1);
        let (x, y, _) = state.composer_text_origin().expect("composer visible");
        let runtime = laid_out(state, size);
        let rect = text_rect(&runtime, "first row").expect("first row painted");
        assert!(
            (rect.x - x).abs() < 0.6 && (rect.y - y).abs() < 0.6,
            "size {size:?}: painted ({}, {}) vs state ({x}, {y})",
            rect.x,
            rect.y
        );
        let second = text_rect(&runtime, "second row").expect("second row painted");
        assert!((second.y - rect.y - COMPOSER_LINE_H).abs() < 0.6);
    }
}

#[test]
fn composer_grows_with_lines_then_caps() {
    let heights: Vec<f32> = [1, 2, 3, 6, 40]
        .iter()
        .map(|lines| {
            let draft = vec!["row"; *lines].join("\n");
            let state = state_with_draft("grow", &draft);
            let runtime = laid_out(state, (1568.0, 1005.0));
            runtime.presented("composer").map_or(0.0, |rect| rect.h)
        })
        .collect();
    assert_eq!(heights[0], 96.0, "one line keeps the 96px card");
    assert_eq!(heights[1], 96.0, "two lines still fit min-h-12");
    assert!(
        heights[2] > heights[1] && heights[3] > heights[2],
        "{heights:?}"
    );
    assert!(heights[4] > heights[3], "{heights:?}");
    let cap = heights[4];
    let state = state_with_draft("grow-cap", &vec!["row"; 400].join("\n"));
    let runtime = laid_out(state, (1568.0, 1005.0));
    assert_eq!(
        runtime.presented("composer").map(|r| r.h),
        Some(cap),
        "capped, not unbounded"
    );
}

#[test]
fn wrapped_text_stays_inside_the_card() {
    let long = "word ".repeat(120);
    let state = state_with_draft("wrap", long.trim_end());
    let runtime = laid_out(state, (1200.0, 800.0));
    let card = runtime.presented("composer").expect("card");
    let first_line = runtime
        .scene()
        .texts
        .iter()
        .filter(|text| text.content.starts_with("word word"))
        .collect::<Vec<_>>();
    assert!(first_line.len() >= 2, "long text wraps onto several rows");
    for text in first_line {
        let drawn = composer_measure(text.content.trim_end());
        assert!(
            text.rect.x + drawn <= card.x + card.w,
            "row overflows the card: {} + {drawn} > {}",
            text.rect.x,
            card.x + card.w
        );
    }
}

#[test]
fn shift_enter_newline_is_a_real_line_break_not_a_glyph() {
    let state = state_with_draft("newline", "one\ntwo");
    let runtime = laid_out(state, (1568.0, 1005.0));
    assert!(text_rect(&runtime, "one").is_some());
    assert!(text_rect(&runtime, "two").is_some());
    assert!(
        runtime
            .scene()
            .texts
            .iter()
            .all(|t| !t.content.contains('⏎')),
        "no return glyph"
    );
}
