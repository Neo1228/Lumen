//! Edge cases of compaction, shake, the context meter and deleted chats: nothing may hide
//! history from the model, and a deleted chat may not outlive its undo window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_common::testutil::{TestDir, wait_for};
use lumen_provider::{ChatEvent, ChatRequest, FileChange, FileContent, ToolActivity, spill};

use super::*;
use crate::chat_compact::{
    is_pending_summary, pending_summary, pinned_summary, summary_transcript,
};
use crate::chat_context::{build_context_for_model, estimate_messages_for_model, live_start};
use crate::chat_shake::ShakeMode;
use crate::model::{COMPACT_MARKER, Msg};
use crate::session_undo::UNDO_WINDOW;
use lumen_core::session::ToolStatus;

type Seen = Arc<Mutex<Vec<ChatRequest>>>;

const MODEL: &str = "fake-edge";

/// Register `respond` as the model of `provider` and select it; returns what it was asked.
fn fake(
    state: &mut State,
    provider: &str,
    respond: impl Fn(&ChatRequest, &mut dyn FnMut(ChatEvent)) + Send + Sync + 'static,
) -> Seen {
    let seen: Seen = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(state.add_fake_model(provider, MODEL, move |request, emit| {
        if let Ok(mut seen) = sink.lock() {
            seen.push(request.clone());
        }
        respond(request, emit);
    }));
    state.models.provider = provider.into();
    state.models.model = MODEL.into();
    seen
}

fn open(dir: &TestDir) -> State {
    let mut state = State::new_with_data_dir(dir.join("data"));
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    state.set_workspace(&workspace);
    state
}

fn fresh(tag: &str) -> (State, TestDir) {
    let dir = TestDir::with_prefix("lumen-chat-edge", tag);
    let mut state = open(&dir);
    state.new_session();
    (state, dir)
}

fn is_summary(request: &ChatRequest) -> bool {
    request.system.contains("compact an earlier conversation")
}

fn answer(emit: &mut dyn FnMut(ChatEvent), text: &str) {
    emit(ChatEvent::Delta(text.to_owned()));
    emit(ChatEvent::Done {
        text: text.to_owned(),
    });
}

