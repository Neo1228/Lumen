//! The ledger's headless scene: a turn that claims more than it did.

use std::fs;

use lumen_common::ToolStatus;
use lumen_core::session::ToolNote;
use lumen_core::timeutil::now_secs;
use lumen_provider::FileChange;

use super::{ledger_path, read_records};
use crate::State;

/// Scene: a reply whose claims the ledger does not back up.
impl State {
    pub(crate) fn scene_evidence_chat(&mut self) {
        const REPLY: &str = "I added the retry to the upload client. All tests pass, and I committed \
                             the change.";
        const PROMPT: &str = "Add a retry to the upload client and run the tests.";
        let session = "evidence-scene";
        let tool = |name: &str, detail: &str, status: ToolStatus, result: &str| ToolNote {
            name: name.to_owned(),
            detail: detail.to_owned(),
            status: status.to_string(),
            result: result.to_owned(),
            id: String::new(),
            parent: String::new(),
        };
        let edit = tool(
            "replace_in_file",
            "replace_in_file src/upload.rs",
            ToolStatus::Done,
            "Replaced 1 occurrence",
        );
        let test = tool(
            "run_command",
            "run_command cargo test -p upload",
            ToolStatus::Error,
            "exit code: 101\ntest result: FAILED. 11 passed; 1 failed",
        );
        let _ = fs::remove_file(ledger_path(&self.host.data_dir, session));
        self.chat.evidence.cache.get_mut().remove(session);
        self.evidence_prompt(session, PROMPT, "openai", "gpt-large");
        self.evidence_usage(
            session,
            "gpt-small",
            "explore",
            18_400,
            900,
            12_000,
            0,
            0.0041,
        );
        self.evidence_tool(session, &edit);
        self.evidence_file(
            session,
            &FileChange {
                path: "src/upload.rs".to_owned(),
                before: lumen_provider::FileContent::Absent,
                after: lumen_provider::FileContent::Absent,
                added: 14,
                removed: 2,
                executable: false,
            },
        );
        self.evidence_approval(session, "run_command", "cargo test -p upload", true);
        self.evidence_approval_by(session, "run_command", "git push", false, Some("phone"));
        self.append_evidence(
            session,
            super::EvidenceItem::File {
                path: "notes/todo.md".to_owned(),
                added: 3,
                removed: 0,
                during_turn: true,
            },
        );
        self.evidence_tool(session, &test);
        self.evidence_usage(
            session,
            "gpt-large",
            "turn",
            42_300,
            1_800,
            30_000,
            4_000,
            0.0712,
        );
        self.evidence_reply(session, REPLY, true);
        let mut reply = crate::model::Msg::assistant(REPLY);
        reply.tools = vec![edit, test];
        reply.worked_secs = Some(48);
        reply.tokens = 62_700;
        reply.cached_tokens = 42_000;
        reply.cache_write_tokens = 4_000;
        reply.cost_usd = 0.0753;
        crate::cost::add_detail(&mut reply, 2_700, Some(lumen_provider::Purpose::Compaction));
        self.chats.sessions = vec![crate::model::Session {
            extra: Default::default(),
            id: session.to_owned(),
            parent_id: None,
            title: "Upload retry".to_owned(),
            badge: "A".to_owned(),
            badge_color: 1,
            messages: vec![crate::model::Msg::user(PROMPT), reply],
            updated: now_secs(),
            unread: false,
        }];
        self.chats.active = 0;
        self.sync_open_tabs();
        // Captures must not show when they were taken.
        self.freeze_evidence_times(session);
    }

    /// Scene: the ledger of an orchestration run judged by acceptance criteria.
    pub(crate) fn scene_evidence_run(&mut self) {
        let ko = self.lang() == crate::Language::Ko;
        let session = "orchestration-r-91c2";
        let _ = fs::remove_file(ledger_path(&self.host.data_dir, session));
        self.chat.evidence.cache.get_mut().remove(session);
        for (number, english, korean, command, passed, by) in [
            (
                1,
                "Upload tests pass",
                "업로드 테스트가 통과한다",
                "cargo test -p upload",
                true,
                "check",
            ),
            (
                2,
                "No lint warnings",
                "린트 경고가 없다",
                "cargo clippy -p upload",
                false,
                "check",
            ),
            (
                3,
                "The progress bar resumes where it stopped",
                "진행 막대가 멈춘 지점부터 이어진다",
                "",
                true,
                "person",
            ),
        ] {
            let item = super::EvidenceItem::Criterion {
                run: "r-91c2".to_owned(),
                task: "retry".to_owned(),
                number,
                text: if ko { korean } else { english }.to_owned(),
                command: command.to_owned(),
                passed,
                by: by.to_owned(),
                output: String::new(),
            };
            self.append_evidence(session, item);
        }
        self.freeze_evidence_times(session);
        self.open_evidence_of(session);
    }

    /// Scene: the Evidence page of that chat.
    pub(crate) fn scene_evidence_page(&mut self) {
        self.scene_evidence_chat();
        self.open_evidence_page();
    }

    fn freeze_evidence_times(&mut self, session: &str) {
        let path = ledger_path(&self.host.data_dir, session);
        let text: String = read_records(&path)
            .into_iter()
            .filter_map(|(mut record, _)| {
                record.ts = 1_700_000_000;
                serde_json::to_string(&record).ok()
            })
            .map(|line| line + "\n")
            .collect();
        let _ = lumen_core::fsutil::write_private(&path, text);
        self.chat.evidence.cache.get_mut().remove(session);
    }
}
