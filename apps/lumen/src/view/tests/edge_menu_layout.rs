//! Edge cases of the smallest window and of what is on top: dialogs keep their keys, approval
//! cards and menus stay inside the window, part controls stay put and text keeps its contrast.

use std::cell::RefCell;
use std::rc::Rc;

use lumen_framework::{AppSpec, Color, KeyInput, deliver_queued_key, keyboard_context_menu};

use super::*;
use crate::state::{Clipboard, Lang};
use crate::theme_tokens::{contrast_ratio, set_dark};
use crate::view::theme::over;

/// The smallest window the app supports.
const SMALL: (f32, f32) = (600.0, 400.0);

fn open(scene: &str, size: (f32, f32), lang: Lang) -> (TempDir, AppSpec<State>, Runtime<State>) {
    let root = temp_dir("edge");
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut state = State::desktop_in(root.join("data"), Some(ws), true);
    state.set_language(lang);
    let spec = crate::app_spec();
    let runtime = lumen_framework::render_scene(&spec, state, Some(scene), size, 1.0)
        .unwrap_or_else(|err| panic!("scene {scene}: {err}"));
    (root, spec, runtime)
}

fn redraw(runtime: &mut Runtime<State>) {
    runtime.mark_dirty();
    runtime.frame(0.0);
}

fn rect(runtime: &Runtime<State>, key: &str) -> (f32, f32, f32, f32) {
    tree_rect(runtime.tree_text(), &format!("key={key} "))
}

fn menu_open(runtime: &Runtime<State>) -> bool {
    runtime.state().input().context_menu.is_some()
}

#[test]
fn shift_f10_on_a_confirmation_opens_no_menu_and_enter_keeps_the_session() {
    let (_dir, spec, mut runtime) = open("confirm-delete", (1200.0, 800.0), Lang::En);
    let sessions = runtime.state().sessions().len();
    runtime.state_mut().handle_key(KeyInput::Right);
    redraw(&mut runtime);
    keyboard_context_menu(&spec, &mut runtime);
    assert!(!menu_open(&runtime), "a menu opened behind the dialog");
    runtime.state_mut().handle_key(KeyInput::Down);
    runtime.state_mut().handle_key(KeyInput::Enter);
    assert_eq!(runtime.state().sessions().len(), sessions, "deleted");
}

#[test]
fn approval_answers_stay_above_the_status_bar_in_the_smallest_window() {
    for scene in [
        "approval",
        "approval-binary",
        "approval-oversize",
        "approval-large",
        "approval-large-read",
    ] {
        for (size, lang) in [
            (SMALL, Lang::En),
            (SMALL, Lang::De),
            (SMALL, Lang::Ru),
            ((600.0, 430.0), Lang::En),
        ] {
            let (_dir, _spec, runtime) = open(scene, size, lang);
            let floor = rect(&runtime, "status.files").1;
            let answers: Vec<String> = runtime
                .tree_text()
                .split_whitespace()
                .filter_map(|token| token.strip_prefix("key="))
                .filter(|key| {
                    [
                        "approval.deny.",
                        "approval.approve.",
                        "approval.unseen.",
                        "approval.read.",
                    ]
                    .iter()
                    .any(|prefix| key.starts_with(prefix))
                })
                .map(str::to_owned)
                .collect();
            assert!(answers.len() >= 2, "{scene} {size:?}: {answers:?}");
            for key in answers {
                let (_, y, _, h) = rect(&runtime, &key);
                assert!(
                    y + h <= floor,
                    "{scene} {size:?} {lang:?}: {key} ends at {} under {floor}",
                    y + h
                );
            }
        }
    }
}

/// `(part, parts)` of the note under a diff read part by part.
fn part_of(runtime: &Runtime<State>) -> (usize, usize) {
    let note = runtime
        .tree_text()
        .lines()
        .find_map(|line| line.trim().strip_prefix("Text \"Part "))
        .expect("the part note")
        .replace(',', "");
    let mut words = note.split_whitespace();
    let part = words.next().and_then(|w| w.parse().ok()).expect("part");
    let parts = words.nth(1).and_then(|w| w.parse().ok()).expect("parts");
    (part, parts)
}

