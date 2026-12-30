//! Chat extras UI: find bar, reveal scroll, links, actions, queue, mentions and export, and the
//! fit of chat states that grow with their content.

use super::fit_audit::{Finding, audit_runtime};
use super::*;
use crate::state::{Clipboard, Lang, Msg, ToolNote};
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

/// The smallest window the app lays out, a narrow one and a roomy one.
const FIT_SIZES: [(f32, f32); 3] = [(600.0, 400.0), (700.0, 640.0), (1512.0, 948.0)];

/// Key prefixes of the chat's own surfaces.
const CHAT_KEYS: [&str; 10] = [
    "agent",
    "approval",
    "attention",
    "chat",
    "composer",
    "ctrl",
    "goal",
    "msg",
    "queue",
    "thread",
];

/// Audit `runtime` in German, the longest interface language, at every size: nothing of the chat
/// overflows its box, leaves its card or prints over other text. A run cut with an ellipsis is
/// the intended way to fit, and the reviewed findings of the scene sweep stay reviewed.
fn assert_chat_fits(runtime: &mut Runtime<State>, label: &str) {
    let reviewed: std::collections::BTreeSet<&str> = include_str!("fit_allow.txt")
        .lines()
        .map(str::trim)
        .collect();
    runtime.state_mut().set_language(Lang::De);
    for (width, height) in FIT_SIZES {
        runtime.state_mut().handle_resize(width, height);
        runtime.resize(width, height);
        runtime.mark_dirty();
        runtime.frame(0.0);
        let mut findings = Vec::new();
        audit_runtime(runtime, label, "", &mut findings);
        // A button the transcript's edge cuts is scrolled partly out of sight, not undersized.
        let edge = runtime
            .tree_text()
            .contains("key=chat.transcript ")
            .then(|| tree_rect(runtime.tree_text(), "key=chat.transcript "));
        let scrolled = |finding: &Finding| {
            finding.category == "small-icon-target"
                && edge.is_some_and(|(_, top, _, h)| {
                    finding.at.y <= top + 0.5 || finding.at.y + finding.at.h >= top + h - 0.5
                })
        };
        let bad: Vec<String> = findings
            .iter()
            .filter(|finding| finding.category != "text-ellipsis")
            .filter(|finding| !scrolled(finding))
            .filter(|finding| CHAT_KEYS.iter().any(|key| finding.key.starts_with(key)))
            .filter(|finding| !reviewed.contains(finding.identity().as_str()))
            .map(|finding: &Finding| format!("{} {}", finding.identity(), finding.detail))
            .collect();
        assert!(bad.is_empty(), "{label} {width}x{height}: {bad:#?}");
    }
}

/// A fresh runtime over `scene`.
fn scene_runtime(scene: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(scene);
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene(scene), "scene {scene}");
    (dir, runtime_for(state, SIZE))
}

/// A turn running over `reply`, the last message of the first chat.
fn running(reply: Msg) -> (TempDir, State) {
    let dir = temp_dir("chat-fit");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let index = state.active_index();
    if let Some(session) = state.raw().sessions.get_mut(index) {
        session.messages = vec![Msg::user("go"), reply];
    }
    state.simulate_turn(Some((index, 1)));
    (dir, state)
}

fn tool(name: &str, detail: String, status: &str) -> ToolNote {
    ToolNote {
        id: name.into(),
        parent: String::new(),
        name: name.into(),
        detail,
        status: status.into(),
        result: String::new(),
    }
}

#[test]
fn chat_cards_and_lines_hold_long_words_in_small_windows() {
    for scene in [
        "approval",
        "approval-delete",
        "approval-full",
        "approval-large",
        "chat-busy",
        "chat-chips",
        "chat-rich",
        "chat-rollup",
        "chat-starters",
        "chat-undo",
        "chat-working",
        "turn-stalled",
    ] {
        let (_dir, mut runtime) = scene_runtime(scene);
        assert_chat_fits(&mut runtime, scene);
    }
}

#[test]
fn a_very_long_step_and_a_huge_usage_figure_stay_on_their_lines() {
    let command = format!(
        "cargo test {}",
        "--features a-very-long-feature-name ".repeat(20)
    );
    let mut reply = Msg::assistant("Running.");
    reply.tools = vec![tool("run_command", command, "running")];
    let (_dir, state) = running(reply);
    assert_chat_fits(&mut runtime_for(state, SIZE), "long-step");

    let mut reply = Msg::assistant("Done.");
    reply.tokens = 987_654_321;
    reply.cached_tokens = 876_543_210;
    reply.cost_usd = 12_345.67;
    reply.usage_detail = Some(Box::default());
    let dir = temp_dir("chat-usage");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let index = state.active_index();
    if let Some(session) = state.raw().sessions.get_mut(index) {
        session.messages = vec![Msg::user("go"), reply];
    }
    let sid = state.sessions()[index].id.clone();
    // Opened, the line names all five numbers and the price.
    state.toggle_details(format!("msg.act.1.{sid}.usage"));
    assert_chat_fits(&mut runtime_for(state, SIZE), "long-usage");
}