/// Hold the worker until `release` is set or its request is cancelled.
fn hold(request: &ChatRequest, release: &AtomicBool) {
    while !release.load(Ordering::SeqCst) && !request.cancel.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Far more than the fake model's budget, so the next turn compacts.
fn long_chat(state: &mut State) {
    let session = state.active_session_mut().expect("session");
    for index in 0..30 {
        let body = format!("message {index} {}", "x".repeat(5_000));
        session.messages.push(if index % 2 == 0 {
            Msg::user(body)
        } else {
            Msg::assistant(body)
        });
    }
}

fn submit(state: &mut State, text: &str) {
    state.composer.draft = text.into();
    state.submit();
}

fn settle(state: &mut State) {
    // A stopped turn is not busy, but it settles (and retires its placeholder) only once the
    // provider thread has ended, which a slow machine reaches later.
    wait_for("the turn and compaction to end", || {
        state.tick();
        let stopping =
            state.chat.turn.sessions().iter().any(|id| {
                state.chat.turn.chat(id).is_some_and(|machine| {
                    machine.kind() == crate::turn_machine::PhaseKind::Stopping
                })
            });
        !state.chat.turn.busy() && !stopping && !state.chat.context.compacting
    });
}

fn asked(seen: &Seen) -> usize {
    seen.lock().map_or(0, |seen| seen.len())
}

fn requests(seen: &Seen) -> Vec<ChatRequest> {
    seen.lock().map(|seen| seen.clone()).unwrap_or_default()
}

/// Everything a request carries, as one text.
fn sent(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn messages(state: &State) -> &[Msg] {
    &state.active_session().expect("session").messages
}

fn assert_no_placeholder(state: &State) {
    assert!(
        messages(state).iter().all(|msg| !is_pending_summary(msg)),
        "a placeholder nothing will fill was left"
    );
}

/// A model whose first summary never arrives and whose later ones do.
fn stuck_once(state: &mut State) -> Seen {
    stuck_until(state, Arc::default())
}

/// [`stuck_once`], whose first summary gives up when `release` is set.
fn stuck_until(state: &mut State, release: Arc<AtomicBool>) -> Seen {
    let stuck = AtomicBool::new(true);
    fake(state, "fake", move |request, emit| {
        if !is_summary(request) {
            answer(emit, "reply");
        } else if stuck.swap(false, Ordering::SeqCst) {
            hold(request, &release);
        } else {
            answer(emit, "SUMMARY");
        }
    })
}

/// The next turn still has the whole chat: its summary is made from the first message on.
fn assert_history_reaches_the_model(state: &mut State, seen: &Seen) {
    let before = asked(seen);
    submit(state, "next");
    settle(state);
    let after = requests(seen);
    let next = &after[before..];
    assert!(
        next.iter()
            .any(|request| sent(request).contains("message 0 ")),
        "the earlier chat no longer reaches the model"
    );
}

#[test]
fn stopping_an_automatic_compaction_leaves_no_placeholder() {
    let (mut state, _dir) = fresh("stop");
    let seen = stuck_once(&mut state);
    long_chat(&mut state);
    submit(&mut state, "go");
    wait_for("the summary call", || asked(&seen) == 1);
    state.stop();
    settle(&mut state);
    assert_no_placeholder(&state);
    assert_history_reaches_the_model(&mut state, &seen);
}

#[test]
fn stopping_after_the_summary_arrived_keeps_it() {
    let (mut state, _dir) = fresh("stop-late");
    let seen = fake(&mut state, "fake", |request, emit| {
        if is_summary(request) {
            answer(emit, "SUMMARY");
        } else {
            hold(request, &AtomicBool::new(false));
        }
    });
    long_chat(&mut state);
    submit(&mut state, "go");
    // Not ticked: the summary is in the channel when Stop is pressed.
    wait_for("the real request", || asked(&seen) == 2);
    state.stop();
    settle(&mut state);
    assert_no_placeholder(&state);
    assert!(
        messages(&state)
            .iter()
            .any(|msg| msg.text == format!("{COMPACT_MARKER}\nSUMMARY"))
    );
}

#[test]
fn quitting_during_a_compaction_loses_nothing() {
    for command in ["go", "/compact"] {
        let (mut state, dir) = fresh("quit");
        let release = Arc::new(AtomicBool::new(false));
        let seen = stuck_until(&mut state, Arc::clone(&release));
        long_chat(&mut state);
        submit(&mut state, command);
        wait_for("the summary call", || asked(&seen) == 1);
        state.save();
        state.quit_as_the_app_does();
        release.store(true, Ordering::SeqCst);
        let mut state = open(&dir);
        assert_no_placeholder(&state);
        assert_eq!(live_start(messages(&state)), 0, "{command}");
        let seen = stuck_once(&mut state);
        // The first summary of this process sticks too: ask once and stop it.
        submit(&mut state, "warm up");
        wait_for("the summary call", || asked(&seen) == 1);
        state.stop();
        settle(&mut state);
        assert_history_reaches_the_model(&mut state, &seen);
    }
}

#[test]
fn a_loaded_pending_summary_is_dropped() {
    let (mut state, dir) = fresh("load");
    long_chat(&mut state);
    state
        .active_session_mut()
        .expect("session")
        .messages
        .insert(20, Msg::system(pending_summary(20)));
    state.save();
    drop(state);
    let state = open(&dir);
    assert_eq!(messages(&state).len(), 31, "the row stays, as a note");
    assert_no_placeholder(&state);
    assert_eq!(live_start(messages(&state)), 0);
}

#[test]
fn a_fork_during_compact_carries_no_placeholder() {
    let (mut state, _dir) = fresh("fork");
    let release = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&release);
    let seen = fake(&mut state, "fake", move |request, emit| {
        hold(request, &gate);
        answer(emit, "SUMMARY");
    });
    long_chat(&mut state);
    let source = state.active_session_id();
    submit(&mut state, "/compact");
    wait_for("the summary call", || asked(&seen) == 1);
    submit(&mut state, "/fork");
    assert_ne!(state.active_session_id(), source, "forked");
    assert_no_placeholder(&state);
    let whole = estimate_messages_for_model(messages(&state), "fake", MODEL);
    assert!(
        build_context_for_model(messages(&state), 1_000_000, "fake", MODEL)
            .history
            .iter()
            .any(|message| message.content.starts_with("message 0 ")),
        "{whole}"
    );
    release.store(true, Ordering::SeqCst);
    settle(&mut state);
    let at = state.chats.session_position(&source).expect("source");
    assert!(
        state.chats.sessions[at]
            .messages
            .iter()
            .any(|msg| msg.text == format!("{COMPACT_MARKER}\nSUMMARY"))
    );
}

#[test]
fn a_second_window_sends_the_history_while_another_compacts() {
    let (mut first, dir) = fresh("windows");
    let release = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&release);
    let first_seen = fake(&mut first, "fake", move |request, emit| {
        hold(request, &gate);
        answer(emit, "SUMMARY");
    });
    long_chat(&mut first);
    let chat = first.active_session_id();
    first.save();
    first.flush_saves();
    let mut second = open(&dir);
    submit(&mut first, "/compact");
    wait_for("the summary call", || asked(&first_seen) == 1);
    first.save();
    first.flush_saves();
    second.ingest_external_sessions();
    let at = second.chats.session_position(&chat).expect("same chat");
    assert!(
        second.chats.sessions[at]
            .messages
            .iter()
            .any(is_pending_summary),
        "the second window sees the running compaction"
    );
    second.select_session(at);
    let seen = fake(&mut second, "fake", |_, emit| answer(emit, "reply"));
    assert_history_reaches_the_model(&mut second, &seen);
    release.store(true, Ordering::SeqCst);
    settle(&mut first);
}

