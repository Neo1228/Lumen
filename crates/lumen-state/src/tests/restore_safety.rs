//! Restores, deletions and queued prompts never destroy or redirect another chat's work.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lumen_provider::{ChatEvent, FileChange};

use super::support::*;
use crate::agents::AgentRole;
use crate::approvals::ApprovalMode;
use crate::*;

/// Prompts the model may finish.
type Gates = Arc<Mutex<HashSet<String>>>;

/// `edit FILE TEXT` writes FILE in the turn's folder; every turn waits to be released.
fn with_model(state: &mut State) -> Gates {
    let gates = Gates::default();
    let released = Arc::clone(&gates);
    for model in ["fake-model", "other-model"] {
        let released = Arc::clone(&released);
        assert!(state.add_fake_model("fake", model, move |request, emit| {
            let prompt = request
                .messages
                .last()
                .map(|message| message.content.clone())
                .unwrap_or_default();
            emit(ChatEvent::Delta(format!("{}:{prompt}:", request.model)));
            if prompt == "a" {
                emit(ChatEvent::ResponseHeaders(
                    lumen_provider::ResponseHeaders {
                        retry_after_secs: Some(36_000),
                        ..Default::default()
                    },
                ));
            }
            let mut words = prompt.splitn(3, ' ');
            if words.next() == Some("edit") {
                let (file, text) = (words.next().unwrap_or("f"), words.next().unwrap_or("x"));
                let path = request.cwd.join(file);
                let before = fs::read(&path).ok();
                if fs::write(&path, text).is_ok() {
                    emit(ChatEvent::FileChange(FileChange {
                        path: file.into(),
                        before,
                        after: Some(text.as_bytes().to_vec()),
                        added: 1,
                        removed: 0,
                        executable: false,
                    }));
                }
            }
            while !request.cancel.load(Ordering::SeqCst)
                && !released.lock().is_ok_and(|set| set.contains(&prompt))
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            if prompt.starts_with("limit") || prompt == "b" {
                emit(ChatEvent::Error("HTTP 429: slow down".into()));
                return;
            }
            emit(ChatEvent::Done {
                text: String::new(),
            });
        }));
    }
    state.provider = "fake".into();
    state.model = "fake-model".into();
    gates
}

fn release(gates: &Gates, prompt: &str) {
    if let Ok(mut set) = gates.lock() {
        set.insert(prompt.to_owned());
    }
}

fn folder(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(&path).expect("folder");
    lumen_common::paths::canonicalize(&path).expect("canonical")
}

fn say(state: &mut State, prompt: &str) {
    state.draft = prompt.into();
    state.submit();
}

fn chat_in(state: &mut State, dir: &Path, name: &str, prompt: &str) -> String {
    state.set_workspace(&folder(dir, name));
    state.new_session();
    let id = state.active_session_id();
    say(state, prompt);
    id
}

/// Release `prompt` and wait for every turn to end.
fn finish(state: &mut State, gates: &Gates, prompt: &str) {
    release(gates, prompt);
    wait_for(state, |s| !s.busy());
}

fn show(state: &mut State, id: &str) {
    let index = state.session_position(id).expect("session");
    state.select_session(index);
}

