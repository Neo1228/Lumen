//! The token shake and the caching fixes, end to end with an in-process fake model.

use std::sync::{Arc, Mutex};

use lumen_common::testutil::TestDir;
use lumen_provider::{ChatEvent, ChatRequest, HarnessMode, Role};

use super::*;
use crate::chat_context::{Context, build_context_for_model_with_images};
use crate::model::{MsgImage, ToolNote};

type Seen = Arc<Mutex<Vec<ChatRequest>>>;

/// A state on a fake model of `provider` that answers "done N" and names its agent session.
fn state_on(provider: &str, tag: &str) -> (State, TestDir, Seen) {
    let dir = TestDir::with_prefix("lumen-shake", tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    state.set_workspace(&workspace);
    let seen: Seen = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(
        state.add_fake_model(provider, "fake-shake", move |request, emit| {
            let count = sink.lock().map_or(0, |mut seen| {
                seen.push(request.clone());
                seen.len()
            });
            if let Some(slot) = &request.agent_session
                && slot.id().is_none()
            {
                slot.set_id(Some(format!("agent-{count}")));
            }
            let text = format!("done {count}");
            emit(ChatEvent::Delta(text.clone()));
            emit(ChatEvent::Done { text });
        })
    );
    state.models.provider = provider.into();
    state.models.model = "fake-shake".into();
    state.new_session();
    (state, dir, seen)
}

fn send(state: &mut State, seen: &Seen, text: &str) -> ChatRequest {
    let before = seen.lock().map_or(0, |seen| seen.len());
    state.composer.draft = text.into();
    state.submit();
    lumen_common::testutil::wait_for("the turn to end", || {
        state.tick();
        !state.busy() && seen.lock().is_ok_and(|seen| seen.len() > before)
    });
    seen.lock()
        .ok()
        .and_then(|seen| seen.last().cloned())
        .expect("a request")
}

fn pasted_log(chars: usize) -> String {
    let line = "2026-12-20 10:00:00 worker finished a unit of the build without any error\n";
    format!("```log\n{}```", line.repeat(chars / line.len() + 1))
}

fn image(n: usize) -> MsgImage {
    MsgImage {
        name: format!("shot{n}.png"),
        media_type: "image/png".into(),
        sha256: format!("{n:064}"),
        bytes: 40_000,
    }
}

fn write_call(n: usize) -> ToolNote {
    ToolNote {
        id: String::new(),
        parent: String::new(),
        name: "write_file".into(),
        detail: format!("write_file src/module_{n}.rs"),
        status: "done".into(),
        result: format!(
            "wrote src/module_{n}.rs\n{}",
            "checked and formatted\n".repeat(40)
        ),
    }
}

/// A chat whose first turn pasted a 20k-character log and three images and ran a long
/// write-heavy tool loop, followed by `later` short turns.
fn fixture(later: usize) -> Vec<Msg> {
    let mut first = Msg::user(format!(
        "why is the build slow?\n{}\nsee the shots",
        pasted_log(20_000)
    ));
    first.images = (0..3).map(image).collect();
    let mut reply = Msg::assistant("I rewrote the modules.");
    reply.tools = (0..30).map(write_call).collect();
    let mut messages = vec![first, reply];
    for n in 0..later {
        messages.push(Msg::user(format!("follow-up {n}")));
        messages.push(Msg::assistant(format!("answer {n}")));
    }
    messages
}

fn set_messages(state: &mut State, messages: Vec<Msg>) {
    state.active_session_mut().expect("session").messages = messages;
}

fn messages(state: &State) -> &[Msg] {
    &state.active_session().expect("session").messages
}

fn context_of(messages: &[Msg], provider: &str) -> Context {
    build_context_for_model_with_images(messages, 200_000, provider, "claude-sonnet-4-5", &|_| {
        Vec::new()
    })
}

fn bytes(messages: &[Msg]) -> Vec<u8> {
    serde_json::to_vec(messages).expect("json")
}

fn estimate(text: &str) -> usize {
    lumen_provider::estimate_tokens("anthropic", "claude-sonnet-4-5", text)
}

#[test]
fn replayed_tool_calls_are_the_newest_in_call_order_with_the_rest_named() {
    let calls: Vec<ToolNote> = (0..12).map(write_call).collect();
    let block = tool_activity_block(&calls);
    let shown: Vec<usize> = (0..12)
        .filter(|n| block.contains(&format!("src/module_{n}.rs [done]")))
        .collect();
    let first = *shown.first().expect("a call");
    assert_eq!(shown, (first..12).collect::<Vec<_>>(), "{block}");
    assert!(
        block.contains(&format!("- {first} earlier calls omitted: write_file")),
        "{block}"
    );
    let order: Vec<usize> = shown
        .iter()
        .filter_map(|n| block.find(&format!("src/module_{n}.rs [done]")))
        .collect();
    assert!(order.is_sorted());
}

#[test]
fn shaking_the_same_session_twice_gives_identical_bytes() {
    let shaken = || {
        let mut messages = fixture(5);
        plan(&messages, false, Classes::ALL, &estimate).apply(&mut messages);
        messages
    };
    let (one, two) = (shaken(), shaken());
    assert_eq!(bytes(&one), bytes(&two));
    let (first, second) = (context_of(&one, "openai"), context_of(&two, "openai"));
    assert_eq!(first, second);
    let request: String = first.history.iter().map(|m| m.content.as_str()).collect();
    assert!(request.contains("[shaken: image shot0.png (image/png, 40000 bytes), not sent again]"));
    assert!(
        request.contains("results shaken; read_file shake:"),
        "{request}"
    );
    assert!(request.contains("lines; read_file shake:"), "{request}");
    // Planning again over the marks finds nothing more.
    assert!(plan(&one, false, Classes::ALL, &estimate).marks.is_empty());
}

#[test]
fn an_unshaken_message_writes_and_hashes_as_before() {
    let mut msg = Msg::user("hello");
    let json = serde_json::to_string(&msg).expect("json");
    assert!(
        !json.contains("shake") && !json.contains("attached"),
        "{json}"
    );
    let fingerprint = message_fingerprint(&msg);
    msg.shake.tools = true;
    assert_ne!(message_fingerprint(&msg), fingerprint);
    let json = serde_json::to_string(&msg).expect("json");
    assert!(json.contains("\"shake\":{\"tools\":true}"), "{json}");
    msg.shake = ShakeMark::default();
    assert_eq!(message_fingerprint(&msg), fingerprint);
}

#[test]
fn undo_restores_the_exact_bytes_and_preview_changes_nothing() {
    let (mut state, _dir, _seen) = state_on("openai", "undo");
    set_messages(&mut state, fixture(1));
    let before = bytes(messages(&state));
    let request = context_of(messages(&state), "openai");

    state.handle_command("/shake preview");
    assert!(
        state.status.text().contains("Would shake"),
        "{}",
        state.status.text()
    );
    assert_eq!(bytes(messages(&state)), before);

    state.handle_command("/shake");
    assert!(
        state
            .status
            .text()
            .contains("1 tool log, 1 block, 3 images"),
        "{}",
        state.status.text()
    );
    assert_ne!(context_of(messages(&state), "openai"), request);
    assert!(
        state
            .context_panel_rows()
            .iter()
            .any(|row| row.key == "context.shaken" && row.value.contains("in 2 messages"))
    );
    // The transcript itself reads as before.
    assert_eq!(messages(&state)[0].text, fixture(1)[0].text);

    state.handle_command("/shake undo");
    assert_eq!(bytes(messages(&state)), before);
    assert_eq!(context_of(messages(&state), "openai"), request);
}

#[test]
fn a_turn_with_no_new_mark_keeps_the_request_prefix_and_stores_what_it_names() {
    let (mut state, dir, seen) = state_on("openai", "prefix");
    let mut history = fixture(1);
    history[0] = Msg::user(format!("look\n{}", pasted_log(8_000)));
    set_messages(&mut state, history);
    state.handle_command("/shake");
    let first = send(&mut state, &seen, "turn k");
    let second = send(&mut state, &seen, "turn k plus one");
    let k = first.messages.len() - 1;
    assert_eq!(first.messages[k].content, "turn k");
    assert_eq!(second.messages[..=k], first.messages[..=k]);
    let shaken = &first.messages[0].content;
    let id = shaken
        .split("read_file shake:")
        .nth(1)
        .map(|rest| &rest[..32])
        .expect("an id");
    let stored = std::fs::read_to_string(dir.join(format!("data/shake/{id}.txt"))).expect("spill");
    assert!(stored.starts_with("```log") && stored.len() > 7_000);
}

#[test]
fn marks_are_ignored_where_lumen_does_not_build_the_context() {
    let (mut state, _dir, seen) = state_on("claude-cli", "external");
    let mut history = fixture(1);
    history[0].shake = ShakeMark {
        tools: true,
        images: true,
        blocks_over: 1_000,
    };
    let whole = history[0].text.clone();
    set_messages(&mut state, history);
    let request = send(&mut state, &seen, "go on");
    assert_eq!(request.messages[0].content, whole);
    assert_eq!(
        context_of(messages(&state), "ollama").history[0].content,
        whole
    );
}

#[test]
fn shake_and_compact_go_to_an_agent_that_runs_them_and_cost_nothing_otherwise() {
    let (mut state, dir, seen) = state_on("claude-cli", "forward");
    set_messages(&mut state, fixture(5));
    let rows = messages(&state).len();
    state.handle_command("/shake");
    assert_eq!(
        state.status.text(),
        "Lumen cannot trim this agent's context"
    );
    assert_eq!(messages(&state).len(), rows, "no row is added");

    let commands = dir.join("workspace/.claude/commands");
    std::fs::create_dir_all(&commands).expect("commands");
    std::fs::write(commands.join("shake.md"), "Shake your context.").expect("write");
    std::fs::write(commands.join("compact.md"), "Compact your context.").expect("write");
    for command in ["/shake", "/compact keep the plan"] {
        state.composer.draft = command.into();
        let before = seen.lock().map_or(0, |seen| seen.len());
        state.submit();
        lumen_common::testutil::wait_for("the command to reach the agent", || {
            state.tick();
            !state.busy() && seen.lock().is_ok_and(|seen| seen.len() > before)
        });
        let sent = seen.lock().ok().and_then(|seen| seen.last().cloned());
        let sent = sent.expect("request");
        assert_eq!(
            sent.messages.last().map(|m| m.content.as_str()),
            Some(command)
        );
    }
}

#[test]
fn a_note_lumen_adds_does_not_drop_the_agent_session() {
    let (mut state, _dir, seen) = state_on("claude-cli", "resume");
    send(&mut state, &seen, "first");
    state.handle_command("/help");
    let second = send(&mut state, &seen, "second");
    let slot = second.agent_session.expect("slot");
    assert_eq!(
        slot.id().as_deref(),
        Some("agent-1"),
        "resumed past the note"
    );
    // A rewritten reply is a different conversation: the agent starts over.
    let last = messages(&state).len() - 1;
    state.active_session_mut().expect("session").messages[last].text = "edited".into();
    let third = send(&mut state, &seen, "third");
    let slot = third.agent_session.expect("slot");
    assert_eq!(slot.id().as_deref(), Some("agent-3"));
}

#[test]
fn an_imported_agent_session_survives_a_note_before_its_first_turn() {
    let (mut state, _dir, seen) = state_on("claude-cli", "imported");
    set_messages(
        &mut state,
        vec![Msg::user("earlier"), Msg::assistant("reply")],
    );
    let chat = state.active_session_id();
    state.bind_chat_to_agent(&chat, "claude-cli", "from-the-cli", 2);
    state.handle_command("/help");
    let request = send(&mut state, &seen, "go on");
    let slot = request.agent_session.expect("slot");
    assert_eq!(slot.id().as_deref(), Some("from-the-cli"));
}

#[test]
fn an_attached_file_is_replayed_on_later_turns() {
    let (mut state, dir, seen) = state_on("openai", "attach");
    std::fs::write(dir.join("workspace/notes.txt"), "the cache is append only").expect("write");
    let first = send(&mut state, &seen, "read @notes.txt");
    assert!(
        first.messages[0]
            .content
            .contains("the cache is append only")
    );
    std::fs::write(dir.join("workspace/notes.txt"), "changed since").expect("write");
    let second = send(&mut state, &seen, "and again");
    assert_eq!(second.messages[0].role, Role::User);
    assert_eq!(second.messages[0].content, first.messages[0].content);
    assert_eq!(messages(&state)[0].text, "read @notes.txt");
}

#[test]
fn the_budget_reserves_what_tools_and_skills_cost() {
    let (state, dir, _seen) = state_on("openai", "fixed");
    let workspace = dir.join("workspace");
    let cost = |provider: &str| {
        state.tool_cost_tokens(provider, "fake-shake", HarnessMode::Build, &workspace)
    };
    let tools = cost("openai");
    assert!(tools > 500, "{tools}");
    assert_eq!(cost("claude-cli"), 0);
    let skill = workspace.join(".lumen/skills/release");
    std::fs::create_dir_all(&skill).expect("skill");
    std::fs::write(
        skill.join("SKILL.md"),
        format!(
            "---\nname: release\ndescription: {}\n---\n",
            "steps ".repeat(30)
        ),
    )
    .expect("write");
    assert!(cost("openai") > tools);
    assert!(cost("claude-cli") > 0);
}

#[test]
fn the_policy_weighs_pressure_cache_and_price() {
    let base = Economics {
        saved: 10_000,
        history: 20_000,
        budget: 100_000,
        suffix: 12_000,
        cold: false,
        read: 0.05,
        write: 1.25,
    };
    assert!(base.pays(), "most of the suffix goes: worth a warm break");
    let long_suffix = Economics {
        suffix: 40_000,
        ..base
    };
    assert!(!long_suffix.pays());
    assert!(
        Economics {
            cold: true,
            ..long_suffix
        }
        .pays()
    );
    assert!(
        Economics {
            history: 71_000,
            ..long_suffix
        }
        .pays()
    );
    assert!(
        !Economics {
            saved: 1_999,
            cold: true,
            ..base
        }
        .pays()
    );
    assert_eq!(cache_terms("anthropic", "claude-sonnet-5-6").ttl_secs, 300);
    assert!(cache_terms("lumen-native", "deepseek/x").ttl_secs > 3_600);
    assert_eq!(ShakeMode::parse(None), ShakeMode::Auto);
    assert_eq!(ShakeMode::parse(Some("OFF")), ShakeMode::Off);
    assert_eq!(ShakeMode::parse(Some("manual")), ShakeMode::Manual);
}

#[test]
fn the_automatic_policy_leaves_a_warm_cache_and_the_newest_turns_alone() {
    let (mut state, _dir, _seen) = state_on("openai", "auto");
    let index = state.active_index();
    let now = now_secs();
    let mut history = fixture(5);
    for msg in &mut history {
        msg.timestamp = now;
    }
    // Only a long tail after a small saving: a warm cache is worth more.
    history[0].images.clear();
    history[0].text = format!("look\n{}", pasted_log(9_000));
    history[3].text = "long answer ".repeat(3_000);
    set_messages(&mut state, history.clone());
    assert_eq!(
        state.auto_shake(index, 100_000, "openai", "fake-shake", ShakeMode::Auto),
        None
    );
    assert_eq!(bytes(messages(&state)), bytes(&history));
    // Another model has nothing cached.
    assert_eq!(
        state.auto_shake(index, 100_000, "openai", "other", ShakeMode::Manual),
        None,
        "only the policy shakes on its own"
    );
    let saved = state.auto_shake(index, 100_000, "openai", "third", ShakeMode::Auto);
    assert!(saved.is_some_and(|saved| saved >= 2_000), "{saved:?}");
    let marked = messages(&state);
    assert!(!marked[0].shake.is_none());
    assert!(marked[4..].iter().all(|msg| msg.shake.is_none()));
}

#[test]
fn a_turn_says_when_it_trimmed_older_context() {
    let (mut state, _dir, seen) = state_on("openai", "status");
    set_messages(&mut state, fixture(5));
    state.composer.draft = "next".into();
    state.submit();
    assert!(
        state
            .status
            .text()
            .starts_with("Trimmed older context (about "),
        "{}",
        state.status.text()
    );
    lumen_common::testutil::wait_for("the turn to end", || {
        state.tick();
        !state.busy() && seen.lock().is_ok_and(|seen| !seen.is_empty())
    });
}

/// The offline measurement: run with `--no-capture` to read the numbers.
#[test]
fn a_shake_cuts_the_estimated_input_of_later_requests() {
    let before = fixture(5);
    let whole = context_of(&before, "anthropic").used_tokens;
    let shaken = |manual: bool| {
        let mut messages = before.clone();
        plan(&messages, manual, Classes::ALL, &estimate).apply(&mut messages);
        context_of(&messages, "anthropic").used_tokens
    };
    let (auto, manual) = (shaken(false), shaken(true));
    println!("history per request: {whole} tokens; after auto {auto}; after /shake {manual}");
    assert!(auto * 2 < whole, "{whole} -> {auto}");
    assert!(manual <= auto);
}

/// A chat that attached `name` with `body`, followed by one short exchange.
fn attached_chat(tag: &str, name: &str, body: &str) -> (State, TestDir, Seen, ChatRequest) {
    let (mut state, dir, seen) = state_on("openai", tag);
    std::fs::write(dir.join("workspace").join(name), body).expect("attachment");
    let first = send(&mut state, &seen, &format!("read @{name} please"));
    send(&mut state, &seen, "thanks");
    settle(&mut state);
    (state, dir, seen, first)
}

/// Let the workers that store attached files finish.
fn settle(state: &mut State) {
    state.settle_background_jobs(std::time::Duration::from_secs(30));
}

/// `/shake <classes>`, and the writes it starts.
fn shake_now(state: &mut State, classes: &str) {
    state.shake_command(classes, ShakeMode::Auto);
    settle(state);
}

fn numbered(chars: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    while out.len() < chars {
        out.push_str(&format!("SECRET-{n} of the attached notes\n"));
        n += 1;
    }
    out
}

fn prompt_of(request: &ChatRequest) -> &str {
    request.messages.last().map_or("", |m| m.content.as_str())
}

fn session_json(state: &State) -> String {
    serde_json::to_string(state.active_session().expect("session")).expect("json")
}

/// The stored texts the chat's first message names.
fn stored_texts(state: &State) -> Vec<String> {
    let stored = messages(state)[0].attached.as_deref().unwrap_or_default();
    stored
        .split("read_file shake:")
        .skip(1)
        .filter_map(|rest| lumen_provider::spill::resolve(&format!("shake:{}", &rest[..32])))
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .collect()
}

#[test]
fn a_shaken_attachment_leaves_the_session_and_undo_puts_it_back() {
    // The inner fence is what a markdown file holds.
    let body = format!("```\ninner\n```\n{}", numbered(3_000));
    let (mut state, _dir, seen, first) = attached_chat("attach", "notes.md", &body);
    assert!(prompt_of(&first).contains("SECRET-40 "));
    let before = bytes(messages(&state));
    shake_now(&mut state, "blocks");
    let json = session_json(&state);
    assert!(!json.contains("SECRET-"), "{json}");
    assert!(
        stored_texts(&state)
            .iter()
            .any(|text| text.contains("SECRET-40 ")),
        "read_file shake: has the file"
    );
    let request = send(&mut state, &seen, "and now?");
    let sent = &request.messages[0].content;
    assert!(
        sent.contains("read_file shake:") && !sent.contains("SECRET-"),
        "{sent}"
    );
    state.shake_command("undo", ShakeMode::Auto);
    assert_eq!(bytes(&messages(&state)[..4]), before);
}

#[test]
fn undo_after_the_stored_attachment_is_gone_keeps_the_prompt_and_says_so() {
    let (mut state, _dir, _seen, _) = attached_chat("expired", "notes.txt", &numbered(3_000));
    shake_now(&mut state, "blocks");
    std::fs::remove_dir_all(state.host.data_dir.join("shake")).expect("collected");
    state.shake_command("undo", ShakeMode::Auto);
    let prompt = &messages(&state)[0];
    assert_eq!(prompt.text, "read @notes.txt please");
    assert_eq!(prompt.attached, None);
    assert!(!session_json(&state).contains("SECRET-"));
    assert!(
        state.status.text().contains("expired"),
        "{}",
        state.status.text()
    );
}

#[test]
fn an_over_cap_attachment_leaves_the_chat_without_a_shake() {
    let (mut state, _dir, _seen, first) = attached_chat("overcap", "big.txt", &numbered(40_000));
    assert!(prompt_of(&first).contains("SECRET-40 "));
    assert!(!session_json(&state).contains("SECRET-"));
    let next = context_of(messages(&state), "openai");
    assert!(next.history[0].content.contains("read_file shake:"));
    assert!(
        stored_texts(&state)
            .iter()
            .any(|text| text.contains("SECRET-40 "))
    );
    state.shake_command("undo", ShakeMode::Auto);
    assert!(
        !session_json(&state).contains("SECRET-"),
        "undo keeps the cap"
    );
}

#[test]
fn deleting_a_chat_removes_its_stored_attachment_unless_another_chat_refers_to_it() {
    let (mut state, _dir, _seen, _) = attached_chat("purge", "big.txt", &numbered(40_000));
    let spill_dir = state.host.data_dir.join("shake");
    let stored = || std::fs::read_dir(&spill_dir).map_or(0, Iterator::count);
    assert!(stored() > 0);
    let original = state.active_session().expect("session").clone();
    let mut copy = original.clone();
    copy.id = "copy-of-it".into();
    state.chats.sessions.push(copy);
    let delete = |state: &mut State, id: &str| {
        let at = state
            .chats
            .sessions
            .iter()
            .position(|session| session.id == id)
            .expect("chat");
        state.delete_session_now(at, false);
        state.purge_deleted_chats(false);
    };
    delete(&mut state, &original.id);
    assert!(stored() > 0, "the copy still refers to it");
    delete(&mut state, "copy-of-it");
    assert_eq!(stored(), 0);
}

#[test]
fn a_stalled_write_keeps_the_text_inline_and_never_blocks_the_ui() {
    let (mut state, _dir, _seen, _) = attached_chat("stalled", "notes.txt", &numbered(6_000));
    let gate = Arc::clone(&state.chat.context.detach_gate);
    let held = gate.lock().expect("gate");
    // Returns although the worker cannot write.
    state.shake_command("blocks", ShakeMode::Auto);
    state.tick();
    assert!(state.shake_detach_pending());
    assert!(session_json(&state).contains("SECRET-40 "));
    let sent_inline = context_of(messages(&state), "openai").history[0]
        .content
        .clone();
    drop(held);
    settle(&mut state);
    assert!(!session_json(&state).contains("SECRET-"));
    assert_eq!(
        context_of(messages(&state), "openai").history[0].content,
        sent_inline,
        "the prompt cache holds across the move"
    );
}

#[test]
fn a_failed_write_keeps_the_text_inline() {
    let (mut state, _dir, _seen, _) = attached_chat("failed", "notes.txt", &numbered(6_000));
    // A file where the store folder belongs.
    let store = state.host.data_dir.join("shake");
    let _ = std::fs::remove_dir_all(&store);
    std::fs::write(&store, "in the way").expect("blocker");
    shake_now(&mut state, "blocks");
    assert!(!state.shake_detach_pending());
    assert!(session_json(&state).contains("SECRET-40 "));
    assert_eq!(messages(&state)[0].attached_ref, None);
}

#[test]
fn a_write_that_lands_after_an_undo_changes_nothing() {
    let (mut state, _dir, _seen, _) = attached_chat("late", "notes.txt", &numbered(6_000));
    let before = bytes(messages(&state));
    let gate = Arc::clone(&state.chat.context.detach_gate);
    let held = gate.lock().expect("gate");
    state.shake_command("blocks", ShakeMode::Auto);
    state.shake_command("undo", ShakeMode::Auto);
    drop(held);
    settle(&mut state);
    assert_eq!(bytes(messages(&state)), before);
}

#[test]
fn the_shaken_count_includes_attached_files_that_left_the_chat() {
    let (state, _dir, _seen, _) = attached_chat("counted", "big.txt", &numbered(40_000));
    let (tokens, count) = shaken_totals(messages(&state), "openai", "fake-shake");
    assert!(tokens > 4_000 && count == 1, "{tokens} in {count}");
    // Every provider gets the stand-in.
    assert_eq!(shaken_totals(messages(&state), "ollama", "x").1, 1);
}