#[test]
fn a_part_holds_several_lines_page_keys_turn_parts_and_the_buttons_stay_put() {
    let (_dir, _spec, mut runtime) = open("approval-large-read", SMALL, Lang::En);
    let button = |runtime: &Runtime<State>, name: &str| {
        let key = first_key_ending(runtime, name);
        (rect(runtime, &key), is_pressable(runtime, &key))
    };
    let (first, parts) = part_of(&runtime);
    // 1,806 wrapped rows of change: at least five of them on every part.
    assert!(parts <= 380, "{parts} parts");
    let turn = |runtime: &mut Runtime<State>, key: KeyInput| {
        runtime.state_mut().handle_key(key);
        redraw(runtime);
        part_of(runtime).0
    };
    while turn(&mut runtime, KeyInput::PageUp) > 1 {}
    assert!(first >= 1);
    let (next, previous) = (button(&runtime, ".next"), button(&runtime, ".previous"));
    assert!(!previous.1, "nothing before the first part");
    assert_eq!(turn(&mut runtime, KeyInput::PageDown), 2);
    assert_eq!(button(&runtime, ".next").0, next.0);
    assert_eq!(button(&runtime, ".previous").0, previous.0);
    for _ in 0..parts {
        turn(&mut runtime, KeyInput::PageDown);
    }
    assert_eq!(part_of(&runtime).0, parts);
    assert_eq!(button(&runtime, ".next"), (next.0, false));
    assert_eq!(button(&runtime, ".previous").0, previous.0);
    assert_eq!(turn(&mut runtime, KeyInput::PageUp), parts - 1);
}

fn first_key_ending(runtime: &Runtime<State>, suffix: &str) -> String {
    runtime
        .tree_text()
        .split_whitespace()
        .filter_map(|token| token.strip_prefix("key="))
        .find(|key| key.starts_with("approval.read.") && key.ends_with(suffix))
        .unwrap_or_else(|| panic!("no {suffix} button"))
        .to_owned()
}

#[test]
fn a_menu_taller_than_the_window_scrolls_to_the_keyboards_row() {
    let (_dir, spec, mut runtime) = open("approval", SMALL, Lang::En);
    assert!(runtime.focus_key_by_key("rail.more"));
    redraw(&mut runtime);
    assert!(keyboard_context_menu(&spec, &mut runtime));
    let (_, top, _, height) = rect(&runtime, "context.menu.0");
    assert!(
        top >= 6.0 && top + height <= SMALL.1 - 6.0,
        "{top}+{height}"
    );
    let rows = runtime.state().context_menu_entries("rail.more").len();
    let last = format!("context.item.{}", rows - 1);
    runtime.state_mut().handle_key(KeyInput::End);
    redraw(&mut runtime);
    let (_, y, _, h) = rect(&runtime, &last);
    assert!(y >= top && y + h <= top + height, "last row at {y}+{h}");
}

#[derive(Clone, Default)]
struct Copied(Rc<RefCell<Vec<String>>>);

impl Clipboard for Copied {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}

#[test]
fn shift_f10_in_a_text_field_edits_its_text() {
    let (_dir, spec, mut runtime) = open("skills", (1200.0, 800.0), Lang::En);
    assert!(runtime.focus_key_by_key("skills.search"));
    redraw(&mut runtime);
    assert!(keyboard_context_menu(&spec, &mut runtime));
    redraw(&mut runtime);
    let rows: Vec<&str> = ["Cut", "Copy", "Paste", "Select All"].into();
    for label in rows {
        assert!(
            runtime
                .tree_text()
                .contains(&format!("role=menuitem label=\"{label}\"")),
            "{label} missing"
        );
    }

    let (_dir, spec, mut runtime) = open("home", (1200.0, 800.0), Lang::En);
    let copied = Copied::default();
    runtime
        .state_mut()
        .set_clipboard_backend(Box::new(copied.clone()));
    runtime
        .state_mut()
        .handle_key(KeyInput::Text("hello".into()));
    assert!(runtime.focus_key_by_key("composer"));
    for label in ["Select All", "Cut"] {
        redraw(&mut runtime);
        assert!(keyboard_context_menu(&spec, &mut runtime));
        menu_click(&mut runtime, label);
        assert!(deliver_queued_key(&spec, &mut runtime) || copied.0.borrow().len() == 1);
    }
    assert_eq!(*copied.0.borrow(), ["hello"]);
    assert_eq!(runtime.state().composer().draft, "");
}

