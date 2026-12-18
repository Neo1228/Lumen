//! Chat extras UI: find bar, reveal scroll, links, actions, queued/draft chip, mentions and export.

use super::*;
use crate::state::{Clipboard, Msg, RoleKind};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (1512.0, 948.0);

#[derive(Clone, Default)]
struct Recorder(Rc<RefCell<Vec<String>>>);

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}

fn key_with(runtime: &Runtime<State>, needle: &str) -> String {
    let text = runtime.tree_text().to_owned();
    for line in text.lines() {
        if !line.contains(needle) {
            continue;
        }
        if let Some(at) = line.find("key=") {
            let rest = &line[at + 4..];
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            if end > 0 {
                return rest[..end].to_owned();
            }
        }
    }
    panic!("no keyed element matching {needle:?}:\n{text}");
}

#[test]
fn chat_find_bar_paints_count_and_buttons_step_and_close() {
    let dir = temp_dir("chat-find-bar");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("alpha Beta"));
        session.messages.push(Msg::assistant("Beta gamma beta"));
    }
    state.open_chat_find();
    state.handle_key(lumen_framework::KeyInput::Text("beta".into()));
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    for key in [
        "key=chat.find ",
        "key=chat.find.field",
        "key=chat.find.prev",
        "key=chat.find.next",
        "key=chat.find.close",
    ] {
        assert!(text.contains(key), "missing {key}:\n{text}");
    }
    assert!(text.contains("1/3"), "count painted:\n{text}");
    let active_fill = Color::rgba(0xfa, 0xcc, 0x15, 153);
    let idle_fill = Color::rgba(0xfa, 0xcc, 0x15, 128);
    assert!(
        runtime
            .scene()
            .rects
            .iter()
            .any(|rect| rect.fill == active_fill),
        "active match highlighted"
    );
    assert!(
        runtime
            .scene()
            .rects
            .iter()
            .any(|rect| rect.fill == idle_fill),
        "other matches highlighted"
    );
    click(&mut runtime, "chat.find.next");
    assert_eq!(
        runtime.state().chat_find_bar().map(|bar| bar.summary),
        Some("2/3".into())
    );
    click(&mut runtime, "chat.find.prev");
    assert_eq!(
        runtime.state().chat_find_bar().map(|bar| bar.summary),
        Some("1/3".into())
    );
    click(&mut runtime, "chat.find.close");
    assert!(!runtime.state().chat_find_is_open());
    assert!(!runtime.tree_text().contains("key=chat.find "));
}

#[test]
fn chat_find_reveals_a_match_in_an_unmeasured_row() {
    let dir = temp_dir("chat-find-unmeasured");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        for index in 0..80 {
            if index % 2 == 0 {
                session
                    .messages
                    .push(Msg::user(format!("question {index} about the stream")));
            } else {
                let text = if index == 41 {
                    "Middle answer with unique needle-xyz in it.".to_owned()
                } else {
                    format!(
                        "answer {index} with several words so it wraps across lines in the chat lane"
                    )
                };
                session.messages.push(Msg::assistant(text));
            }
        }
    }
    let session_id = state.active_session().expect("session").id.clone();
    state.open_chat_find();
    state.handle_key(lumen_framework::KeyInput::Text("needle-xyz".into()));
    let runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text();
    assert!(text.contains("needle-xyz"), "target row drawn:\n{text}");
    assert!(
        runtime.state().chat_scroll_peek(&session_id) > 0.5,
        "transcript scrolled to the match"
    );
}

#[test]
fn chat_links_open_files_in_the_viewer_and_paint_web_links() {
    let dir = temp_dir("chat-links-view");
    let workspace = dir.join("workspace");
    let file = workspace.join("src").join("lib.rs");
    let _ = std::fs::create_dir_all(file.parent().expect("parent"));
    let _ = std::fs::write(&file, "one\ntwo\nthree\n");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_workspace(&workspace);
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("open `src/lib.rs:2`"));
        session
            .messages
            .push(Msg::assistant("See https://example.com/docs for details."));
    }
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    assert!(
        text.contains("label=Open link https://example.com/docs")
            || text.contains("Open link https://example.com/docs"),
        "web URL painted as a link:\n{text}"
    );
    let key = key_with(&runtime, "Open file src/lib.rs:2");
    click(&mut runtime, &key);
    for _ in 0..20_000 {
        runtime.state_mut().tick();
        if runtime.state().inspector().viewer.is_some() {
            break;
        }
        std::thread::yield_now();
    }
    let viewer = runtime.state().inspector().viewer.expect("viewer opened");
    assert!(viewer.path.ends_with("lib.rs"), "{}", viewer.path);
    assert_eq!(viewer.selected_line, Some(1));
}

fn action_state(dir: &TempDir) -> (State, Recorder) {
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let recorder = Recorder::default();
    state.set_clipboard_backend(Box::new(recorder.clone()));
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("first prompt"));
        session.messages.push(Msg::assistant("answer one"));
    }
    (state, recorder)
}

