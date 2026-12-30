//! The composer field: pointer mapping in `lumen-state` and painting in the view share one
//! geometry; these tests pin that they agree on the laid-out scene.

use super::*;
use crate::state::{COMPOSER_LINE_H, PickerKind};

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

/// The toolbar's ghost controls, left to right.
const TOOLS: [&str; 4] = ["ctrl.attach", "ctrl.mode", "composer.context", "ctrl.mic"];

/// The composer with plan mode and a goal set, in a window of `size`.
fn planning(name: &str, plan: bool, size: (f32, f32)) -> Runtime<State> {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    // With no provider the model button opens onboarding; a machine's own must not decide.
    state.assume_connected();
    state.set_plan_mode(plan);
    state.set_goal("Ship the retry fix");
    state.handle_resize(size.0, size.1);
    runtime_for(state, size)
}

#[test]
fn toolbar_controls_share_one_size_and_centre_line() {
    for plan in [false, true] {
        for size in [(1512.0, 948.0), (700.0, 640.0)] {
            let runtime = planning("tools", plan, size);
            let text = runtime.tree_text();
            let rects = TOOLS.map(|key| tree_rect(text, &format!("key={key} ")));
            let (_, top, _, height) = rects[0];
            for (key, (_, y, w, h)) in TOOLS.iter().zip(rects) {
                assert_eq!((y, h), (top, height), "{key} plan={plan} {size:?}");
                // Square, except the mode button when it says "Plan".
                if *key != "ctrl.mode" || !plan {
                    assert_eq!(w, h, "{key} plan={plan} {size:?}");
                }
            }
            // One control shows the mode and one the goal: no chip repeats either.
            for gone in ["ctrl.plan", "ctrl.goal"] {
                assert!(!text.contains(&format!("key={gone} ")), "{gone}");
            }
            assert!(text.contains("key=goal.clear "), "the banner ends the goal");
        }
    }
}

#[test]
fn composer_menus_hang_from_the_buttons_that_open_them() {
    const OFFSET: f32 = 4.0;
    let near = |a: f32, b: f32| (a - b).abs() <= 0.5;
    for plan in [false, true] {
        for size in [(1512.0, 948.0), (900.0, 640.0)] {
            let mut runtime = planning("anchors", plan, size);
            click(&mut runtime, "ctrl.mode");
            assert_eq!(runtime.state().picker().kind, PickerKind::Modes);
            let text = runtime.tree_text();
            let chip = tree_rect(text, "key=ctrl.mode ");
            let menu = tree_rect(text, "key=picker.panel ");
            assert!(near(menu.0, chip.0), "mode menu left {menu:?} {chip:?}");
            assert!(
                near(menu.1 + menu.3, chip.1 - OFFSET),
                "mode menu bottom {menu:?} {chip:?}"
            );

            let mut runtime = planning("anchors", plan, size);
            click(&mut runtime, "ctrl.model");
            assert_eq!(runtime.state().picker().kind, PickerKind::Models);
            let text = runtime.tree_text();
            let pill = tree_rect(text, "key=ctrl.model ");
            let ring = tree_rect(text, "key=composer.context ");
            let menu = tree_rect(text, "key=picker.panel ");
            let pane = tree_rect(text, "key=chat.flow ");
            // The pill ends one toolbar gap before the context ring, and the menu ends with the
            // pill unless the pane's edge stops it.
            let pill_right = ring.0 - crate::theme_tokens::SPACE_SM;
            let left = (pill_right - menu.2)
                .max(pane.0 + 8.0)
                .min(pane.0 + pane.2 - menu.2 - 8.0);
            assert!(near(menu.0, left), "model menu {menu:?} {ring:?} {pane:?}");
            assert!(
                near(menu.1 + menu.3, pill.1 - OFFSET),
                "model menu bottom {menu:?} {pill:?}"
            );
        }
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
