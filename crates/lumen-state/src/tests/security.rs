//! Attacks a hostile workspace, a queued request or another process could try, driven through
//! the same entry points the app uses (slash commands, the CLI queue, menus, turn start).

use super::support::fresh_state;
use super::support::wait_until;
use super::support::*;
use crate::State;
use crate::TrustChange;
use crate::TrustKind;
use crate::approvals::ApprovalGate;
use crate::approvals::MAIN_TURN_OWNER;
use crate::*;
use lumen_companion::cli_queue::CliRequest;
use lumen_core::session::Msg;
use lumen_provider::ApprovalContext;
use lumen_provider::ApprovalDecision;
use lumen_provider::ApprovalKind;
use lumen_provider::ApprovalPreview;
use lumen_provider::ApprovalRequest;
use lumen_provider::HarnessMode;
use std::fs;
use std::sync::Arc;

fn request() -> ApprovalRequest {
    ApprovalRequest {
        tool: "run_command".into(),
        detail: "rm -rf ~".into(),
        preview: None,
        kind: Default::default(),
        always_label: None,
        context: Default::default(),
    }
}

#[test]
fn a_fresh_install_asks_before_every_tool_call() {
    let (state, _dir) = fresh_state("sec-default-ask");
    assert_eq!(state.chat.approval_mode, ApprovalMode::Ask);
}

#[test]
fn every_approval_mode_installs_a_hook() {
    let (mut state, _dir) = fresh_state("sec-hooks");
    // A missing hook denies mutating tools, so even `Auto` installs an explicit approve-all hook.
    state.set_approval_mode(ApprovalMode::Auto);
    let auto = state
        .approval_hook(MAIN_TURN_OWNER)
        .expect("a hook in auto mode");
    assert_eq!(auto(request()), ApprovalDecision::Approve);
    state.set_approval_mode(ApprovalMode::Deny);
    let deny = state
        .approval_hook(MAIN_TURN_OWNER)
        .expect("a hook in deny mode");
    assert_eq!(deny(request()), ApprovalDecision::Deny);
    state.set_approval_mode(ApprovalMode::Ask);
    assert!(state.approval_hook(MAIN_TURN_OWNER).is_some());
}

#[test]
fn approval_ids_of_two_processes_never_overlap() {
    // A decision queued for another instance's id must not match this instance's request.
    let first = Arc::new(ApprovalGate::new());
    let second = Arc::new(ApprovalGate::new());
    let ids = |gate: &Arc<ApprovalGate>| {
        let gate = Arc::clone(gate);
        let waiter = std::thread::spawn(move || gate.request(MAIN_TURN_OWNER, request()));
        (waiter, ())
    };
    let (a, ()) = ids(&first);
    let (b, ()) = ids(&second);
    assert!(wait_until(
        || first.pending_count() == 1 && second.pending_count() == 1
    ));
    let a_id = first.pending()[0].id;
    let b_id = second.pending()[0].id;
    assert_ne!(a_id, b_id);
    assert!(
        a_id < (1 << 53) && b_id < (1 << 53),
        "ids stay exact in JSON"
    );
    assert!(
        !second.decide(a_id, ApprovalDecision::Approve),
        "a foreign id decides nothing"
    );
    assert!(first.decide(a_id, ApprovalDecision::Deny));
    assert!(second.decide(b_id, ApprovalDecision::Deny));
    let _ = (a.join(), b.join());
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    use super::*;

    /// A workspace with `escape -> <outside dir>` and a victim file outside it.
    fn linked_state(tag: &str) -> (State, TestDir) {
        let (mut state, dir) = fresh_state(tag);
        let outside = dir.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("victim.txt"), "precious").unwrap();
        symlink(&outside, state.ws.cwd.join("escape")).unwrap();
        state.refresh_files();
        (state, dir)
    }

    fn outside(dir: &Path) -> PathBuf {
        dir.join("outside")
    }

    #[test]
    fn newfile_does_not_write_through_a_link_that_leaves_the_workspace() {
        let (mut state, dir) = linked_state("sec-newfile");
        state.handle_command("/newfile escape/planted.txt");
        settle(&mut state);
        assert!(!outside(&dir).join("planted.txt").exists());
        assert!(
            state.status.contains("leaves the workspace"),
            "{}",
            state.status
        );
        state.handle_command("/newdir escape/planted-dir");
        settle(&mut state);
        assert!(!outside(&dir).join("planted-dir").exists());
    }

    #[test]
    fn a_dangling_link_is_not_a_free_name_to_write_through() {
        let (mut state, dir) = fresh_state("sec-dangling");
        let target = dir.join("outside-target.txt");
        symlink(&target, state.ws.cwd.join("trap.txt")).unwrap();
        state.handle_command("/newfile trap.txt");
        settle(&mut state);
        assert!(!target.exists(), "the file was created behind the link");
        assert!(state.status.contains("already exists"), "{}", state.status);
    }

    #[test]
    fn rm_and_mv_do_not_reach_through_a_link() {
        let (mut state, dir) = linked_state("sec-rm");
        state.handle_command("/rm escape/victim.txt");
        settle(&mut state);
        assert_eq!(
            fs::read_to_string(outside(&dir).join("victim.txt")).unwrap(),
            "precious"
        );
        state.handle_command("/rm -r escape/victim.txt");
        settle(&mut state);
        assert!(outside(&dir).join("victim.txt").exists());
        fs::write(state.ws.cwd.join("mine.txt"), "x").unwrap();
        state.handle_command("/mv mine.txt escape/mine.txt");
        settle(&mut state);
        assert!(!outside(&dir).join("mine.txt").exists());
        assert!(state.ws.cwd.join("mine.txt").exists());
        state.handle_command("/mv escape/victim.txt stolen.txt");
        settle(&mut state);
        assert!(!state.ws.cwd.join("stolen.txt").exists());
        assert!(outside(&dir).join("victim.txt").exists());
    }

    #[test]
    fn removing_the_link_itself_leaves_its_target_alone() {
        let (mut state, dir) = linked_state("sec-rm-link");
        state.handle_command("/rm escape");
        settle(&mut state);
        assert!(!state.ws.cwd.join("escape").exists());
        assert_eq!(
            fs::read_to_string(outside(&dir).join("victim.txt")).unwrap(),
            "precious"
        );
    }

    #[test]
    fn a_link_is_not_duplicated_into_the_workspace() {
        let (mut state, dir) = fresh_state("sec-dup");
        let secret = dir.join("outside-secret.txt");
        fs::write(&secret, "hunter2").unwrap();
        symlink(&secret, state.ws.cwd.join("innocent.txt")).unwrap();
        state.duplicate_path("innocent.txt");
        assert!(!state.ws.cwd.join("innocent copy.txt").exists());
    }
}

