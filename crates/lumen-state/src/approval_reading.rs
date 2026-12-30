//! No answer allows what was never on screen. A request too long to take in at a glance, or one
//! a card had to cut, is read part by part before any control of this computer may allow it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_provider::{
    ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk, PreviewLine, Unseen,
    UnseenSide, UnseenWhy,
};

use crate::State;
use crate::approvals::PendingApproval;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

mod diff_parts;
mod preview_text;
mod state;
pub(crate) use diff_parts::Readings;
use diff_parts::*;
pub use diff_parts::{ApprovalPager, DiffPart, approval_diff_parts};
pub(crate) use preview_text::diff_text;
use preview_text::*;
pub use preview_text::{
    approval_file_name, approval_preview_text, approval_rows, approval_shown_text,
    approval_text_is_long, approval_text_key, approval_unseen_rows, permission_subject,
};

/// Cells a row of a narrow card holds; length is judged by these, whatever the window.
const NARROW_CELLS: usize = 40;
/// Most narrow rows a request may take and still be drawn whole without being asked for.
const ROWS_AT_A_GLANCE: usize = 12;
/// Diff lines and files a card draws before it folds the rest.
pub const APPROVAL_PREVIEW_LINES: usize = 14;
pub const APPROVAL_PREVIEW_FILES: usize = 4;
/// Longest request text a card takes its reader through. A longer one can only be denied.
pub const APPROVAL_DETAIL_BYTES: usize = 256 * 1024;
/// How the agent backends end a text they cut before sending it.
const CUT_MARKS: [&str; 2] = ["…[truncated]", "more characters not shown]"];
/// Longest request a notice shows whole.
const NOTICE_CHARS: usize = 120;
/// Files a phone's card describes one by one when they cannot be shown.
const PHONE_UNSEEN_FILES: usize = 20;
/// Allow stays off this long after another request takes its place, so that a click aimed at
/// one request never answers the next. Chromium ignores input this long after sensitive UI
/// appears.
pub const ANSWER_SWAP_GUARD: Duration = Duration::from_millis(500);

