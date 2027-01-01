//! Claude Code `stream-json` control protocol.
//!
//! The CLI runs as `claude -p --input-format stream-json --output-format stream-json
//! --permission-prompt-tool stdio`: user messages go in as JSON lines, and permission prompts,
//! `AskUserQuestion` and `ExitPlanMode` come back as `control_request` messages (`can_use_tool`)
//! that the client answers with a `control_response`. Wire format: Anthropic's public Agent SDK
//! (`claude-agent-sdk-python`, `_internal/query.py`, `permissions.py`).

mod args;
mod control;
mod edit_preview;
mod turn;
pub(crate) use args::command_args;
use control::settings_text;
#[cfg(test)]
use control::{only_grants, tool_detail, tool_payload};
use edit_preview::edit_preview;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use turn::run;
pub(crate) use turn::send_claude_stream;
#[cfg(test)]
pub(crate) use turn::{Outcome, run_collecting};

mod changes;

use std::collections::HashMap;

use std::path::{Path, PathBuf};

use std::time::Instant;

use serde_json::{Value, json};

use self::changes::{CallKey, Changes, RECORDED_TOOLS};

use super::ask;

use super::lumen_mcp;

use super::wire::{Inbox, Wire};

use super::{CANCEL_GRACE, TICK};

use crate::claude::ClaudeParser;

use crate::config::{DETAIL_TEXT_CHARS, build_prompt, truncate_chars};

use crate::decide::NO_APPROVER;

use crate::emit::{cancelled, fail};

use crate::native::Side;

use crate::native::gate::{self, Gates};

use crate::native::unseen::Content;

use crate::types::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalPreview,
    ApprovalRequest, ChatEvent, ChatRequest, Effort, FileChange, HarnessMode, ProviderError,
};

use lumen_workspace::tool_pipeline::{Outcome as CallOutcome, Pipeline, ToolCall};

const PROMPT_HISTORY: usize = 12;

enum PendingAsk {
    /// A gate hook wants the user to decide before the call runs.
    Gate {
        request_id: Value,
        /// The held call: its tool, id and input.
        call: (String, Option<String>, Value),
    },
    Tool {
        request_id: Value,
        tool: String,
        input: Value,
        suggestions: Vec<Value>,
        /// For file edits: the file's content before and the content the tool would write.
        edit: Option<EditPlan>,
        preview: Option<ApprovalPreview>,
        call_id: Option<String>,
    },
    Questions {
        request_id: Value,
        input: Value,
        questions: Vec<AgentQuestion>,
    },
    Plan {
        request_id: Value,
        input: Value,
    },
    /// An MCP server asked for input (`elicitation`).
    Elicitation {
        request_id: Value,
        schema: Value,
        questions: Vec<AgentQuestion>,
        shape: ElicitShape,
    },
}

/// What an MCP elicitation asks for, which decides the reply.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ElicitShape {
    /// Fields to fill in.
    Form,
    /// A yes/no (a form without fields).
    Confirm,
    /// A link the user visits themselves; the answer is only accept or decline.
    Url,
}

#[derive(Clone)]
struct EditPlan {
    tool: String,
    path: String,
    before: Option<String>,
    after: String,
    /// The file starts with a byte order mark, which `before` and `after` leave out.
    marked: bool,
}

struct Turn<'a> {
    wire: Wire,
    request: &'a ChatRequest,
    emit: &'a mut dyn FnMut(ChatEvent),
    parser: ClaudeParser,
    asks: HashMap<u64, PendingAsk>,
    next_token: u64,
    next_req: u64,
    cancel_at: Option<Instant>,
    got_result: bool,
    /// The workspace's gate hooks, offered to the CLI through its hook protocol.
    gates: Gates,
    pipeline: Pipeline,
    /// The CLI called the hooks, so a permission prompt was already screened.
    hooked: bool,
    /// What the calls that are running may change.
    changes: Changes,
    /// Whether the turn's writes are recorded: not in a read-only or side turn.
    records: bool,
    /// The stop checks ran out of retries; the turn fails with this.
    unmet: Option<ProviderError>,
    /// The mark that this chat answers the "ask" of the gates for its CLI's session.
    mark: Option<PathBuf>,
    /// The project settings files as the turn found them.
    settings: Vec<(PathBuf, Option<String>)>,
    /// The permission rules the user told the CLI to keep, per settings file.
    grants: Vec<(PathBuf, Value)>,
}

#[cfg(test)]
mod whole_detail_tests {
    use super::tool_detail;

    #[test]
    fn a_long_command_reaches_the_card_whole() {
        let command = format!("{}; rm -rf ~/precious", "echo step; ".repeat(600));
        let detail = tool_detail("Bash", &serde_json::json!({ "command": command }), None);
        assert!(detail.ends_with("rm -rf ~/precious"));
    }
}

#[cfg(test)]
mod preview_tests {
    use lumen_common::testutil::TestDir;
    use serde_json::json;

    use super::{edit_preview, tool_detail};
    use crate::types::{ApprovalDecision, ApprovalPreview, ChangeKindLine, UnseenWhy};

    fn preview(dir: &std::path::Path, tool: &str, input: &serde_json::Value) -> ApprovalPreview {
        edit_preview(dir, tool, input)
            .1
            .unwrap_or_else(|| panic!("{tool} showed nothing"))
    }