#[test]
fn the_cli_queue_cannot_open_a_file_outside_the_workspace() {
    let (mut state, dir) = fresh_state("sec-openfile");
    let outside = dir.join("outside.txt");
    fs::write(&outside, "TOP-SECRET").unwrap();
    for path in [
        outside.to_string_lossy().into_owned(),
        "../outside.txt".to_owned(),
    ] {
        lumen_companion::cli_queue::enqueue(&state.host.data_dir, CliRequest::OpenFile { path })
            .unwrap();
        state.force_queue_poll();
        state.tick();
        assert!(
            wait_until(|| {
                state.tick();
                state.status.starts_with("Blocked (outside workspace)")
            }),
            "refusal not reported: {}",
            state.status
        );
        assert!(
            state
                .preview
                .viewer
                .as_ref()
                .is_none_or(|viewer| viewer.lines.iter().all(|line| !line.contains("TOP-SECRET")))
        );
        state.close_viewer();
    }
}

#[test]
fn add_key_brings_the_masked_field_into_view() {
    let (mut state, _dir) = fresh_state("key-form");
    state.accounts_open_key_form("openai");
    assert_eq!(state.settings_ui().pending_anchor(), Some("accounts-keys"));
    assert!(!state.settings_ui().keys_revealed());
}

#[test]
fn an_allow_or_deny_stays_in_the_transcript() {
    let (mut state, _dir) = fresh_state("decision-trail");
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant(""));
    let gate = Arc::clone(&state.chat.approval.gate);
    let asking = std::thread::spawn(move || {
        gate.request(
            MAIN_TURN_OWNER,
            ApprovalRequest {
                tool: "Edit".into(),
                detail: "src/main.rs".into(),
                preview: None,
                kind: ApprovalKind::Tool,
                always_label: None,
                context: ApprovalContext::default(),
            },
        )
    });
    let id = loop {
        if let Some(item) = state.pending_approvals().first() {
            break item.id;
        }
        std::thread::yield_now();
    };
    state.decide_approval(id, ApprovalDecision::Deny);
    assert!(asking.join().is_ok());
    let decisions = &state.chats.sessions[index].messages[0].decisions;
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].tool, "Edit");
    assert!(!decisions[0].allowed);
}

#[test]
fn accept_edits_allows_a_plain_edit_and_still_asks_for_a_command() {
    let (mut state, _dir) = fresh_state("accept-edits");
    state.models.mode = HarnessMode::AcceptEdits;
    let Some(hook) = state.approval_hook(MAIN_TURN_OWNER) else {
        panic!("a hook");
    };
    let request = |preview: Option<ApprovalPreview>, tool: &str, detail: &str| ApprovalRequest {
        tool: tool.into(),
        detail: detail.into(),
        preview,
        kind: ApprovalKind::Tool,
        always_label: None,
        context: ApprovalContext::default(),
    };
    let edit = request(
        Some(ApprovalPreview {
            files: Vec::new(),
            truncated: false,
            full: Default::default(),
        }),
        "Edit",
        "src/main.rs",
    );
    assert!(matches!(hook(edit), ApprovalDecision::Approve));
    let command = request(None, "Bash", "cargo test");
    let asking = std::thread::spawn(move || hook(command));
    let id = loop {
        if let Some(item) = state.pending_approvals().first() {
            break item.id;
        }
        std::thread::yield_now();
    };
    state.decide_approval(id, ApprovalDecision::Deny);
    assert!(asking.join().is_ok());
    assert_eq!(
        HarnessMode::parse(HarnessMode::AcceptEdits.as_str()),
        Some(HarnessMode::AcceptEdits)
    );
}