#[test]
fn a_long_queue_stays_inside_the_chat_folded_or_not() {
    let (_dir, mut state) = running(Msg::assistant("Working."));
    for n in 0..40 {
        let prompt = format!("{n}: {}", "and then check the retry delay again ".repeat(4));
        state.handle_key(lumen_framework::KeyInput::Text(prompt));
        state.submit_from_composer();
    }
    // Past its own bound the queue refuses more; many rows either way.
    assert!(state.chat_queued_count() >= 30);
    let mut runtime = runtime_for(state, SIZE);
    assert_chat_fits(&mut runtime, "long-queue");
    runtime
        .state_mut()
        .toggle_details("chat.queue.all".to_owned());
    assert_chat_fits(&mut runtime, "long-queue-all");
}

/// Queued prompts and tasks, listed open, in windows too short for them: the composer stays
/// whole inside the window, the trays give way and page, and the transcript keeps a line.
#[test]
fn a_short_window_keeps_the_composer_above_queued_prompts_and_tasks() {
    for height in [400.0, 300.0] {
        let (_dir, mut runtime) = scene_runtime("chat-busy");
        for n in 0..20 {
            let state = runtime.state_mut();
            state.handle_key(lumen_framework::KeyInput::Text(format!("prompt {n}")));
            state.submit_from_composer();
        }
        runtime
            .state_mut()
            .toggle_details("chat.todos.expanded".to_owned());
        runtime.state_mut().handle_resize(600.0, height);
        runtime.resize(600.0, height);
        runtime.mark_dirty();
        runtime.frame(0.0);
        let text = runtime.tree_text();
        let (_, top, _, h) = tree_rect(text, "key=composer ");
        assert!(
            top >= 0.0 && top + h <= height,
            "{height}: composer {top}+{h}"
        );
        let (_, _, _, send_h) = tree_rect(text, "key=ctrl.send ");
        assert_eq!(send_h, 32.0, "{height}: send keeps its size");
        let (_, _, _, lines) = tree_rect(text, "key=chat.transcript ");
        if height >= 400.0 {
            assert!(lines >= 24.0, "{height}: transcript {lines}\n{text}");
        }
    }
    // Every queued prompt can still be reached: "more" turns the pages and returns.
    let (_dir, mut runtime) = scene_runtime("chat-busy");
    runtime.state_mut().handle_resize(1512.0, 700.0);
    runtime.resize(1512.0, 700.0);
    for n in 0..20 {
        let state = runtime.state_mut();
        state.handle_key(lumen_framework::KeyInput::Text(format!("prompt {n}")));
        state.submit_from_composer();
    }
    runtime.mark_dirty();
    runtime.frame(0.0);
    let total = runtime.state().chat_queued_count();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..=total {
        seen.extend(
            (0..total).filter(|n| runtime.tree_text().contains(&format!("key=queue.row.{n} "))),
        );
        click(&mut runtime, "queue.more");
        if seen.len() == total {
            break;
        }
    }
    assert_eq!(seen.len(), total, "{seen:?}");
}

#[test]
fn failed_and_empty_tool_calls_stay_inside_their_rows() {
    let long = "/var/folders/a/very/deeply/nested/workspace/with/a/long/path/".repeat(4);
    let mut reply = Msg::assistant("That did not work.");
    reply.tools = vec![
        tool("read_file", long.clone(), "error"),
        tool("run_command", String::new(), "done"),
        tool(
            "mcp__a_very_long_server_name__an_even_longer_tool_name",
            long,
            "error",
        ),
    ];
    let dir = temp_dir("chat-tools");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let index = state.active_index();
    if let Some(session) = state.raw().sessions.get_mut(index) {
        session.messages = vec![Msg::user("go"), reply];
    }
    let mut runtime = runtime_for(state, SIZE);
    assert_chat_fits(&mut runtime, "tools-folded");
    runtime.state_mut().handle_resize(SIZE.0, SIZE.1);
    runtime.resize(SIZE.0, SIZE.1);
    runtime.frame(0.0);
    let header = first_key(&runtime, "thread.tools.").expect("the run's header");
    click(&mut runtime, &header);
    assert_chat_fits(&mut runtime, "tools-open");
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
fn message_actions_offer_copy_feedback_and_no_edit() {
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
        "retry stays out of the settled controls"
    );
    click(&mut runtime, &copy_key);
    assert!(runtime.state().copy_feedback(&copy_key));
    assert_eq!(recorder.0.borrow().as_slice(), ["answer one"]);
    assert!(
        runtime.tree_text().contains("Copied"),
        "copy feedback names the copied state"
    );

    let dir = temp_dir("chat-actions-hover");
    let (mut state, _recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    *state.raw().hovered = Some(format!("msg.act.1.{sid}.retry"));
    let runtime = runtime_for(state, SIZE);
    assert!(
        !runtime
            .tree_text()
            .contains(&format!("msg.act.1.{sid}.retry")),
        "retry is not a hover action"
    );

    let dir = temp_dir("chat-actions-edit");
    let (mut state, _recorder) = action_state(&dir);
    let sid = state.sessions()[0].id.clone();
    *state.raw().hovered = Some(format!("msg.act.0.{sid}.edit"));
    let runtime = runtime_for(state, SIZE);
    assert!(
        !runtime
            .tree_text()
            .contains(&format!("msg.act.0.{sid}.edit")),
        "user meta has no edit action"
    );
}