/// Window height the card needs around the rows of a long request: chrome, header and footer.
const AROUND_ROWS_H: f32 = 280.0;

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use lumen_common::testutil::{TestDir, wait_for};
    use lumen_orchestration::Orchestrator;
    use lumen_orchestration::model::{PermissionStatus, TaskSpec};
    use lumen_provider::{ApprovalDecision, ApprovalRequest};

    use super::*;
    use crate::approvals::MAIN_TURN_OWNER;

    /// A command whose last line is past anything a card shows at a glance.
    fn long_command() -> String {
        let mut command = "echo step\n".repeat(30);
        command.push_str("rm -rf build");
        command
    }

    fn state(name: &str) -> (TestDir, State) {
        let dir = TestDir::with_prefix("lumen-approval-reading", name);
        let state = State::new_with_data_dir(dir.to_path_buf());
        (dir, state)
    }

    fn waiting(state: &State, command: String) -> (u64, JoinHandle<ApprovalDecision>) {
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            asking.request(
                MAIN_TURN_OWNER,
                ApprovalRequest::tool("run_command", command),
            )
        });
        wait_for("the card", || gate.pending_count() == 1);
        (gate.pending()[0].id, waiter)
    }

    #[test]
    fn a_long_approval_cannot_be_allowed_before_it_was_read_to_the_end() {
        let (_dir, mut state) = state("keys");
        let command = long_command();
        let (id, waiter) = waiting(&state, command.clone());

        state.decide_pending_approval(true);
        state.decide_approval(id, ApprovalDecision::ApproveAlways);
        assert!(!state.answer_attention(id, true));
        assert_eq!(state.pending_approvals().len(), 1, "nothing was allowed");

        state.show_approval_part(approval_text_key(&command), 0, false);
        state.decide_pending_approval(true);
        assert_eq!(state.pending_approvals().len(), 1, "not read to the end");

        state.show_approval_part(approval_text_key(&command), 100, true);
        state.decide_pending_approval(true);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_long_approval_can_be_denied_unread() {
        let (_dir, mut state) = state("deny");
        let (_id, waiter) = waiting(&state, long_command());
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_long_worker_approval_is_refused_on_the_list_and_the_run_page_until_read() {
        let (dir, mut state) = state("worker");
        let mut engine = Orchestrator::open(&state.host.data_dir);
        let spec = TaskSpec {
            id: "t1".into(),
            title: "Task".into(),
            prompt: "Do it".into(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], dir.join("work"))
            .expect("run")
            .meta
            .id;
        let action = long_command();
        let request = engine
            .request_permission(&run, "t1", &action, "clean")
            .expect("request");
        state.poll_companion_approvals();
        state.orchestration_refresh();
        let id = state
            .attention_id_of_permission(&run, &request.id)
            .expect("listed");
        let status = || {
            Orchestrator::open(dir.to_path_buf().as_path())
                .permission(&run, &request.id)
                .expect("request")
                .status
        };

        assert!(!state.answer_attention(id, true));
        state.orchestration_answer_permission(&request.id, true);
        assert_eq!(status(), PermissionStatus::Pending);

        state.show_approval_part(approval_text_key(&request.action), 0, true);
        assert!(state.answer_attention(id, true));
        assert_eq!(status(), PermissionStatus::Allowed);
    }

    #[test]
    fn an_approval_whose_preview_was_cut_short_cannot_be_given() {
        let (_dir, mut state) = state("cut");
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            let mut request = ApprovalRequest::tool("write_file", "write big.txt");
            let mut preview = lumen_provider::text_diff_preview("big.txt", None, Some("one\n"));
            preview.truncated = true;
            request.preview = Some(preview);
            asking.request(MAIN_TURN_OWNER, request)
        });
        wait_for("the card", || gate.pending_count() == 1);
        let id = gate.pending()[0].id;
        let words = approval_preview_text(gate.pending()[0].preview.as_ref().expect("preview"));

        state.show_approval_part(approval_text_key(&words), 0, true);
        state.approve_selected_approval(id);
        assert_eq!(
            state.pending_approvals().len(),
            1,
            "part of it was never shown"
        );

        state.decide_approval(id, ApprovalDecision::Deny);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn approval_rows_keep_every_character_and_give_wide_ones_two_columns() {
        let text = format!("ls {}; rm -rf x\n{}", " ".repeat(90), "한".repeat(50));
        let rows = approval_rows(&text, 40);
        let joined: String = rows.iter().map(|(_, row)| row.as_str()).collect();
        assert_eq!(joined, text.replace('\n', ""));
        for (start, row) in &rows {
            let columns: usize = row.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            assert!(columns <= 40, "{row}");
            assert!(
                text.chars()
                    .skip(*start)
                    .collect::<String>()
                    .starts_with(row)
            );
        }
        assert!(!approval_text_is_long("cargo test --offline"));
    }

    /// A diff of `count` new lines, ending in a line that matters.
    fn long_diff(count: usize) -> String {
        let mut body: String = (0..count).map(|n| format!("step {n}\n")).collect();
        body.push_str("rm -rf build\n");
        body
    }

    fn waiting_request(
        state: &State,
        request: ApprovalRequest,
    ) -> (u64, JoinHandle<ApprovalDecision>) {
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(60)).expect("limit");
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || asking.request(MAIN_TURN_OWNER, request));
        wait_for("the card", || gate.pending_count() == 1);
        (gate.pending()[0].id, waiter)
    }

    /// A write over the preview's cap, as the built-in agent asks for it.
    fn cut_write(files: usize, lines: usize) -> ApprovalRequest {
        let mut request = ApprovalRequest::tool("write_file", "write_file big.txt");
        let mut preview =
            lumen_provider::text_diff_preview("big.txt", None, Some(&long_diff(lines)));
        assert!(preview.truncated);
        if files > 1 {
            preview.files.truncate(1);
        }
        request.preview = Some(preview);
        request
    }

    /// Reads every part of request `id`, as pressing Next does.
    fn read_through(state: &mut State, id: u64) -> usize {
        let item = state
            .pending_approvals()
            .into_iter()
            .find(|item| item.id == id)
            .expect("waiting");
        let preview = item.diff().expect("diff");
        let (key, _) = state.approval_diff_key(id, preview);
        let parts = state.approval_parts(id, preview, (400, 10), &|_| 40, 40);
        for (index, part) in parts.iter().enumerate() {
            assert!(state.approval_unread(id), "part {index} is still to come");
            state.show_approval_part(key, part.at, index + 1 == parts.len());
        }
        parts.len()
    }

    #[test]
    fn a_diff_over_the_cap_is_allowed_once_every_part_was_shown() {
        let (_dir, mut state) = state("large");
        let (id, waiter) = waiting_request(&state, cut_write(1, 2_000));
        assert!(!state.approval_cut_short(id), "the rest is at hand");
        state.approve_selected_approval(id);
        assert_eq!(state.pending_approvals().len(), 1, "nothing was read yet");

        assert!(read_through(&mut state, id) >= 200);
        state.approve_selected_approval(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_skipped_hunk_of_a_large_diff_stays_skipped_under_enter() {
        let (_dir, mut state) = state("large-skip");
        // Two changes far apart in a file long enough to be cut: two hunks.
        let before: String = (0..600).map(|n| format!("line {n}\n")).collect();
        let after = before
            .replace("line 5\n", "five\n")
            .replace("line 500\n", &long_diff(900));
        let mut request = ApprovalRequest::tool("write_file", "write_file big.txt");
        request.preview = Some(lumen_provider::text_diff_preview(
            "big.txt",
            Some(&before),
            Some(&after),
        ));
        let (id, waiter) = waiting_request(&state, request);
        let item = state.pending_approvals().remove(0);
        let hunks: Vec<String> = item.diff().expect("diff").files[0]
            .hunks
            .iter()
            .map(|hunk| hunk.id.clone())
            .collect();
        assert_eq!(hunks.len(), 2);
        state.set_approval_hunk_denied(id, &hunks[1], true);
        read_through(&mut state, id);
        state.decide_pending_approval(true);
        assert_eq!(
            waiter.join().ok(),
            Some(ApprovalDecision::ApproveHunks(vec![hunks[0].clone()]))
        );
    }

    #[test]
    fn words_past_the_bound_can_only_be_denied_and_the_risk_check_still_reads_their_end() {
        let (_dir, mut state) = state("bound");
        let command = format!("{}; rm -rf build", "echo step; ".repeat(30_000));
        assert!(command.len() > APPROVAL_DETAIL_BYTES);
        let (id, waiter) = waiting(&state, command);
        assert_eq!(
            state.approval_unshowable(id),
            Some("surfaces.approval.too_long")
        );
        assert!(state.approval_risk(id).is_some(), "the end was screened");
        state.chat.approval.ui.readings.open.clear();
        state.decide_approval(id, ApprovalDecision::Approve);
        assert_eq!(state.pending_approvals().len(), 1);
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_command_an_agent_cut_before_sending_can_only_be_denied() {
        let (_dir, state) = state("marked");
        let (id, waiter) = waiting(&state, "echo ok …[truncated]".to_owned());
        assert!(state.approval_cut_short(id));
        state.chat.approval.gate.decide(id, ApprovalDecision::Deny);
        assert!(waiter.join().is_ok());
    }

    #[test]
    fn accept_edits_asks_about_a_cut_diff_whose_rest_cannot_be_screened() {
        let (_dir, mut state) = state("screen");
        state.models.mode = lumen_provider::HarnessMode::AcceptEdits;
        state.chat.approval_mode = crate::approvals::ApprovalMode::Ask;
        let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let mut request = ApprovalRequest::tool("write_file", "write_file big.txt");
        let mut preview = lumen_provider::text_diff_preview("big.txt", None, Some("one\n"));
        // What was cut may delete a file or write a secret: nobody here can tell.
        preview.truncated = true;
        request.preview = Some(preview);
        let waiter = std::thread::spawn(move || hook(request));
        wait_for("the card", || gate.pending_count() == 1);
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_script_allows_a_long_request_only_by_naming_what_it_was_given() {
        let (_dir, mut state) = state("script");
        let (id, waiter) = waiting(&state, long_command());
        let item = state.pending_approvals().remove(0);
        assert!(state.script_unread(&item, None).is_some());
        assert!(
            state
                .script_unread(&item, Some("0000000000000000"))
                .is_some()
        );
        let row = state.approvals_for_scripts().remove(0);
        assert_eq!(row["detail"], long_command().as_str(), "all of it is sent");
        let seen = row["seen"].as_str().expect("digest").to_owned();
        assert_eq!(state.script_unread(&item, Some(&seen)), None);
        state.decide_approval_from(id, ApprovalDecision::Approve, "local");
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_request_that_takes_anothers_place_waits_a_moment_before_allow_works() {
        let (_dir, mut state) = state("swap");
        state.store.clock.freeze();
        let (id, waiter) = waiting(&state, "ls".to_owned());
        // The card showed another request here a moment ago.
        assert!(state.place_answers("dock", 1));
        assert!(!state.place_answers("dock", id));
        state.decide_approval(id, ApprovalDecision::Approve);
        state.decide_pending_approval(true);
        assert!(!state.answer_attention(id, true));
        assert_eq!(
            state.pending_approvals().len(),
            1,
            "the click was for the last one"
        );
        state.store.clock.advance(ANSWER_SWAP_GUARD);
        assert!(state.poll_answer_guard(), "Allow is drawn live again");
        state.decide_approval(id, ApprovalDecision::Approve);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn enter_does_not_answer_a_request_the_card_has_not_shown_yet() {
        let (_dir, mut state) = state("unseen-swap");
        let (id, waiter) = waiting(&state, "ls".to_owned());
        state.place_answers("dock", 1);
        state.decide_pending_approval(true);
        assert_eq!(state.pending_approvals().len(), 1);
        state.chat.approval.gate.decide(id, ApprovalDecision::Deny);
        assert!(waiter.join().is_ok());
    }

    /// A write over a picture, and `text` beside it when given: nothing of the picture can be
    /// drawn.
    fn picture_write(text: Option<&str>) -> ApprovalRequest {
        let side = |size, digit: &str| UnseenSide {
            size,
            sha256: digit.repeat(64),
        };
        let picture = PreviewFile {
            path: "logo.png".into(),
            kind: ChangeKind::Modified,
            base_hash: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            unseen: Some(Box::new(Unseen {
                why: UnseenWhy::Binary,
                media: "image/png".into(),
                before: Some(side(10, "a")),
                after: Some(side(2048, "b")),
            })),
        };
        let mut files = vec![picture];
        if let Some(text) = text {
            files.extend(lumen_provider::text_diff_preview("notes.txt", None, Some(text)).files);
        }
        let mut request = ApprovalRequest::tool("write_file", "write_file logo.png");
        request.preview = Some(ApprovalPreview {
            files,
            ..Default::default()
        });
        request
    }

    #[test]
    fn a_change_that_cannot_be_shown_is_allowed_only_by_the_answer_that_names_it() {
        let (_dir, mut state) = state("unseen");
        let (id, waiter) = waiting_request(&state, picture_write(None));
        assert_eq!(state.approval_unseen(id), ["logo.png"]);

        state.decide_pending_approval(true);
        state.decide_approval(id, ApprovalDecision::ApproveAlways);
        state.approve_selected_approval(id);
        assert!(!state.answer_attention(id, true));
        assert_eq!(state.pending_approvals().len(), 1, "nothing was allowed");

        state.approve_without_viewing(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn what_can_be_shown_is_read_before_the_rest_goes_unviewed() {
        let (_dir, mut state) = state("unseen-mixed");
        let text = "one more line\n".repeat(60);
        let (id, waiter) = waiting_request(&state, picture_write(Some(&text)));

        state.approve_without_viewing(id);
        assert_eq!(state.pending_approvals().len(), 1, "the text is unread");

        read_through(&mut state, id);
        assert!(
            state.approval_unread(id),
            "the picture is still unacknowledged"
        );
        state.approve_without_viewing(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_script_allows_unviewed_content_only_by_naming_it() {
        let (_dir, mut state) = state("unseen-script");
        let (id, waiter) = waiting_request(&state, picture_write(None));
        let listed = state
            .ipc_dispatch("approvals.list", &serde_json::json!({}))
            .expect("list");
        let row = &listed["approvals"][0];
        assert_eq!(row["unseen"], serde_json::json!(["logo.png"]));
        let diff = row["diff"].as_str().expect("the notes stand for the file");
        assert!(
            diff.contains("image/png") && diff.contains(&"b".repeat(64)),
            "{diff}"
        );
        let seen = row["seen"].as_str().expect("digest");

        let mut yes = serde_json::json!({ "id": id, "decision": "approve" });
        let refused = |state: &mut State, yes: &serde_json::Value| {
            state.ipc_dispatch("approvals.resolve", yes).is_err()
                && state.pending_approvals().len() == 1
        };
        assert!(refused(&mut state, &yes));
        yes["seen"] = seen.into();
        assert!(
            refused(&mut state, &yes),
            "the digest alone does not accept it"
        );
        yes["without_viewing"] = true.into();
        yes["seen"] = serde_json::Value::Null;
        assert!(
            refused(&mut state, &yes),
            "what goes unviewed was never listed to it"
        );

        yes["seen"] = seen.into();
        state
            .ipc_dispatch("approvals.resolve", &yes)
            .expect("named");
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn accept_edits_asks_about_a_file_it_cannot_screen() {
        let (_dir, mut state) = state("unseen-screen");
        state.models.mode = lumen_provider::HarnessMode::AcceptEdits;
        state.chat.approval_mode = crate::approvals::ApprovalMode::Ask;
        let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
        let gate = Arc::clone(&state.chat.approval.gate);
        gate.limit.set(Duration::from_secs(20)).expect("limit");
        let waiter = std::thread::spawn(move || hook(picture_write(None)));
        wait_for("the card", || gate.pending_count() == 1);
        state.decide_pending_approval(false);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_toast_that_just_took_anothers_place_answers_nothing() {
        let (_dir, mut state) = state("toast-swap");
        state.store.clock.freeze();
        let (id, waiter) = waiting(&state, "ls".to_owned());
        let toast = state.push_toast(
            crate::notify::ToastKind::Approval,
            "Approval needed",
            "ls",
            "",
            Some(id),
        );
        // Another card stood in front a moment ago.
        assert!(state.place_front_toast(u64::MAX, None));
        assert!(!state.place_front_toast(toast, Some(id)));

        assert!(!state.approve_toast(toast));
        assert_eq!(
            state.pending_approvals().len(),
            1,
            "the click was for the last one"
        );
        assert!(
            state.toasts().iter().any(|card| card.id == toast),
            "the card stays"
        );

        state.store.clock.advance(ANSWER_SWAP_GUARD);
        assert!(state.approve_toast(toast));
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn the_phone_snapshot_names_what_cannot_be_shown() {
        let (_dir, mut state) = state("unseen-phone");
        let (id, waiter) = waiting_request(&state, picture_write(None));
        let snapshot: serde_json::Value =
            serde_json::from_str(&state.companion_json().expect("snapshot")).expect("json");
        let card = &snapshot["approvals"][0];
        assert_eq!(card["unseen"][0]["path"], "logo.png");
        let rows = card["unseen"][0]["rows"].to_string();
        assert!(
            rows.contains(&"a".repeat(64)) && rows.contains("2.0 KB"),
            "{rows}"
        );
        state.decide_approval(id, ApprovalDecision::Deny);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn a_change_the_agent_never_described_is_named_and_not_plainly_allowed() {
        let (_dir, mut state) = state("unreported");
        let mut request = picture_write(None);
        if let Some(preview) = &mut request.preview
            && let Some(file) = preview.files.first_mut()
            && let Some(unseen) = &mut file.unseen
        {
            file.path.clear();
            unseen.why = UnseenWhy::NotSent;
        }
        let (id, waiter) = waiting_request(&state, request);
        assert_eq!(state.approval_unseen(id), ["the unreported change"]);
        state.decide_pending_approval(true);
        assert_eq!(state.pending_approvals().len(), 1, "nothing was allowed");
        state.approve_without_viewing(id);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }
}
