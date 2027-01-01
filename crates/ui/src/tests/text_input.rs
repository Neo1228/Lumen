//! Text inputs driven the way the window host drives them: keys, chords, IME
//! events and the pointer, all through `Runtime`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_input::{ImeEvent, KeyInput};

use crate::el::{El, col};
use crate::geometry::Color;
use crate::runtime::{Cx, Env, Runtime};

#[derive(Default)]
struct App {
    name: String,
    other: String,
    submitted: Vec<String>,
}

fn view(state: &App, _: &mut Cx<App>) -> El {
    col()
        .size_px(400.0, 200.0)
        .gap(10.0)
        .child(
            El::text_input("name", state.name.clone(), 14.0, Color::rgb(230, 230, 230))
                .placeholder("Your name")
                .on_input(|s: &mut App, v: &str| s.name = v.to_owned())
                .on_submit(|s: &mut App, v: &str| s.submitted.push(v.to_owned())),
        )
        .child(
            El::text_input(
                "other",
                state.other.clone(),
                14.0,
                Color::rgb(230, 230, 230),
            )
            .on_input(|s: &mut App, v: &str| s.other = v.to_owned()),
        )
}

fn runtime() -> Runtime<App> {
    let mut rt = Runtime::new(App::default(), view, (400.0, 200.0), Env::default());
    rt.frame(0.0);
    assert!(rt.request_focus("name"));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<App>, key: KeyInput) -> bool {
    let consumed = rt.input_key(&key);
    rt.frame(0.0);
    consumed
}

fn type_text(rt: &mut Runtime<App>, text: &str) {
    assert!(press(rt, KeyInput::Text(text.to_owned())));
}

fn ime(rt: &mut Runtime<App>, event: ImeEvent) {
    assert!(rt.input_ime(&event));
    rt.frame(0.0);
}

fn preedit(text: &str) -> ImeEvent {
    ImeEvent::Preedit {
        text: text.to_owned(),
        cursor: Some((text.len(), text.len())),
    }
}

#[test]
fn typing_reaches_the_app_and_the_view_value_does_not_reset_the_caret() {
    let mut rt = runtime();
    type_text(&mut rt, "Ada");
    assert_eq!(rt.state().name, "Ada");
    press(&mut rt, KeyInput::Left);
    type_text(&mut rt, "x");
    assert_eq!(rt.state().name, "Adxa");
    assert_eq!(
        rt.text_selection("name"),
        Some((3, 3)),
        "caret stays after the inserted char"
    );
    assert!(press(&mut rt, KeyInput::Backspace));
    assert_eq!(rt.state().name, "Ada");
}

#[test]
fn hangul_composition_through_the_input_method() {
    let mut rt = runtime();
    // What the macOS Korean input method reports for "한글" (winit: Preedit/Commit).
    ime(&mut rt, preedit("ㅎ"));
    assert_eq!(
        (rt.text_value("name"), rt.text_preedit("name")),
        (Some(""), Some("ㅎ"))
    );
    ime(&mut rt, preedit("하"));
    ime(&mut rt, preedit("한"));
    assert_eq!(
        rt.state().name,
        "",
        "a composition is not part of the value yet"
    );
    // ㄱ starts the next syllable: the first one is committed, the new one composed.
    ime(&mut rt, preedit(""));
    ime(&mut rt, ImeEvent::Commit("한".into()));
    ime(&mut rt, preedit("ㄱ"));
    assert_eq!(rt.state().name, "한");
    ime(&mut rt, preedit("그"));
    ime(&mut rt, preedit("글"));
    assert_eq!(rt.text_preedit("name"), Some("글"));
    ime(&mut rt, preedit(""));
    ime(&mut rt, ImeEvent::Commit("글".into()));
    assert_eq!(rt.state().name, "한글");
    assert_eq!(rt.text_preedit("name"), None);
    assert_eq!(
        rt.text_selection("name"),
        Some(("한글".len(), "한글".len()))
    );
}