#[test]
fn a_summary_that_says_compacting_is_not_the_placeholder() {
    let (mut state, _dir) = fresh("says-compacting");
    fake(&mut state, "fake", |_, emit| answer(emit, "NEW"));
    let old = pinned_summary("We fixed Compacting context status");
    {
        let session = state.active_session_mut().expect("session");
        session.messages.push(Msg::system(old.clone()));
        for index in 0..10 {
            session.messages.push(if index % 2 == 0 {
                Msg::user(format!("turn {index}"))
            } else {
                Msg::assistant(format!("reply {index}"))
            });
        }
    }
    submit(&mut state, "/compact");
    settle(&mut state);
    assert_eq!(messages(&state)[0].text, old);
    let new: Vec<usize> = (0..messages(&state).len())
        .filter(|&at| messages(&state)[at].text.ends_with("NEW"))
        .collect();
    assert_eq!(new.len(), 1);
    assert_eq!(live_start(messages(&state)), new[0]);
    assert!(
        messages(&state)
            .iter()
            .all(|msg| !msg.text.contains("earlier messages…"))
    );
}

#[test]
fn the_meter_drops_after_compaction() {
    let (mut state, _dir) = fresh("meter");
    fake(&mut state, "fake", |_, emit| answer(emit, "reply"));
    long_chat(&mut state);
    let before = state.context_summary().history_tokens;
    assert!(state.compact_current(""));
    let after = state.context_summary().history_tokens;
    assert!(after < before / 4, "{before} -> {after}");
    assert_eq!(
        after,
        estimate_messages_for_model(messages(&state), "fake", MODEL)
    );
}

#[test]
fn a_prompt_that_overflowed_does_not_ride_along() {
    let mut error = Msg::assistant("the request is too long");
    error.error = true;
    let failed = [Msg::user("y".repeat(1_000_000)), error];
    let context = build_context_for_model(&failed, 10_000, "fake", MODEL);
    assert!(context.used_tokens <= 10_000, "{}", context.used_tokens);
    assert_eq!(context.history.len(), 1);
    assert!(context.history[0].content.contains("characters truncated"));
    // A long message whose turn went through is sent as it was.
    let answered = [Msg::user("y".repeat(1_000_000)), Msg::assistant("done")];
    let context = build_context_for_model(&answered[..1], 10_000, "fake", MODEL);
    assert_eq!(context.history[0].content.len(), 1_000_000);
}

fn log_block(lines: usize) -> String {
    format!(
        "```log\n{}```",
        "2026-12-20 10:00:00 worker finished a unit of the build\n".repeat(lines)
    )
}

#[test]
fn a_manual_shake_reaches_a_prompt_that_failed() {
    let (mut state, _dir) = fresh("shake-failed");
    fake(&mut state, "openai", |_, emit| answer(emit, "reply"));
    let mut error = Msg::assistant("the request is too long");
    error.error = true;
    state.active_session_mut().expect("session").messages =
        vec![Msg::user(format!("why?\n{}", log_block(500))), error];
    state.shake_command("", ShakeMode::Auto);
    assert!(
        !messages(&state)[0].shake.is_none(),
        "{}",
        state.status.text()
    );
}