/// The text drawn inside the element `key`.
fn drawn_in(runtime: &Runtime<State>, key: &str) -> String {
    let needle = format!("key={key} ");
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut lines = runtime
        .tree_text()
        .lines()
        .skip_while(|line| !line.contains(&needle));
    let top = indent(lines.next().unwrap_or_else(|| panic!("no {key}")));
    lines
        .take_while(|line| indent(line) > top)
        .filter_map(|line| line.trim().strip_prefix("Text "))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn german_and_russian_buttons_are_not_cut_in_the_smallest_window() {
    for lang in [Lang::De, Lang::Ru] {
        for (scene, prefix) in [("skills", "skills.tab."), ("workspace-board", "board.")] {
            let (_dir, _spec, runtime) = open(scene, SMALL, lang);
            let keys: Vec<String> = runtime
                .tree_text()
                .split_whitespace()
                .filter_map(|token| token.strip_prefix("key="))
                .filter(|key| key.starts_with(prefix))
                .filter(|key| prefix == "skills.tab." || ["board.run", "board.close"].contains(key))
                .map(str::to_owned)
                .collect();
            assert!(keys.len() >= 2, "{scene}: {keys:?}");
            for key in keys {
                let text = drawn_in(&runtime, &key);
                assert!(!text.is_empty() && !text.contains('…'), "{key}: {text}");
                let (x, _, w, _) = rect(&runtime, &key);
                assert!(x + w <= SMALL.0, "{key} ends at {}", x + w);
            }
        }
    }
}

#[test]
fn a_long_file_name_stays_whole_in_the_answers_name() {
    let (_dir, _spec, mut runtime) = open("approval-binary", (1200.0, 800.0), Lang::En);
    let name = format!("{}.parquet", "quarterly_usage_export_".repeat(4));
    runtime.state_mut().rename_waiting_change(&name);
    redraw(&mut runtime);
    let key = format!(
        "approval.unseen.{}",
        runtime.state().pending_approvals()[0].id
    );
    let line = runtime
        .tree_text()
        .lines()
        .find(|line| line.contains(&format!("key={key} ")))
        .expect("the named answer")
        .to_owned();
    assert!(
        line.contains(&format!("Approve without viewing {name}\"")),
        "{line}"
    );
    let shown = drawn_in(&runtime, &key);
    assert!(
        shown.contains('…') && shown.contains(".parquet\""),
        "{shown}"
    );
}

#[test]
fn a_long_dialog_error_is_read_whole() {
    let (_dir, _spec, mut runtime) = open("confirm-delete", SMALL, Lang::En);
    let error = "could not remove /Users/someone/Documents/projects/a-rather-long-name/\
                 worktrees/feature-branch/.lumen/sessions: Operation not permitted (os error 1)";
    runtime.state_mut().set_confirm_error(error);
    redraw(&mut runtime);
    let drawn: String = drawn_in(&runtime, "confirm.dialog")
        .split('"')
        .step_by(1)
        .collect();
    for word in ["could", "permitted", "(os", "error"] {
        assert!(drawn.contains(word), "{word}: {drawn}");
    }
    let (_, y, _, h) = rect(&runtime, "confirm.accept");
    assert!(y + h <= SMALL.1, "Delete ends at {}", y + h);
}

/// The addresses of a sign-in come from its server, which may pick names of any length: the
/// answers stay on screen, and every address can be read.
#[test]
fn long_host_names_leave_the_answers_of_a_sign_in_on_screen() {
    for lang in [Lang::En, Lang::De, Lang::Ru, Lang::Ko] {
        let (_dir, _spec, mut runtime) = open("settings-mcp-long-hosts", SMALL, lang);
        let on_screen = |runtime: &Runtime<State>, key: &str| {
            let (x, y, w, h) = rect(runtime, key);
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= SMALL.0 && y + h <= SMALL.1 && h >= 24.0,
                "{lang:?} {key}: {x},{y} {w}x{h}"
            );
        };
        for key in ["confirm.cancel", "confirm.accept", "confirm.dialog"] {
            on_screen(&runtime, key);
        }
        // The body scrolls to its last word, and the answers stay where they are.
        let answers = rect(&runtime, "confirm.accept");
        let advice = lumen_i18n::tr("chat_agents.mcp.hosts_advice");
        let word = advice.split_whitespace().last().expect("words");
        let end = |runtime: &Runtime<State>| {
            let tree = runtime.tree_text();
            let dialog = tree.find("key=confirm.dialog ").expect("the dialog");
            let (_, y, _, h) = tree_rect(&tree[dialog..], &format!("{word}\""));
            y + h
        };
        assert!(end(&runtime) > answers.1, "{lang:?}: it all fits");
        runtime
            .state_mut()
            .handle_scroll_at(300.0, 200.0, -10_000.0);
        redraw(&mut runtime);
        assert_eq!(rect(&runtime, "confirm.accept"), answers, "{lang:?}");
        assert!(end(&runtime) <= answers.1, "{lang:?}: {}", end(&runtime));
    }
}

