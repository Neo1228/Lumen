//! The headless host end to end: a script drives focus requests, keys, IME
//! events and pointer clicks into a framework text input.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, Cx, El, Env, Runtime, col};

use crate::app::AppSpec;
use crate::headless::run_script;
use crate::input::FocusRequest;

#[derive(Default)]
struct App {
    query: String,
    menu_open: bool,
    want_focus: Option<&'static str>,
    log: Vec<String>,
}

fn view(state: &App, _: &mut Cx<App>) -> El {
    let mut root = col().size_px(320.0, 240.0).gap(8.0).child(
        El::text_input(
            "query",
            state.query.clone(),
            14.0,
            Color::rgb(240, 240, 240),
        )
        .placeholder("Search")
        .on_input(|s: &mut App, value: &str| s.query = value.to_owned())
        .on_submit(|s: &mut App, value: &str| {
            s.log.push(format!("submit:{value}"));
            s.menu_open = true;
            s.want_focus = Some("menu.first");
        }),
    );
    if state.menu_open {
        root = root.child(
            col()
                .key("menu")
                .role("menu")
                .layer(1)
                .size_px(120.0, 60.0)
                .absolute(0.0, 60.0)
                .child(
                    El::row()
                        .key("menu.first")
                        .role("menuitem")
                        .label("First")
                        .focusable(true)
                        .size_px(120.0, 30.0)
                        .on_press(|s: &mut App| {
                            s.log.push("picked".to_owned());
                            s.menu_open = false;
                        }),
                ),
        );
    }
    root
}

fn take_focus(state: &mut App) -> Option<FocusRequest> {
    state
        .want_focus
        .take()
        .map(|key| FocusRequest::Key(key.to_owned()))
}

fn script(events: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "lumen-text-script-{}-{}.json",
        std::process::id(),
        events.len()
    ));
    std::fs::write(&path, events).unwrap();
    path
}

#[test]
fn a_script_types_hangul_commits_it_and_the_app_opens_a_focused_menu() {
    let spec = AppSpec::new("text", (320.0, 240.0), App::default, view).focus_request(take_focus);
    let mut runtime = Runtime::new(App::default(), view, (320.0, 240.0), Env::default());
    runtime.frame(0.0);
    let path = script(
        r#"[
        {"type": "focus", "key": "query"},
        {"type": "text", "text": "ab"},
        {"type": "preedit", "text": "ㅎ"},
        {"type": "preedit", "text": "하"},
        {"type": "preedit", "text": "한"},
        {"type": "commit", "text": "한"},
        {"type": "preedit", "text": "ㄱ"},
        {"type": "preedit", "text": ""},
        {"type": "commit", "text": "글"},
        {"type": "key", "key": "Backspace"},
        {"type": "text", "text": "!"}
    ]"#,
    );
    run_script(&mut runtime, &spec, &path).unwrap();
    assert_eq!(runtime.state().query, "ab한!");
    assert_eq!(runtime.text_preedit("query"), None);

    // Enter submits; the app asks (through the `focus_request` callback) for
    // the first menu item, which exists only after the view re-runs.
    let path = script(r#"[{"type": "key", "key": "Enter"}]"#);
    run_script(&mut runtime, &spec, &path).unwrap();
    assert_eq!(runtime.state().log, ["submit:ab한!"]);
    runtime.frame(0.0);
    assert_eq!(runtime.focused_key(), Some("menu.first"));
    assert!(runtime.focus_visible());
    assert!(
        runtime
            .accessibility_tree()
            .contains("key=menu.first role=menuitem")
    );

    // Activate it and the focus returns to the search field.
    let path =
        script(r#"[{"type": "click", "key": "menu.first"}, {"type": "wait", "seconds": 0.05}]"#);
    run_script(&mut runtime, &spec, &path).unwrap();
    assert_eq!(runtime.state().log, ["submit:ab한!", "picked"]);
    assert_eq!(runtime.focused_key(), Some("query"));
}

#[test]
fn clicking_a_field_in_a_script_places_the_caret_and_unknown_keys_are_errors() {
    let spec = AppSpec::new("text", (320.0, 240.0), App::default, view);
    let mut runtime = Runtime::new(App::default(), view, (320.0, 240.0), Env::default());
    runtime.frame(0.0);
    let path = script(
        r#"[{"type": "click", "key": "query"}, {"type": "text", "text": "hello"},
            {"type": "key", "key": "Home"}, {"type": "text", "text": ">"}]"#,
    );
    run_script(&mut runtime, &spec, &path).unwrap();
    assert_eq!(runtime.state().query, ">hello");

    let bad = script(r#"[{"type": "key", "key": "HyperGlyph"}]"#);
    let error = run_script(&mut runtime, &spec, &bad).unwrap_err();
    assert!(
        error.to_string().contains("unsupported script event"),
        "{error}"
    );
    let missing = script(r#"[{"type": "text"}]"#);
    assert!(run_script(&mut runtime, &spec, &missing).is_err());
}