#[test]
fn undo_holds_through_the_next_turn() {
    let (mut state, _dir) = fresh("undo");
    fake(&mut state, "openai", |_, emit| answer(emit, "reply"));
    {
        let session = state.active_session_mut().expect("session");
        for turn in 0..6 {
            session
                .messages
                .push(Msg::user(format!("log {turn}\n{}", log_block(200))));
            session.messages.push(Msg::assistant("seen"));
        }
    }
    let index = state.active_index();
    // A budget the history is well over 70% of: the policy wants to cut at once.
    let auto = |state: &mut State| state.auto_shake(index, 4_000, "openai", MODEL, ShakeMode::Auto);
    assert!(auto(&mut state).is_some(), "the policy cuts this chat");
    state.shake_command("undo", ShakeMode::Auto);
    assert_eq!(auto(&mut state), None);
    assert!(messages(&state).iter().all(|msg| msg.shake.is_none()));
    // Shaking by hand ends the hold.
    state.shake_command("", ShakeMode::Auto);
    assert!(messages(&state).iter().any(|msg| !msg.shake.is_none()));
    assert!(state.shake_held().is_empty());
}

#[test]
fn an_unwritable_store_names_no_id() {
    let (mut state, dir) = fresh("unwritable");
    let seen = fake(&mut state, "openai", |_, emit| answer(emit, "reply"));
    // A file where the folder of stored texts would go: nothing can be written.
    std::fs::write(dir.join("data/shake"), "not a folder").expect("block the store");
    let block = log_block(200);
    let mut first = Msg::user(format!("log\n{block}"));
    first.shake.blocks_over = 1_000;
    state.active_session_mut().expect("session").messages = vec![first, Msg::assistant("seen")];
    submit(&mut state, "go on");
    settle(&mut state);
    let request = requests(&seen).pop().expect("a request");
    assert!(
        !sent(&request).contains("shake:"),
        "names a text not stored"
    );
    assert!(sent(&request).contains(&block), "sends it whole instead");
}

#[test]
fn a_looped_turn_does_not_calibrate() {
    let measured = |tools: bool| {
        let (mut state, _dir) = fresh("calibrate");
        fake(&mut state, "ollama", move |_, emit| {
            if tools {
                emit(ChatEvent::Tool(ToolActivity {
                    name: "read_file".into(),
                    detail: "read_file a.rs".into(),
                    status: ToolStatus::Done,
                    result: "ok".into(),
                    id: "call-1".into(),
                    parent: String::new(),
                }));
            }
            emit(ChatEvent::Usage {
                input_tokens: 500_000,
                output_tokens: 10,
                cached_input_tokens: 0,
                cost_usd: 0.0,
            });
            answer(emit, "reply");
        });
        let history = vec![Msg::user("word ".repeat(4_000)), Msg::assistant("seen")];
        state.active_session_mut().expect("session").messages = history.clone();
        let before = state.context_summary().history_tokens;
        submit(&mut state, "go on");
        settle(&mut state);
        state.active_session_mut().expect("session").messages = history;
        state.chat.context.invalidate();
        (before, state.context_summary().history_tokens)
    };
    let (before, after) = measured(false);
    assert!(
        after > before,
        "one request calibrates: {before} -> {after}"
    );
    let (before, after) = measured(true);
    assert_eq!(after, before, "a summed loop does not");
}

/// A chat that shook a pasted block, and the file that holds it.
fn chat_with_a_stored_block(state: &mut State, dir: &TestDir) -> std::path::PathBuf {
    let block = "```env\nAPI_PASSWORD=hunter2-do-not-keep\n```";
    let mut first = Msg::user(format!("config\n{block}"));
    first.shake.blocks_over = 1;
    let session = state.active_session_mut().expect("session");
    session.messages = vec![first, Msg::assistant("seen")];
    spill::set_root(&dir.join("data/shake"));
    let id = spill::put(block).expect("stored");
    dir.join(format!("data/shake/{id}.txt"))
}

#[test]
fn a_deleted_chat_takes_its_spills() {
    let (mut state, dir) = fresh("purge");
    let file = chat_with_a_stored_block(&mut state, &dir);
    let chat = state.active_session_id();
    state.store.clock.freeze();
    state.delete_current_now(false);
    state.tick();
    assert!(file.exists(), "undo still needs it");
    assert!(state.undo_session_delete());
    let at = state.chats.session_position(&chat).expect("restored");
    state.delete_session_now(at, false);
    state.store.clock.advance(UNDO_WINDOW);
    wait_for("the stored text to go", || {
        state.tick();
        !file.exists()
    });
    assert!(!state.undo_session_delete());
}

#[test]
fn quitting_right_after_a_delete_takes_the_spills() {
    let (mut state, dir) = fresh("purge-quit");
    let file = chat_with_a_stored_block(&mut state, &dir);
    state.delete_current_now(false);
    drop(state);
    assert!(!file.exists());
}