fn text(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn spin(state: &mut State, millis: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(millis) {
        state.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Run a subagent that edits `file` in the open folder, then leave for `elsewhere`.
fn agent_edits_then_leave(
    state: &mut State,
    gates: &Gates,
    dir: &Path,
    file: &str,
    elsewhere: &str,
) -> String {
    let prompt = format!("edit {file} byagent");
    let home = state.cwd.clone();
    assert!(state.spawn_agent(AgentRole::Worker, &prompt).is_some());
    let _ = chat_in(state, dir, elsewhere, "talk");
    let other = state.active_session_id();
    wait_for(state, |_| text(home.join(file)) == "byagent");
    release(gates, &prompt);
    finish(state, gates, "talk");
    wait_for(state, |s| s.active_agents() == 0);
    spin(state, 50);
    other
}

#[test]
fn a_subagent_edit_belongs_to_its_own_chat_and_folder() {
    let (mut state, dir) = fresh_state("safe-agent");
    let gates = with_model(&mut state);
    state.set_approval_mode(ApprovalMode::Auto);
    fs::write(folder(&dir, "b").join("notes.txt"), "mine").expect("write");
    let a = chat_in(&mut state, &dir, "a", "hi");
    finish(&mut state, &gates, "hi");
    let b = agent_edits_then_leave(&mut state, &gates, &dir, "notes.txt", "b");
    assert!(state.checkpoints.request_back(&b, 1).is_err());
    state.rewind_to_message(0);
    state.confirm_file_rewind();
    assert_eq!(text(dir.join("b/notes.txt")), "mine");
    show(&mut state, &a);
    assert_eq!(state.checkpoints.request_back(&a, 1), Ok(1));
}

#[test]
fn a_follow_up_runs_in_the_chats_own_folder() {
    let (mut state, dir) = fresh_state("safe-home");
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "hello");
    finish(&mut state, &gates, "hello");
    state.set_workspace(&folder(&dir, "b"));
    state.new_session();
    show(&mut state, &a);
    say(&mut state, "edit x.txt follow");
    finish(&mut state, &gates, "edit x.txt follow");
    assert!(dir.join("a/x.txt").exists());
    assert!(!dir.join("b/x.txt").exists());
}

/// A chat whose turn wrote `f.txt` over "original".
fn edited(state: &mut State, gates: &Gates, dir: &Path, prompt: &str) -> String {
    fs::write(folder(dir, "s").join("f.txt"), "original").expect("write");
    let id = chat_in(state, dir, "s", prompt);
    finish(state, gates, prompt);
    id
}

#[test]
fn restore_names_hand_edits_and_keeps_a_backup() {
    let (mut state, dir) = fresh_state("safe-drift");
    let gates = with_model(&mut state);
    let _a = edited(&mut state, &gates, &dir, "edit f.txt agent");
    fs::write(dir.join("s/f.txt"), "agent\nmy manual work").expect("write");
    state.rewind_to_message(0);
    assert!(state.status.contains("f.txt"), "{}", state.status);
    assert!(state.confirm_file_rewind());
    assert_eq!(text(dir.join("s/f.txt")), "original");
    let backups = dir.join("data/checkpoints/backups");
    let kept: Vec<String> = fs::read_dir(backups)
        .expect("backups")
        .flatten()
        .map(|entry| text(entry.path().join("f.txt")))
        .collect();
    assert_eq!(kept, ["agent\nmy manual work"]);
}

#[test]
fn an_edit_made_after_the_prompt_needs_a_second_confirm() {
    let (mut state, dir) = fresh_state("safe-late");
    let gates = with_model(&mut state);
    let _a = edited(&mut state, &gates, &dir, "edit f.txt agent");
    state.rewind_to_message(0);
    fs::write(dir.join("s/f.txt"), "typed later").expect("write");
    assert!(!state.confirm_file_rewind());
    assert_eq!(text(dir.join("s/f.txt")), "typed later");
    assert!(state.status.contains("f.txt"), "{}", state.status);
    assert!(state.confirm_file_rewind());
}

#[test]
fn restore_names_another_chats_later_edit_and_waits_for_writers() {
    let (mut state, dir) = fresh_state("safe-other");
    let gates = with_model(&mut state);
    let a = edited(&mut state, &gates, &dir, "edit f.txt fromA");
    state.new_session();
    say(&mut state, "edit f.txt fromB");
    wait_for(&mut state, |_| text(dir.join("s/f.txt")) == "fromB");
    show(&mut state, &a);
    state.rewind_to_message(0);
    assert!(!state.confirm_file_rewind(), "another chat is writing");
    assert_eq!(text(dir.join("s/f.txt")), "fromB");
    finish(&mut state, &gates, "edit f.txt fromB");
    show(&mut state, &a);
    let turn = state
        .checkpoint_turns()
        .first()
        .map(|turn| turn.id)
        .expect("turn");
    assert!(state.request_restore_turn_files(turn));
    assert!(state.status.contains("f.txt"), "{}", state.status);
}

#[test]
fn a_pending_restore_belongs_to_its_chat_and_dies_with_new_work() {
    let (mut state, dir) = fresh_state("safe-stale");
    let gates = with_model(&mut state);
    let a = edited(&mut state, &gates, &dir, "edit f.txt v1");
    state.rewind_to_message(0);
    state.set_workspace(&folder(&dir, "b"));
    state.new_session();
    say(&mut state, "/rewind confirm");
    assert_eq!(text(dir.join("s/f.txt")), "v1");
    show(&mut state, &a);
    say(&mut state, "edit f.txt v2");
    finish(&mut state, &gates, "edit f.txt v2");
    assert!(state.pending_file_rewind().is_none());
    say(&mut state, "/rewind confirm");
    assert_eq!(text(dir.join("s/f.txt")), "v2");
}

#[test]
fn a_deleted_chat_takes_its_queued_prompt_and_undo_returns_both() {
    let (mut state, dir) = fresh_state("safe-delete");
    let gates = with_model(&mut state);
    let _a = chat_in(&mut state, &dir, "s", "first");
    state.new_session();
    let b = state.active_session_id();
    say(&mut state, "for B");
    state.new_session();
    let c = state.active_session_id();
    let index = state.session_position(&b).expect("b");
    state.delete_session_now(index, false);
    assert_eq!(state.chat_queued_count(), 0);
    assert!(state.undo_session_delete());
    assert_eq!(state.chat_queued_count(), 1);
    finish(&mut state, &gates, "first");
    show(&mut state, &c);
    assert!(last_system_text(&state).is_empty());
}

#[test]
fn a_limit_banner_quotes_only_its_own_chats_headers() {
    let (mut state, dir) = fresh_state("safe-headers");
    let gates = with_model(&mut state);
    let _a = chat_in(&mut state, &dir, "a", "a");
    spin(&mut state, 100);
    let b = chat_in(&mut state, &dir, "b", "b");
    release(&gates, "b");
    wait_for(&mut state, |s| !s.turn.busy_in(&b));
    let banner = state.usage_limit().expect("banner");
    assert!(banner.status.is_empty(), "{}", banner.status);
    release(&gates, "a");
}

#[test]
fn queued_prompts_keep_the_model_they_were_queued_with() {
    let (mut state, dir) = fresh_state("safe-model");
    let gates = with_model(&mut state);
    let _a = chat_in(&mut state, &dir, "s", "first");
    state.new_session();
    let b = state.active_session_id();
    say(&mut state, "later");
    state.model = "other-model".into();
    release(&gates, "later");
    finish(&mut state, &gates, "first");
    wait_for(&mut state, |s| !s.busy() && s.chat_queued_count() == 0);
    show(&mut state, &b);
    let reply = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default();
    assert!(reply.starts_with("fake-model:"), "{reply}");
    assert_eq!(state.model, "other-model");
}

#[test]
fn nested_folders_have_one_writer() {
    let (mut state, dir) = fresh_state("safe-nest");
    let gates = with_model(&mut state);
    let _a = chat_in(&mut state, &dir, "root", "one");
    let _b = chat_in(&mut state, &dir, "root/sub", "two");
    assert_eq!(state.turn.running().count(), 1);
    assert_eq!(state.chat_queued_count(), 1);
    release(&gates, "one");
    release(&gates, "two");
}

#[test]
fn an_idle_chat_drops_another_chats_status_and_clear_spares_a_running_reply() {
    let (mut state, dir) = fresh_state("safe-status");
    let gates = with_model(&mut state);
    let a = chat_in(&mut state, &dir, "a", "one");
    finish(&mut state, &gates, "one");
    let b = chat_in(&mut state, &dir, "b", "running");
    spin(&mut state, 100);
    let streaming = state.status.to_string();
    show(&mut state, &a);
    spin(&mut state, 100);
    assert_ne!(state.status.to_string(), streaming);
    show(&mut state, &b);
    say(&mut state, "/clear");
    assert!(state.turn.busy_in(&b));
    assert!(
        state
            .active_session()
            .is_some_and(|s| !s.messages.is_empty())
    );
    release(&gates, "running");
}

#[test]
fn quitting_warns_that_queued_messages_are_discarded() {
    let (mut state, dir) = fresh_state("safe-quit");
    let gates = with_model(&mut state);
    let _a = chat_in(&mut state, &dir, "a", "one");
    state.new_session();
    say(&mut state, "queued");
    assert!(!state.allow_close());
    let body = state
        .confirm_state()
        .map(|confirm| confirm.body.clone())
        .unwrap_or_default();
    let warning = i18n::tr_args("checkpoint.quit.queued", &[("n", i18n::Arg::Usize(1))]);
    assert!(body.contains(&warning), "{body}");
    release(&gates, "one");
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.email=t@localhost", "-c", "user.name=t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .expect("git");
    assert!(out.status.success(), "{args:?}");
}

#[test]
fn a_worktree_with_a_running_turn_is_not_removed() {
    let (mut state, dir) = fresh_state("safe-wt");
    let gates = with_model(&mut state);
    let root = folder(&dir, "repo");
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["commit", "-qm", "first", "--allow-empty"]);
    let worktree = dir.join("repo-feat");
    let target = worktree.to_string_lossy().into_owned();
    git(&root, &["worktree", "add", "-q", "-b", "wt/feat", &target]);
    let worktree = lumen_common::paths::canonicalize(&worktree).expect("worktree");
    state.set_workspace(&worktree);
    state.enable_nav_scans();
    state.new_session();
    say(&mut state, "long task");
    state.set_workspace(&root);
    wait_for(&mut state, |s| {
        s.workspace_list_view()
            .groups
            .first()
            .is_some_and(|group| group.rows.len() == 2)
    });
    state.remove_workspace_row(&worktree.to_string_lossy());
    settle(&mut state);
    assert!(worktree.exists());
    state.new_session();
    say(
        &mut state,
        &format!("/worktree remove {}", worktree.display()),
    );
    settle(&mut state);
    assert!(worktree.exists());
    release(&gates, "long task");
}

#[test]
fn restore_keeps_a_hand_edit_made_between_turns() {
    let (mut state, dir) = fresh_state("restore-gap");
    let gates = with_model(&mut state);
    let ws = folder(&dir, "w");
    fs::write(ws.join("notes.txt"), "orig\n").expect("seed");
    state.set_workspace(&ws);
    state.new_session();
    let id = state.active_session_id();
    for prompt in ["edit notes.txt turn1", "edit other.txt o"] {
        say(&mut state, prompt);
        finish(&mut state, &gates, prompt);
    }
    fs::write(ws.join("notes.txt"), "turn1+mine").expect("hand edit");
    say(&mut state, "edit notes.txt turn3");
    finish(&mut state, &gates, "edit notes.txt turn3");
    assert!(state.checkpoints.request_message_rewind(&id, 4).is_ok());
    assert!(state.confirm_file_rewind(), "{}", state.status);
    assert_eq!(text(ws.join("notes.txt")), "turn1+mine");
}

#[test]
fn exports_of_two_chats_with_one_title_keep_both_files() {
    let (mut state, dir) = fresh_state("export-same-title");
    let exports = dir.join("data").join("exports");
    for (number, name) in [(1, "same-transcript.md"), (2, "same-transcript-2.md")] {
        state.new_session();
        if let Some(session) = state.active_session_mut() {
            session.title = "Same".into();
        }
        state.push_system(format!("chat {number}"));
        state.export_current();
        let file = exports.join(name);
        wait_for(&mut state, |_| {
            fs::read_to_string(&file).is_ok_and(|text| text.contains(&format!("chat {number}")))
        });
    }
    let first = fs::read_to_string(exports.join("same-transcript.md")).unwrap_or_default();
    assert!(first.contains("chat 1"), "{first}");
}