#[test]
fn clicking_places_the_caret_and_dragging_selects() {
    let mut rt = runtime();
    type_text(&mut rt, "hello world");
    let rect = rt.presented("name").unwrap();
    let y = rect.y + rect.h * 0.5;
    // Estimated measure: 7 px per char, text starts after 8 px of padding.
    let text_x = rect.x + 8.0;
    assert!(rt.input_pointer_down(text_x + 7.0 * 5.0 + 1.0, y, 1, false));
    assert_eq!(rt.text_selection("name"), Some((5, 5)));
    assert!(rt.input_pointer_move(text_x + 7.0 * 11.0 + 20.0, y));
    assert!(rt.input_pointer_up(text_x + 7.0 * 11.0 + 20.0, y, false));
    rt.frame(0.0);
    assert_eq!(rt.text_selection("name"), Some((5, 11)));
    // Shift-click extends from the existing anchor.
    assert!(rt.input_pointer_down(text_x + 7.0 * 2.0, y, 1, true));
    assert_eq!(rt.text_selection("name"), Some((5, 2)));
    rt.input_pointer_up(0.0, 0.0, false);
    assert!(
        !rt.input_pointer_down(399.0, 199.0, 1, false),
        "empty space is not a text input"
    );
}

#[test]
fn double_click_selects_a_word_and_triple_click_everything() {
    let mut rt = runtime();
    type_text(&mut rt, "alpha beta gamma");
    let rect = rt.presented("name").unwrap();
    let (x, y) = (rect.x + 8.0 + 7.0 * 8.0, rect.y + rect.h * 0.5);
    rt.input_pointer_down(x, y, 2, false);
    rt.input_pointer_up(x, y, false);
    assert_eq!(rt.text_selection("name"), Some((6, 10)));
    rt.input_pointer_down(x, y, 3, false);
    rt.input_pointer_up(x, y, false);
    assert_eq!(rt.text_selection("name"), Some((0, 16)));
}

/// The caret as painted: a 1x20 rect with a visible fill (a blinked-off caret stays in the scene
/// with a transparent fill so the blink never rebuilds anything).
fn caret_drawn(rt: &Runtime<App>) -> bool {
    rt.scene().rects.iter().any(|r| {
        r.rect.w == 1.0
            && r.rect.h == crate::scale::line_height(14.0)
            && r.layer == 0
            && r.fill.a > 0
    })
}

#[test]
fn the_caret_blinks_on_the_clock_and_typing_restarts_it() {
    let mut rt = runtime();
    assert!(caret_drawn(&rt));
    let wait = rt.next_blink_in().unwrap();
    assert!(wait > 0.0 && wait <= 0.53);
    let hash = rt.render_hash();
    rt.frame(0.6);
    assert!(!caret_drawn(&rt), "off phase");
    assert_ne!(rt.render_hash(), hash);
    type_text(&mut rt, "a");
    assert!(caret_drawn(&rt), "typing shows the caret at once");
    rt.clear_focus();
    rt.frame(0.0);
    assert_eq!(rt.next_blink_in(), None);
    assert!(!caret_drawn(&rt));
}

#[test]
fn an_idle_caret_stops_blinking_and_stays_solid() {
    let mut rt = runtime();
    rt.frame(0.6);
    assert!(!caret_drawn(&rt), "off phase while fresh");
    rt.frame(60.0);
    assert!(caret_drawn(&rt), "solid once idle");
    assert_eq!(rt.next_blink_in(), None, "no more wakeups");
    type_text(&mut rt, "a");
    assert!(rt.next_blink_in().is_some(), "typing resumes the blink");
}

#[derive(Default)]
struct Upper {
    value: String,
}

fn upper_view(state: &Upper, _: &mut Cx<Upper>) -> El {
    col().size_px(200.0, 60.0).child(
        El::text_input("up", state.value.clone(), 14.0, Color::rgb(1, 1, 1))
            // The app normalises what the user typed.
            .on_input(|s: &mut Upper, v: &str| s.value = v.to_uppercase()),
    )
}

#[test]
fn an_app_that_rewrites_the_value_takes_over_the_text() {
    let mut rt = Runtime::new(Upper::default(), upper_view, (200.0, 60.0), Env::default());
    rt.frame(0.0);
    rt.request_focus("up");
    rt.frame(0.0);
    rt.input_key(&KeyInput::Text("ab".into()));
    rt.frame(0.0);
    assert_eq!(rt.state().value, "AB");
    assert_eq!(
        rt.text_value("up"),
        Some("AB"),
        "the view's value replaced the typed text"
    );
    assert_eq!(rt.text_selection("up"), Some((2, 2)));
    // The next keystroke continues after it.
    rt.input_key(&KeyInput::Text("c".into()));
    rt.frame(0.0);
    assert_eq!(rt.state().value, "ABC");
}