#[test]
fn a_failed_compaction_is_still_billed() {
    let (mut state, _dir) = fresh("billed");
    fake(&mut state, "fake", |_, emit| {
        emit(ChatEvent::Usage {
            input_tokens: 1_000,
            output_tokens: 10,
            cached_input_tokens: 0,
            cost_usd: 0.5,
        });
        emit(ChatEvent::Error("overloaded".into()));
    });
    long_chat(&mut state);
    submit(&mut state, "/compact");
    settle(&mut state);
    assert!(
        (state.chats.total_cost - 0.5).abs() < 1e-9,
        "{}",
        state.chats.total_cost
    );
}

#[test]
fn compaction_sees_attached_content() {
    let mut prompt = Msg::user("look at @notes.txt");
    prompt.attached = Some("look at @notes.txt\n<file>UNIQUE-CONTENT</file>".into());
    let transcript = summary_transcript(&[prompt], "fake", MODEL);
    assert!(transcript.contains("UNIQUE-CONTENT"), "{transcript}");
}

#[test]
fn one_of_anything_is_said_in_the_singular() {
    use lumen_i18n::{Arg, Language, tr_args};
    let one = [
        ("tools", Arg::Usize(1)),
        ("blocks", Arg::Usize(1)),
        ("images", Arg::Usize(1)),
        ("messages", Arg::Usize(1)),
        ("tokens", Arg::Str("40")),
    ];
    for (language, words) in [
        (
            Language::En,
            ["1 message:", "1 tool log,", "1 block,", "1 image,"],
        ),
        (
            Language::De,
            [
                "1 Nachricht ",
                "1 Werkzeugprotokoll,",
                "1 Block,",
                "1 Bild,",
            ],
        ),
        (
            Language::Fr,
            ["1 message ", "1 journal", "1 bloc,", "1 image,"],
        ),
        (
            Language::Es,
            ["1 mensaje:", "1 registro ", "1 bloque,", "1 imagen,"],
        ),
        (
            Language::Pt,
            ["1 mensagem ", "1 registro ", "1 bloco,", "1 imagem,"],
        ),
    ] {
        lumen_i18n::set_current(language);
        let restored = tr_args("shake.restored", &one);
        assert!(restored.contains(words[0]), "{restored}");
        let shaken = tr_args("shake.status", &one);
        for word in &words[1..] {
            assert!(shaken.contains(word), "{shaken}");
        }
    }
}

/// Checkpoints name a reply by its row, and compaction adds a row above the newest replies.
#[test]
fn a_checkpoint_stays_on_its_reply_after_compaction() {
    let (mut state, dir) = fresh("checkpoint");
    long_chat(&mut state);
    let chat = state.active_session_id();
    let workspace = dir.join("workspace");
    let reply = 29;
    state.checkpoint_begin_turn(&chat, reply, &workspace);
    std::fs::write(workspace.join("a.txt"), "new").expect("write");
    state.checkpoint_record_change(
        &chat,
        FileChange {
            path: "a.txt".into(),
            before: FileContent::Absent,
            after: FileContent::Bytes(b"new".to_vec()),
            added: 1,
            removed: 0,
            executable: false,
        },
    );
    state.checkpoint_commit_turn(&chat).expect("a checkpoint");
    assert!(state.turn_checkpoint(&chat, reply).is_some());
    let text = messages(&state)[reply].text.clone();
    for _ in 0..2 {
        assert!(state.compact_current(""));
        long_chat(&mut state);
    }
    let at = messages(&state)
        .iter()
        .position(|msg| msg.text == text)
        .expect("the reply");
    assert!(at > reply, "compaction moved it");
    assert!(
        state.turn_checkpoint(&chat, at).is_some(),
        "its checkpoint followed"
    );
}

/// Rewind takes rows away: nothing may keep pointing at them.
#[test]
fn a_rewind_drops_the_selection_the_hits_and_the_scroll_into_removed_rows() {
    let (mut state, _dir) = fresh("cut");
    {
        let session = state.active_session_mut().expect("session");
        for turn in 0..4 {
            session.messages.push(Msg::user(format!("needle {turn}")));
            session.messages.push(Msg::assistant("seen"));
        }
    }
    state.open_chat_find();
    state.handle_key(lumen_input::KeyInput::Text("needle".into()));
    let count = |state: &State| state.chat_find_bar().map_or(0, |bar| bar.match_count);
    assert_eq!(count(&state), 4);
    state.chat_select_all();
    state.transcript.scroll_up = 500.0;
    assert!(state.rewind_to_message(4));
    assert!(!state.has_chat_selection(), "it reached the removed rows");
    assert_eq!(count(&state), 2);
    assert!(state.transcript.scroll_up.abs() < f32::EPSILON);
}
