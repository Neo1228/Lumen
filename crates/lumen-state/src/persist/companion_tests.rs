//! The phone snapshot with several windows on one data folder, and past the size the phone
//! server reads.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_common::testutil::TestDir;
use lumen_core::paths::COMPANION_STATE_FILE;
use serde_json::Value;

use crate::State;
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};

/// The most the phone server reads; a larger snapshot shows as an empty computer.
const PHONE_LIMIT: usize = 2 * 1024 * 1024;

fn snapshot(data: &Path) -> Value {
    let bytes = std::fs::read(data.join(COMPANION_STATE_FILE)).expect("snapshot");
    assert!(bytes.len() <= PHONE_LIMIT, "{} bytes", bytes.len());
    serde_json::from_slice(&bytes).expect("json")
}

fn folder(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("dir");
    lumen_common::paths::canonicalize(&dir).expect("canonical")
}

fn workspaces(state: &Value) -> Vec<String> {
    state["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|workspace| workspace["path"].as_str().map(str::to_owned))
        .collect()
}

fn session_ids(state: &Value) -> Vec<String> {
    state["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|session| session["id"].as_str().map(str::to_owned))
        .collect()
}

/// Two windows on one data folder, each in its own project; the first one is mid-turn.
fn two_windows(tag: &str) -> (TestDir, State, State, String, String) {
    let root = TestDir::with_prefix("lumen-companion-merge", tag);
    let data = folder(&root, "data");
    let mut first = State::new_with_data_dir(data.clone());
    let mut second = State::new_with_data_dir(data);
    let (one, two) = (folder(&root, "one"), folder(&root, "two"));
    first.set_workspace(&one);
    first.simulate_turn(None);
    first.save();
    second.set_workspace(&two);
    let one = one.to_string_lossy().into_owned();
    let two = two.to_string_lossy().into_owned();
    (root, first, second, one, two)
}

#[test]
fn one_window_saving_keeps_what_the_other_shows_phones() {
    let (root, first, second, one, two) = two_windows("keep");
    let state = snapshot(&root.join("data"));
    let running = first.active_session_id();
    assert_eq!(state["status"], "working");
    assert_eq!(state["running_session"], running.as_str());
    assert_eq!(
        state["workspace"],
        two.as_str(),
        "the window that saved last"
    );
    let offered = workspaces(&state);
    assert!(
        offered.contains(&one) && offered.contains(&two),
        "{offered:?}"
    );
    let listed = session_ids(&state);
    assert!(listed.contains(&running), "{listed:?}");
    assert!(listed.contains(&second.active_session_id()), "{listed:?}");
}

#[test]
fn a_closed_window_leaves_the_snapshot() {
    let (root, first, second, one, two) = two_windows("closed");
    drop(first);
    let state = snapshot(&root.join("data"));
    assert_eq!(state["status"], "idle");
    let offered = workspaces(&state);
    assert!(
        !offered.contains(&one) && offered.contains(&two),
        "{offered:?}"
    );
    drop(second);
    assert_eq!(snapshot(&root.join("data"))["workspace"], two.as_str());
}

#[test]
fn what_a_crashed_window_left_expires_at_the_next_save() {
    let root = TestDir::with_prefix("lumen-companion-merge", "crashed");
    let data = folder(&root, "data");
    let live = data.join("companion-state-live");
    std::fs::create_dir_all(&live).expect("dir");
    // A part with a lock nobody holds is what a crash leaves; a torn part is skipped.
    std::fs::write(
        live.join("9-0.json"),
        r#"{"status":"working","sessions":[{"id":"gone-with-it","updated":1}]}"#,
    )
    .expect("part");
    std::fs::write(live.join("9-0.lock"), "").expect("lock");
    std::fs::write(live.join("8-0.json"), "{\"status\":").expect("torn");
    let mut state = State::new_with_data_dir(data.clone());
    state.save();
    let shown = snapshot(&data);
    assert_eq!(shown["status"], "idle");
    assert!(!session_ids(&shown).iter().any(|id| id == "gone-with-it"));
    assert!(!live.join("9-0.json").exists() && !live.join("9-0.lock").exists());
}

fn raise(state: &State, cards: u64, detail: &str, diff: Option<(&str, &str)>) {
    let mut inner = state.chat.approval.gate.inner.lock().expect("gate");
    for id in 1..=cards {
        inner.pending.push(Arc::new(PendingApproval {
            id,
            tool: "run_command".into(),
            detail: detail.to_owned(),
            preview: diff
                .map(|(old, new)| lumen_provider::text_diff_preview("a.py", Some(old), Some(new))),
            owner: MAIN_TURN_OWNER,
        }));
    }
}

fn ids(data: &Path) -> Vec<u64> {
    lumen_companion::pwa::waiting_approvals(data).expect("a readable snapshot")
}

#[test]
fn many_waiting_cards_still_reach_the_phone() {
    let root = TestDir::with_prefix("lumen-companion-fit", "details");
    let data = folder(&root, "data");
    let mut state = State::new_with_data_dir(data.clone());
    raise(&state, 100, &"word ".repeat(8_192), None);
    state.save();
    let shown = snapshot(&data);
    assert_eq!(ids(&data), (1..=100).collect::<Vec<_>>());
    assert!(!session_ids(&shown).is_empty());
    // A request cut short is not approvable from the phone, and the snapshot says it was cut.
    let card = &shown["approvals"][0];
    assert_eq!(card["hidden"], true, "{card}");
    assert!(card["detail"].as_str().is_some_and(|text| !text.is_empty()));
    assert!(shown["trimmed"]["details"].as_u64() > Some(0));
}

#[test]
fn large_diffs_are_left_to_be_read_in_parts() {
    let root = TestDir::with_prefix("lumen-companion-fit", "diffs");
    let data = folder(&root, "data");
    let mut state = State::new_with_data_dir(data.clone());
    let old: String = (0..1_500).map(|i| format!("old line {i}\n")).collect();
    let new: String = (0..1_500).map(|i| format!("new line {i}\n")).collect();
    raise(&state, 80, "write_file a.py", Some((&old, &new)));
    state.save();
    let shown = snapshot(&data);
    assert_eq!(ids(&data).len(), 80);
    let last = &shown["approvals"][79];
    assert!(last.get("diff").is_none_or(Value::is_null), "{last}");
    assert_eq!(last["diff_truncated"], true);
    assert_eq!(last["detail"], "write_file a.py");
    assert!(lumen_companion::pwa::has_approval_content(&data, 80));
}

#[test]
fn a_long_history_keeps_the_newest_sessions_and_every_request() {
    let root = TestDir::with_prefix("lumen-companion-fit", "sessions");
    let data = folder(&root, "data");
    let mut state = State::new_with_data_dir(data.clone());
    let proto = state.sessions()[0].clone();
    for n in 0..12_000_u64 {
        let mut session = proto.clone();
        session.id = format!("s{n}");
        session.title = "t".repeat(400);
        session.updated = n;
        state.raw().sessions.push(session);
    }
    raise(&state, 3, "cargo build", None);
    state.save();
    let shown = snapshot(&data);
    assert_eq!(ids(&data), [1, 2, 3]);
    let listed = session_ids(&shown);
    assert!(listed.iter().any(|id| id == "s11999"), "newest kept");
    assert!(!listed.iter().any(|id| id == "s0"), "oldest dropped");
    assert!(listed.contains(&state.active_session_id()));
    assert_eq!(
        shown["trimmed"]["sessions"].as_u64(),
        Some(12_001 - listed.len() as u64)
    );
    // Small again, nothing is marked.
    state.raw().sessions.truncate(1);
    state.save();
    assert!(snapshot(&data).get("trimmed").is_none());
}

#[test]
fn a_waiting_card_carries_the_summary_the_computer_shows() {
    // Nothing is known of what a build changes, so nothing is said of it.
    for (command, undo) in [
        ("git push --force origin main", Some("no")),
        ("cargo build", None),
    ] {
        let root = TestDir::with_prefix("lumen-companion-summary", "card");
        let data = folder(&root, "data");
        let mut state = State::new_with_data_dir(data.clone());
        raise(&state, 1, command, None);
        state.save();
        let card = &snapshot(&data)["approvals"][0];
        let summary = state
            .approval_summary(1)
            .expect("a tool call has a summary");
        assert_eq!(card["headline"], summary.headline.as_str(), "{card}");
        assert_eq!(card["undo"].as_str(), undo, "{card}");
        assert_eq!(
            card["reach"].as_str(),
            state.approval_reach(1).as_deref(),
            "{card}"
        );
        assert!(
            card["reach"]
                .as_str()
                .is_some_and(|text| text.contains("Runs in"))
        );
        assert!(card["unknown"].is_null(), "{card}");
        assert_eq!(
            card["why"].as_str(),
            state.approval_default_why(1).as_deref(),
            "{card}"
        );
    }
}

/// The phone is told what the computer's card says: the sandbox a command runs in, and that
/// Lumen does not know a command.
#[test]
fn a_phone_sees_the_sandbox_line_and_an_unknown_command() {
    use lumen_provider::Reach;
    for (reach, said, unknown) in [
        (Some(Reach::Workspace), "inside the sandbox", false),
        (Some(Reach::Offline), "no network", false),
        (Some(Reach::Open), "without a sandbox", true),
        (None, "Runs in", true),
    ] {
        let root = TestDir::with_prefix("lumen-companion-reach", "card");
        let data = folder(&root, "data");
        let mut state = State::new_with_data_dir(data.clone());
        raise(&state, 1, "./scripts/migrate.sh", None);
        {
            let mut inner = state.chat.approval.gate.inner.lock().expect("gate");
            inner.extras.entry(1).or_default().context.reach = reach;
        }
        state.save();
        let card = &snapshot(&data)["approvals"][0];
        let line = card["reach"].as_str().unwrap_or_default();
        assert!(line.contains(said), "{reach:?}: {card}");
        assert_eq!(card["unknown"].is_string(), unknown, "{reach:?}: {card}");
    }
}

/// Leaving the sandbox is said beside the reason of a gate hook, not in its place.
#[test]
fn a_card_says_on_the_phone_that_a_command_leaves_the_sandbox() {
    let root = TestDir::with_prefix("lumen-companion-leaves", "card");
    let data = folder(&root, "data");
    let mut state = State::new_with_data_dir(data.clone());
    state.scene_agent_sandbox_leave();
    state.save();
    let card = &snapshot(&data)["approvals"][0];
    assert_eq!(card["leaves_sandbox"], true, "{card}");
    assert_eq!(card["reason"], "publishing needs a second look", "{card}");
}