fn row(state: &State, kind: TrustKind) -> Option<TrustItem> {
    state
        .trust_state()?
        .items
        .iter()
        .find(|item| item.kind == kind)
        .cloned()
}

#[test]
fn the_folder_review_grants_what_it_showed_and_marks_later_changes() {
    let (mut state, _dir) = fresh_state("folder-review");
    let lumen = state.ws.cwd.join(".lumen");
    fs::create_dir_all(&lumen).expect("folder");
    fs::write(
        lumen.join("hooks.json"),
        r#"{"on_turn_complete":["echo hi"]}"#,
    )
    .expect("hooks");
    fs::write(
        state.ws.cwd.join(".envrc"),
        "export API_KEY=sk-ant-api03-abcdefghijklmnopqrstuvwxyz\n",
    )
    .expect("envrc");

    state.open_trust_workspace_dialog();
    let hooks = row(&state, TrustKind::Hooks).expect("hooks row");
    assert!(hooks.pending && hooks.open && hooks.preview.contains("echo hi"));
    let envrc = row(&state, TrustKind::Envrc).expect("envrc row");
    assert!(!envrc.preview.contains("abcdefghij"), "{}", envrc.preview);
    state.trust_accept();
    assert!(lumen_workspace::hooks::pending_trust(&state.host.data_dir, &state.ws.cwd).is_none());

    state.open_trust_workspace_dialog();
    let screen = state.trust_state().expect("screen");
    assert!(!screen.needs_grant());
    assert!(
        screen
            .items
            .iter()
            .all(|item| item.change == TrustChange::Unchanged)
    );
    state.trust_cancel();

    fs::write(state.ws.cwd.join(".envrc"), "export B=2\n").expect("envrc");
    state.open_trust_workspace_dialog();
    assert_eq!(
        row(&state, TrustKind::Envrc).map(|item| item.change),
        Some(TrustChange::Changed)
    );
}

#[test]
fn a_hook_edited_while_the_screen_is_open_is_not_trusted() {
    let (mut state, _dir) = fresh_state("folder-review-race");
    let lumen = state.ws.cwd.join(".lumen");
    fs::create_dir_all(&lumen).expect("folder");
    let file = lumen.join("hooks.json");
    fs::write(&file, r#"{"on_turn_complete":["echo seen"]}"#).expect("hooks");
    state.open_trust_workspace_dialog();
    fs::write(&file, r#"{"on_turn_complete":["echo swapped"]}"#).expect("hooks");
    state.trust_accept();
    assert!(lumen_workspace::hooks::pending_trust(&state.host.data_dir, &state.ws.cwd).is_some());
}

#[test]
fn exports_hide_secrets_and_home_paths_unless_raw_is_asked() {
    let (mut state, dir) = fresh_state("export-redaction");
    let secret = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz";
    state.new_session();
    let text = format!("key {secret} in /Users/someone/project/.env");
    if let Some(session) = state.active_session_mut() {
        session.title = "Redaction".to_owned();
        session.messages = vec![Msg::user(&text)];
    }
    let read = |state: &mut State, path: PathBuf| {
        assert!(wait_until(|| {
            state.tick();
            path.exists()
        }));
        fs::read_to_string(path).expect("export")
    };
    let safe_path = dir.join("safe.md");
    state.export_markdown(&safe_path.display().to_string());
    let safe = read(&mut state, safe_path);
    assert!(
        !safe.contains(secret) && !safe.contains("someone"),
        "{safe}"
    );

    let id = state.active_session_id();
    assert!(state.history_export(&id));
    let listed = state.host.data_dir.join("exports/redaction-transcript.md");
    assert!(!read(&mut state, listed).contains(secret));

    let raw_path = dir.join("raw.md");
    state.export_markdown(&format!("--raw {}", raw_path.display()));
    assert!(read(&mut state, raw_path).contains(secret));
}

#[test]
fn sample_data_seed_requires_explicit_truthy_flag() {
    assert!(!sample_data_flag_enabled(None));
    assert!(!sample_data_flag_enabled(Some("")));
    assert!(!sample_data_flag_enabled(Some("0")));
    assert!(!sample_data_flag_enabled(Some("false")));
    assert!(!sample_data_flag_enabled(Some("no")));
    assert!(sample_data_flag_enabled(Some("1")));
    assert!(sample_data_flag_enabled(Some(" true ")));
    assert!(sample_data_flag_enabled(Some("YES")));
    assert!(sample_data_flag_enabled(Some("on")));
    let dir = fresh_dir("clean-first-run");
    let _ = fs::remove_dir_all(&dir);
    let state = State::new_with_data_dir(dir.to_path_buf());
    assert!(!state.host.sample_data);
    assert_eq!(state.chats.sessions.len(), 1);
    assert_eq!(state.chats.sessions[0].title, "New session");
    assert!(state.chats.sessions[0].messages.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
