//! Attacks a hostile workspace, a queued request or another process could try, driven through
//! the same entry points the app uses (slash commands, the CLI queue, menus, turn start).

use std::fs;
use std::sync::Arc;

use lumen_companion::cli_queue::CliRequest;
use lumen_provider::{ApprovalDecision, ApprovalRequest};

use super::support::*;
use crate::approvals::{ApprovalGate, MAIN_TURN_OWNER};
use crate::*;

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