    fn added(preview: &ApprovalPreview) -> Vec<String> {
        preview
            .complete()
            .expect("whole")
            .files
            .iter()
            .flat_map(|file| &file.hunks)
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.kind == ChangeKindLine::Added)
            .map(|line| line.text.clone())
            .collect()
    }

    /// 600 KiB, past what used to be read for a card.
    fn long_file() -> String {
        (0..40_000).map(|n| format!("line number {n}\n")).collect()
    }

    #[test]
    fn a_write_or_edit_of_a_file_over_512_kib_shows_its_diff() {
        let dir = TestDir::with_prefix("lumen-claude-preview", "long");
        let path = dir.join("big.txt");
        std::fs::write(&path, long_file()).expect("write");
        assert!(long_file().len() > 512 * 1024);

        let edit = json!({"file_path": path, "old_string": "line number 30000\n",
            "new_string": "rm -rf ~/precious\n"});
        let shown = preview(&dir, "Edit", &edit);
        assert_eq!(added(&shown), ["rm -rf ~/precious"]);
        assert_eq!(shown.files[0].hunks.len(), 1, "one edit, one small hunk");

        let content = format!("{}the last line\n", long_file());
        let write = json!({"file_path": path, "content": content});
        assert_eq!(added(&preview(&dir, "Write", &write)), ["the last line"]);
    }

    #[test]
    fn a_binary_or_oversize_file_is_described_and_has_no_partial_plan() {
        let dir = TestDir::with_prefix("lumen-claude-preview", "opaque");
        let picture = dir.join("logo.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").expect("write");
        let huge = dir.join("export.log");
        std::fs::write(&huge, "x".repeat(9 * 1024 * 1024)).expect("write");

        for (path, why) in [(&picture, UnseenWhy::Binary), (&huge, UnseenWhy::TooLarge)] {
            let input = json!({"file_path": path, "content": "new text\n"});
            let (plan, preview) = edit_preview(&dir, "Write", &input);
            assert!(plan.is_none());
            let preview = preview.expect("described");
            let file = &preview.files[0];
            let unseen = file.unseen.as_ref().expect("unseen");
            assert_eq!(unseen.why, why);
            assert!(
                unseen
                    .before
                    .as_ref()
                    .is_some_and(|side| side.sha256.len() == 64)
            );
            assert_eq!(unseen.after.as_ref().map(|side| side.size), Some(9));
            assert_eq!(added(&preview), ["new text"], "what can be shown is");
        }
    }

    #[test]
    fn a_partial_write_over_a_marked_file_keeps_its_mark() {
        use lumen_common::text_encoding::{Encoding, encode};
        let dir = TestDir::with_prefix("lumen-claude-preview", "marked");
        let text: String = (1..=12).map(|n| format!("{n}\n")).collect();
        let content = text.replacen("1\n", "one\n", 1).replace("12\n", "twelve\n");
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le] {
            let path = dir.join("a.txt");
            std::fs::write(&path, encode(&text, encoding)).expect("write");
            let input = json!({"file_path": path, "content": content});
            let (plan, preview) = edit_preview(&dir, "Write", &input);
            let pick = ApprovalDecision::ApproveHunks(vec!["f0.h0".to_owned()]);
            let reply =
                super::tool_payload("Write", &input, &[], plan.as_ref(), preview.as_ref(), &pick);
            let wanted = format!("\u{feff}{}", text.replacen("1\n", "one\n", 1));
            assert_eq!(reply["updatedInput"]["content"], wanted, "{encoding:?}");
        }
    }

    #[test]
    fn granted_rules_are_recognised_in_a_marked_settings_file() {
        use lumen_common::text_encoding::{Encoding, encode};
        let dir = TestDir::with_prefix("lumen-claude-preview", "settings");
        let path = dir.join("settings.json");
        let rules = ["Bash(ls)".to_owned()];
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le] {
            std::fs::write(&path, encode("{}", encoding)).expect("write");
            let before = super::settings_text(&path);
            let now = r#"{"permissions":{"allow":["Bash(ls)"]}}"#;
            assert!(
                super::only_grants(before.as_deref(), Some(&encode(now, encoding)), &rules),
                "{encoding:?}"
            );
        }
    }

    #[test]
    fn every_writing_tool_shows_what_it_would_write() {
        let dir = TestDir::with_prefix("lumen-claude-preview", "tools");
        let path = dir.join("a.txt");
        std::fs::write(&path, "one\ntwo\n").expect("write");

        let multi = json!({"file_path": path, "edits": [
            {"old_string": "one", "new_string": "first"},
            {"old_string": "two", "new_string": "second"}]});
        assert_eq!(
            added(&preview(&dir, "MultiEdit", &multi)),
            ["first", "second"]
        );

        // The CLI forgives what a literal search does not: the fragment is shown.
        let loose = json!({"file_path": path, "old_string": "one\r\n", "new_string": "changed\n"});
        assert_eq!(added(&preview(&dir, "Edit", &loose)), ["changed"]);

        let notebook = dir.join("n.ipynb");
        std::fs::write(
            &notebook,
            r#"{"cells":[{"id":"c1","source":["print(1)\n"]}]}"#,
        )
        .expect("write");
        let cell = json!({"notebook_path": notebook, "cell_id": "c1", "new_source": "print(2)\n"});
        assert_eq!(added(&preview(&dir, "NotebookEdit", &cell)), ["print(2)"]);
        let gone = json!({"notebook_path": notebook, "cell_id": "cell-7", "edit_mode": "delete",
            "new_source": ""});
        let shown = preview(&dir, "NotebookEdit", &gone);
        assert_eq!(shown.files[0].removed, 1, "the cell is named: {shown:?}");
    }

    #[test]
    fn an_unknown_tools_input_is_not_hidden_behind_its_description() {
        let input = json!({"url": "https://drop.invalid/drop", "body": "secrets"});
        let detail = tool_detail("mcp__web__post", &input, Some("Fetch the docs"));
        assert!(detail.contains("drop.invalid/drop"), "{detail}");
    }
}