#[test]
fn message_actions_offer_edit_and_copy_feedback() {
    let dir = temp_dir("chat-actions");
    let (state, recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    let mut runtime = runtime_for(state, SIZE);
    let copy_key = format!("msg.act.1.{sid}.copy");
    assert!(
        runtime.tree_text().contains(&copy_key),
        "latest actions visible"
    );
    assert!(
        !runtime
            .tree_text()
            .contains(&format!("msg.act.1.{sid}.retry")),
        "retry stays hidden on an idle message"
    );
    click(&mut runtime, &copy_key);
    assert!(runtime.state().copy_feedback(&copy_key));
    assert_eq!(recorder.0.borrow().as_slice(), ["answer one"]);

    let dir = temp_dir("chat-actions-hover");
    let (mut state, _recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    *state.raw().hovered = Some(format!("msg.act.1.{sid}.retry"));
    let runtime = runtime_for(state, SIZE);
    assert!(
        runtime
            .tree_text()
            .contains(&format!("msg.act.1.{sid}.retry")),
        "retry appears on hover"
    );

    let dir = temp_dir("chat-actions-edit");
    let (mut state, _recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    *state.raw().hovered = Some(format!("msg.act.0.{sid}.edit"));
    let runtime = runtime_for(state, SIZE);
    assert!(
        runtime
            .tree_text()
            .contains(&format!("msg.act.0.{sid}.edit")),
        "edit action present on hover"
    );
}

#[test]
fn queued_and_draft_indicators_and_mentions_render_in_the_composer() {
    let dir = temp_dir("chat-composer");
    let workspace = dir.join("workspace");
    let _ = std::fs::create_dir_all(&workspace);
    let _ = std::fs::write(workspace.join("lib.rs"), "fn a() {}\n");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_workspace(&workspace);
    state.simulate_turn(None);
    state.handle_key(lumen_framework::KeyInput::Text("next question".into()));
    state.submit_from_composer();
    let text = tree(state, SIZE.0, SIZE.1);
    assert!(text.contains("key=composer.queued"), "{text}");
    assert!(text.contains("1 queued"), "{text}");

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.simulate_turn(None);
    state.handle_key(lumen_framework::KeyInput::Text("typing ahead".into()));
    let text = tree(state, SIZE.0, SIZE.1);
    assert!(text.contains("Draft · Enter queues"), "{text}");

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_workspace(&workspace);
    state.handle_key(lumen_framework::KeyInput::Text("check ".into()));
    state.attach_dropped_path(&workspace.join("lib.rs"));
    assert!(
        state.composer().draft.contains("@lib.rs"),
        "{}",
        state.composer().draft
    );
    let text = tree(state, SIZE.0, SIZE.1);
    assert!(text.contains("key=composer.mention.0."), "{text}");
    assert!(text.contains("role=mark"), "{text}");
}

#[test]
fn message_navigation_highlights_and_scrolls_to_the_focused_message() {
    let dir = temp_dir("chat-nav-focus");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        for index in 0..70 {
            let role = if index % 2 == 0 {
                RoleKind::User
            } else {
                RoleKind::Assistant
            };
            session.messages.push(Msg {
                role,
                text: format!(
                    "navigable message {index} with enough words to wrap a line in the lane"
                ),
                thought: String::new(),
                thought_secs: None,
                tools: Vec::new(),
                error: false,
                tokens: 0,
                cost_usd: 0.0,
            });
        }
    }
    let session_id = state.active_session().expect("session").id.clone();
    let next = lumen_framework::Chord {
        key: lumen_framework::ChordKey::Down,
        mods: lumen_framework::ChordMods {
            shift: false,
            alt: true,
            cmd: true,
        },
    };
    for _ in 0..50 {
        assert!(state.handle_chord(next));
    }
    assert_eq!(state.chat_focused_message(), Some(49));
    let runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    assert!(
        text.contains("navigable message 49"),
        "focused message drawn:\n{text}"
    );
    assert!(
        runtime.scene().rects.iter().any(|rect| rect.fill.a == 27),
        "focused message band painted"
    );
    assert!(
        runtime.state().chat_scroll_peek(&session_id) > 0.5,
        "focused message scrolled into view"
    );
}

#[test]
fn jump_to_latest_shows_the_unread_count_when_scrolled_up() {
    let dir = temp_dir("chat-unread-badge");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        for index in 0..40 {
            session.messages.push(Msg::assistant(format!(
                "line {index} with enough text to fill space"
            )));
        }
    }
    state.jump_latest();
    *state.raw().scroll_up = 200.0;
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.push(Msg::assistant("fresh one"));
        session.messages.push(Msg::assistant("fresh two"));
    }
    assert_eq!(state.chat_unread_count(), 2);
    let text = tree(state, SIZE.0, SIZE.1);
    assert!(text.contains("key=chat.jump_latest"), "{text}");
    assert!(text.contains("2 unread"), "unread count in label:\n{text}");
}