#[test]
fn settings_say_why_a_stored_sign_in_is_not_used() {
    for (scene, said) in [
        ("settings-mcp-unapproved", true),
        ("settings-mcp-sign-in", false),
    ] {
        let (_dir, _spec, runtime) = open(scene, (1280.0, 800.0), Lang::En);
        let tree = runtime.tree_text();
        assert_eq!(
            tree.contains("The stored sign-in is not used"),
            said,
            "{scene}"
        );
        let button = "settings.mcp.signin.issues";
        assert_eq!(tree.contains(&format!("{button} ")), said, "{scene}");
    }
}

/// Fill of a tinted diff row, and of its line-number gutter, over the card.
fn diff_fills(kind: lumen_provider::ChangeKindLine) -> (Color, Color) {
    let (row, gutter) = crate::view::inspector::diff_preview::tint(kind);
    let row = over(row, t().surface_raised);
    (row, over(gutter, row))
}

#[test]
fn text_and_controls_keep_their_contrast_on_every_surface_they_sit_on() {
    use crate::view::theme;
    use lumen_provider::ChangeKindLine::{Added, Removed};
    for dark in [true, false] {
        set_dark(dark);
        let at_least = |what: &str, ink: Color, on: Color, floor: f32| {
            let ratio = contrast_ratio(ink, on);
            assert!(ratio >= floor, "dark={dark} {what}: {ratio:.2}:1 < {floor}");
        };
        for kind in [Added, Removed] {
            let (_, gutter) = diff_fills(kind);
            at_least(
                "line number on its gutter",
                crate::view::inspector::diff_preview::number_ink(gutter),
                gutter,
                4.5,
            );
        }
        let surfaces = [
            t().surface,
            t().surface_raised,
            t().surface_side,
            t().fill,
            t().selected,
        ];
        for surface in surfaces {
            at_least("off switch track", t().border_strong, surface, 3.0);
        }
        at_least("off switch thumb", t().surface, t().border_strong, 3.0);
        for surface in [t().surface, t().surface_raised] {
            at_least("focused field border", t().ring, surface, 3.0);
        }
        if dark {
            continue;
        }
        at_least(
            "focused border beside a plain one",
            t().ring,
            t().border_strong,
            3.0,
        );
        // A field is filled with the wash over what it sits on.
        let field = over(t().wash, t().surface);
        for surface in surfaces.into_iter().chain([field]) {
            at_least("muted text", theme::muted(), surface, 4.5);
        }
        let code = theme::code_bg();
        let washes = [
            code,
            t().surface,
            over(crate::view::chat::select::selection_wash(), code),
            crate::view::chat::select::selection_fill(),
            diff_fills(Added).0,
            diff_fills(Removed).0,
        ];
        for surface in washes {
            for (what, ink) in [
                ("keyword", theme::code_kw()),
                ("string", theme::code_str()),
                ("number", theme::code_num()),
                ("comment", theme::code_cmt()),
                ("function", theme::code_fn()),
                ("control", theme::code_control()),
                ("constant", theme::code_constant()),
                ("type", theme::code_type()),
            ] {
                at_least(what, ink, surface, 4.5);
            }
        }
        at_least(
            "added marker",
            crate::view::inspector::source_control::git_color(crate::state::ScmKind::Added),
            diff_fills(Added).0,
            4.5,
        );
    }
    set_dark(true);
}
