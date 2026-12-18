//! Text inputs driven the way the window host drives them: keys, chords, IME
//! events and the pointer, all through `Runtime`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_input::{Chord, ChordKey, ChordMods, ImeEvent, KeyInput};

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
fn the_app_can_replace_the_value_and_enter_submits() {
    let mut rt = runtime();
    type_text(&mut rt, "typed");
    rt.state_mut().name = "from app".to_owned();
    rt.frame(0.0);
    assert_eq!(rt.text_value("name"), Some("from app"));
    assert_eq!(rt.text_selection("name"), Some((8, 8)));
    assert!(press(&mut rt, KeyInput::Enter));
    assert_eq!(rt.state().submitted, ["from app"]);
    // The field takes Shift+Enter too; a single line never grows a break.
    assert!(press(&mut rt, KeyInput::Newline));
    assert_eq!(rt.text_value("name"), Some("from app"));
}

#[test]
fn keys_the_field_does_not_use_stay_with_the_app() {
    let mut rt = runtime();
    for key in [
        KeyInput::Tab,
        KeyInput::Escape,
        KeyInput::CommandPalette,
        KeyInput::Up,
    ] {
        assert!(!rt.input_key(&key), "{key:?}");
    }
    rt.clear_focus();
    assert!(
        !rt.input_key(&KeyInput::Text("a".into())),
        "no focused input, no consumption"
    );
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
fn composition_is_drawn_underlined_at_the_caret_and_anchors_the_candidate_window() {
    let mut rt = runtime();
    type_text(&mut rt, "ab");
    ime(&mut rt, preedit("한"));
    let region = rt
        .scene()
        .inputs
        .iter()
        .find(|r| r.key.as_deref() == Some("name"))
        .unwrap();
    let underline = region.preedit.expect("composition rect");
    // Two ASCII chars at 7 px (estimated measure), the syllable measured as one char.
    assert_eq!(underline.x, region.rect.x + 14.0);
    assert!(rt.scene().rects.iter().any(|r| r.rect.h == 1.0
        && r.rect.x == underline.x
        && r.rect.w == underline.w
        && r.fill == Color::rgb(230, 230, 230)));
    let caret = rt.ime_cursor_area().unwrap();
    assert_eq!(
        caret.x,
        underline.right(),
        "the candidate window sits after the composition"
    );
    assert!(rt.scene().texts.iter().any(|t| t.content == "ab한"));
}

#[test]
fn editing_keys_belong_to_the_input_method_while_it_composes() {
    let mut rt = runtime();
    type_text(&mut rt, "ab");
    ime(&mut rt, preedit("하"));
    for key in [
        KeyInput::Backspace,
        KeyInput::Left,
        KeyInput::Delete,
        KeyInput::Home,
    ] {
        assert!(press(&mut rt, key), "swallowed");
    }
    assert_eq!(
        rt.state().name,
        "ab",
        "the text behind the composition is untouched"
    );
    assert_eq!(rt.text_preedit("name"), Some("하"));
    // Backspace inside the IME shrinks the composition; clearing drops it.
    ime(&mut rt, preedit("ㅎ"));
    ime(&mut rt, ImeEvent::Clear);
    assert_eq!(rt.text_preedit("name"), None);
    assert_eq!(rt.state().name, "ab");
}

#[test]
fn a_selection_is_replaced_when_composition_starts() {
    let mut rt = runtime();
    type_text(&mut rt, "hello");
    press(&mut rt, KeyInput::SelectAll);
    ime(&mut rt, preedit("ㅇ"));
    assert_eq!(rt.state().name, "");
    ime(&mut rt, ImeEvent::Commit("안".into()));
    assert_eq!(rt.state().name, "안");
}

#[test]
fn japanese_and_chinese_candidates_replace_the_composition() {
    let mut rt = runtime();
    ime(&mut rt, preedit("にほんご"));
    ime(&mut rt, preedit("日本語"));
    assert_eq!(rt.text_preedit("name"), Some("日本語"));
    ime(&mut rt, ImeEvent::Commit("日本語".into()));
    ime(&mut rt, preedit("ni hao"));
    ime(&mut rt, ImeEvent::Commit("你好".into()));
    assert_eq!(rt.state().name, "日本語你好");
}

fn chord(key: ChordKey, shift: bool, alt: bool, cmd: bool) -> Chord {
    Chord {
        key,
        mods: ChordMods { shift, alt, cmd },
    }
}

#[test]
fn word_and_line_chords_follow_the_platform_convention() {
    let mut rt = runtime();
    type_text(&mut rt, "one two three");
    // macOS: Option+Left = word, Command+Left = line start.
    assert!(rt.input_chord_for(chord(ChordKey::Left, false, true, false), true));
    assert_eq!(rt.text_selection("name"), Some((8, 8)));
    assert!(rt.input_chord_for(chord(ChordKey::Left, true, false, true), true));
    assert_eq!(
        rt.text_selection("name"),
        Some((8, 0)),
        "Shift+Cmd+Left selects to the start"
    );
    // Windows/Linux: Ctrl (= cmd) + Right = word, Home/End stay Home/End.
    assert!(rt.input_chord_for(chord(ChordKey::Right, false, false, false), false));
    assert!(rt.input_chord_for(chord(ChordKey::Right, false, false, true), false));
    assert_eq!(
        rt.text_selection("name"),
        Some((13, 13)),
        "plain Right collapsed to 8, Ctrl+Right to the word end"
    );
    assert!(rt.input_chord_for(chord(ChordKey::Backspace, false, false, true), false));
    assert_eq!(rt.state().name, "one two ");
    assert!(rt.input_chord_for(chord(ChordKey::Left, false, true, false), true));
    assert!(rt.input_chord_for(chord(ChordKey::Backspace, false, false, true), true));
    assert_eq!(
        rt.state().name,
        "two ",
        "Cmd+Backspace on macOS deletes to the line start"
    );
    assert!(!rt.input_chord_for(chord(ChordKey::Char('s'), false, false, true), true));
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

#[test]
fn dragging_selected_text_moves_it_and_alt_copies_it() {
    let mut rt = runtime();
    type_text(&mut rt, "one two three");
    rt.input_chord_for(chord(ChordKey::Home, false, false, false), true);
    for _ in 0..3 {
        rt.input_chord_for(chord(ChordKey::Right, true, false, false), true);
    }
    assert_eq!(rt.text_selection("name"), Some((0, 3)));
    let rect = rt.presented("name").unwrap();
    let (text_x, y) = (rect.x + 8.0, rect.y + rect.h * 0.5);
    // Press inside the selection, drag to the end, drop.
    assert!(rt.input_pointer_down(text_x + 7.0, y, 1, false));
    assert!(
        rt.input_pointer_move(text_x + 7.0 * 13.0, y),
        "drag past the slop"
    );
    rt.frame(0.0);
    assert!(
        rt.scene()
            .rects
            .iter()
            .any(|r| r.rect.w == 1.0 && r.rect.x > text_x + 7.0 * 12.0),
        "a drop caret is drawn"
    );
    rt.input_pointer_up(text_x + 7.0 * 13.0, y, false);
    rt.frame(0.0);
    assert_eq!(rt.state().name, " two threeone");
    assert_eq!(
        rt.text_selection("name"),
        Some((10, 13)),
        "the moved text stays selected"
    );

    // Copy with Alt: drop `one` at the start while keeping the original.
    assert!(rt.input_pointer_down(text_x + 7.0 * 11.0, y, 1, false));
    rt.input_pointer_move(text_x, y);
    rt.input_pointer_up(text_x, y, true);
    rt.frame(0.0);
    assert_eq!(rt.state().name, "one two threeone");
}

#[test]
fn a_click_inside_a_selection_collapses_it_and_a_drag_onto_itself_changes_nothing() {
    let mut rt = runtime();
    type_text(&mut rt, "abcdef");
    press(&mut rt, KeyInput::SelectAll);
    let rect = rt.presented("name").unwrap();
    let (text_x, y) = (rect.x + 8.0, rect.y + rect.h * 0.5);
    rt.input_pointer_down(text_x + 7.0 * 2.0 + 1.0, y, 1, false);
    rt.input_pointer_up(text_x + 7.0 * 2.0 + 1.0, y, false);
    assert_eq!(rt.text_selection("name"), Some((2, 2)));
    press(&mut rt, KeyInput::SelectAll);
    rt.input_pointer_down(text_x + 7.0 * 2.0, y, 1, false);
    rt.input_pointer_move(text_x + 7.0 * 3.0 + 6.0, y);
    rt.input_pointer_up(text_x + 7.0 * 3.0 + 6.0, y, false);
    assert_eq!(rt.state().name, "abcdef");
}

#[test]
fn selected_text_can_be_dropped_into_another_input() {
    let mut rt = runtime();
    type_text(&mut rt, "move me");
    press(&mut rt, KeyInput::SelectAll);
    let name = rt.presented("name").unwrap();
    let other = rt.presented("other").unwrap();
    let (x0, y0) = (name.x + 8.0 + 7.0, name.y + name.h * 0.5);
    let (x1, y1) = (other.x + 12.0, other.y + other.h * 0.5);
    rt.input_pointer_down(x0, y0, 1, false);
    rt.input_pointer_move(x1, y1);
    rt.input_pointer_up(x1, y1, false);
    rt.frame(0.0);
    assert_eq!(
        (rt.state().name.as_str(), rt.state().other.as_str()),
        ("", "move me")
    );
    assert_eq!(rt.focused_key(), Some("other"));
    // Text from outside the app lands at the pointer too.
    assert!(rt.drop_text_at(name.x + 9.0, y0, "from outside"));
    assert_eq!(rt.state().name, "from outside");
}

#[test]
fn a_long_value_scrolls_to_keep_the_caret_visible() {
    let mut rt = runtime();
    type_text(&mut rt, &"x".repeat(120));
    let region = rt
        .scene()
        .inputs
        .iter()
        .find(|r| r.key.as_deref() == Some("name"))
        .unwrap()
        .clone();
    assert!(region.scroll_x > 0.0);
    assert!(region.caret.x >= region.rect.x && region.caret.right() <= region.rect.right() + 1.0);
    press(&mut rt, KeyInput::Home);
    let region = rt
        .scene()
        .inputs
        .iter()
        .find(|r| r.key.as_deref() == Some("name"))
        .unwrap();
    assert_eq!(region.scroll_x, 0.0);
}

/// The caret as painted: a 1x19 rect with a visible fill (a blinked-off caret stays in the scene
/// with a transparent fill so the blink never rebuilds anything).
fn caret_drawn(rt: &Runtime<App>) -> bool {
    rt.scene()
        .rects
        .iter()
        .any(|r| r.rect.w == 1.0 && r.rect.h == 19.0 && r.layer == 0 && r.fill.a > 0)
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
fn the_blink_follows_real_time_across_idle_wakes() {
    // A host that sleeps to the next blink sees frames half a second apart (or much more):
    // each wake must flip the phase once, as the wall clock says.
    let mut rt = runtime();
    let start = rt.time();
    for expected in [false, true, false, true] {
        rt.frame(0.54);
        assert_eq!(caret_drawn(&rt), expected, "at {:.2}s", rt.time() - start);
    }
    assert!((rt.time() - start - 4.0 * 0.54).abs() < 1e-5);
    // A long gap lands on the phase of the real elapsed time: 10.0 s = 18 whole periods.
    let mut rt = runtime();
    rt.frame(10.0);
    assert!(
        caret_drawn(&rt),
        "10.0 s into the cycle is the 19th period (on)"
    );
    rt.frame(0.54);
    assert!(!caret_drawn(&rt));
    // The wake the runtime asked for is the next flip, however late the host runs it.
    let wait = rt.next_blink_in().unwrap();
    assert!(wait > 0.0 && wait <= 0.53, "{wait}");
}

#[test]
fn an_edit_after_an_idle_gap_restarts_the_blink_at_that_frame() {
    let mut rt = runtime();
    rt.frame(0.5);
    assert!(caret_drawn(&rt));
    // The key arrives between frames; the frame it wakes carries 0.3 s of idle time. Measured from
    // the previous restart that would be 0.8 s (off); the caret must be solid at the edit.
    assert!(rt.input_key(&KeyInput::Text("a".to_owned())));
    rt.frame(0.3);
    assert!(caret_drawn(&rt));
    let wait = rt.next_blink_in().unwrap();
    assert!(
        (wait - 0.53).abs() < 1e-6,
        "a full period after the edit: {wait}"
    );
}

#[test]
fn a_blink_flip_patches_the_retained_scene_without_running_the_view() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static VIEWS: AtomicUsize = AtomicUsize::new(0);
    fn counting_view(state: &App, cx: &mut Cx<App>) -> El {
        VIEWS.fetch_add(1, Ordering::Relaxed);
        view(state, cx)
    }
    let mut rt = Runtime::new(
        App::default(),
        counting_view,
        (400.0, 200.0),
        Env::default(),
    );
    rt.frame(0.0);
    assert!(rt.request_focus("name"));
    rt.frame(0.0);
    let views = VIEWS.load(Ordering::Relaxed);
    let (revision, rects) = (rt.scene_revision(), rt.scene().rects.len());
    let hash_on = rt.render_hash();
    for flip in 0..6 {
        assert!(rt.frame(0.54), "flip {flip} changes what is painted");
        assert_eq!(caret_drawn(&rt), flip % 2 == 1);
    }
    assert_eq!(VIEWS.load(Ordering::Relaxed), views, "the view never ran");
    assert_eq!(
        rt.scene().rects.len(),
        rects,
        "the scene is patched, not rebuilt"
    );
    assert_eq!(
        rt.scene_revision(),
        revision + 6,
        "the host re-projects the changed scene"
    );
    assert_eq!(
        rt.render_hash(),
        hash_on,
        "after an even number of flips the pixels match"
    );
    // Between flips nothing changes: no frame is reported.
    assert!(!rt.frame(0.1));
}

#[test]
fn an_element_marked_blink_follows_the_same_clock_and_restarts_when_it_moves() {
    struct Caret {
        x: f32,
    }
    fn caret_view(state: &Caret, _: &mut Cx<Caret>) -> El {
        col().size_px(200.0, 40.0).child(
            El::row()
                .size_px(2.0, 16.0)
                .fill(Color::rgb(250, 250, 250))
                .absolute(state.x, 4.0)
                .blink(),
        )
    }
    let shown = |rt: &Runtime<Caret>| rt.scene().rects.iter().any(|r| r.fill.a > 0);
    let mut rt = Runtime::new(Caret { x: 10.0 }, caret_view, (200.0, 40.0), Env::default());
    rt.frame(0.0);
    assert!(shown(&rt));
    assert!(rt.next_blink_in().is_some());
    rt.frame(0.54);
    assert!(!shown(&rt), "off phase");
    // The caret moves (the view runs, layout puts it elsewhere): solid again at once.
    rt.state_mut().x = 40.0;
    rt.frame(0.1);
    assert!(shown(&rt));
    // Hidden or shown, a rebuild keeps the phase of the clock.
    rt.frame(0.54);
    assert!(!shown(&rt));
    rt.mark_dirty();
    rt.frame(0.0);
    assert!(!shown(&rt), "a rebuild in the off phase stays off");
}

#[test]
fn the_input_is_a_textbox_with_value_and_selection_for_assistive_tech() {
    let mut rt = runtime();
    type_text(&mut rt, "Grace");
    press(&mut rt, KeyInput::Left);
    let hit = rt
        .scene()
        .hits
        .iter()
        .find(|h| h.key.as_deref() == Some("name"))
        .unwrap();
    assert_eq!(hit.role.as_deref(), Some("textbox"));
    assert!(hit.focusable);
    assert_eq!(
        hit.label.as_deref(),
        Some("Your name"),
        "the placeholder labels it"
    );
    let access = hit.access.as_ref().unwrap();
    assert_eq!(access.value.as_deref(), Some("Grace"));
    assert_eq!(access.selection, Some((4, 4)));
}

#[test]
fn clipboard_round_trip_with_sanitised_paste() {
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Pasteboard(Mutex<Option<String>>);
    impl lumen_input::Clipboard for Pasteboard {
        fn set_text(&self, text: &str) -> bool {
            *self.0.lock().unwrap() = Some(text.to_owned());
            true
        }
        fn text(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
    }
    lumen_input::install_clipboard(Arc::new(Pasteboard::default()));
    let mut rt = runtime();
    type_text(&mut rt, "cut me");
    press(&mut rt, KeyInput::SelectAll);
    assert!(press(&mut rt, KeyInput::Copy));
    assert_eq!(lumen_input::clipboard_text().as_deref(), Some("cut me"));
    assert!(press(&mut rt, KeyInput::Cut));
    assert_eq!(rt.state().name, "");
    assert!(press(&mut rt, KeyInput::Paste));
    assert_eq!(rt.state().name, "cut me");
    // A multi-line clipboard becomes one line.
    lumen_input::set_clipboard("line1\r\nline2\n\tend");
    press(&mut rt, KeyInput::SelectAll);
    press(&mut rt, KeyInput::Paste);
    assert_eq!(rt.state().name, "line1 line2  end");
    assert!(press(&mut rt, KeyInput::Undo));
    assert_eq!(rt.state().name, "cut me");
    assert!(press(&mut rt, KeyInput::Redo));
    assert_eq!(rt.state().name, "line1 line2  end");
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

#[test]
fn an_input_whose_view_value_never_changes_keeps_what_the_user_typed() {
    fn fixed(_: &(), _: &mut Cx<()>) -> El {
        col()
            .size_px(200.0, 60.0)
            .child(El::text_input("free", "start", 14.0, Color::rgb(1, 1, 1)))
    }
    let mut rt = Runtime::new((), fixed, (200.0, 60.0), Env::default());
    rt.frame(0.0);
    rt.request_focus("free");
    rt.frame(0.0);
    rt.input_key(&KeyInput::Text("!".into()));
    for _ in 0..3 {
        rt.mark_dirty();
        rt.frame(0.0);
    }
    assert_eq!(rt.text_value("free"), Some("start!"));
}

#[test]
fn dead_keys_compose_accents_and_a_cancelled_dead_key_leaves_nothing() {
    let mut rt = runtime();
    // Option+E then E (macOS) or a dead acute then `e`: the input method shows
    // the pending accent, then commits the accented letter.
    ime(&mut rt, preedit("´"));
    assert_eq!(rt.text_preedit("name"), Some("´"));
    ime(&mut rt, ImeEvent::Commit("é".into()));
    assert_eq!(rt.state().name, "é");
    // Dead key followed by Space commits the bare accent.
    ime(&mut rt, preedit("`"));
    ime(&mut rt, ImeEvent::Commit("`".into()));
    assert_eq!(rt.state().name, "é`");
    // A dead key abandoned (focus change, source switch) inserts nothing.
    ime(&mut rt, preedit("¨"));
    ime(&mut rt, ImeEvent::Clear);
    assert_eq!(rt.state().name, "é`");
    assert_eq!(rt.text_preedit("name"), None);
    // The caret is after the accents and one Backspace removes `\`` whole.
    assert!(press(&mut rt, KeyInput::Backspace));
    assert_eq!(rt.state().name, "é");
}

#[test]
fn reduced_motion_keeps_carets_solid_and_never_requests_blink_wakes() {
    struct Caret;
    fn caret_view(_: &Caret, _: &mut Cx<Caret>) -> El {
        col().size_px(200.0, 40.0).child(
            El::row()
                .size_px(2.0, 16.0)
                .fill(Color::rgb(250, 250, 250))
                .absolute(10.0, 4.0)
                .blink(),
        )
    }
    let shown = |rt: &Runtime<Caret>| rt.scene().rects.iter().any(|r| r.fill.a > 0);
    let mut rt = Runtime::new(Caret, caret_view, (200.0, 40.0), Env::default());
    rt.frame(0.0);
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    assert!(rt.reduce_motion());
    assert_eq!(rt.next_blink_in(), None);
    rt.frame(0.54);
    assert!(shown(&rt), "reduced motion keeps the caret visible");
    rt.frame(3.0);
    assert!(shown(&rt));
}
