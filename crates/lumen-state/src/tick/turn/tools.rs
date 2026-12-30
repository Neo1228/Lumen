//! Tool calls and file changes a running turn reports.

use lumen_core::session::ToolStatus;
use lumen_provider::{ToolActivity, ToolKind};

use crate::State;
use crate::model::ToolNote;

impl State {
    /// Keep a change the running turn reported. A replay of a joined turn repeats the ones the
    /// run that left already put in a checkpoint: those are skipped.
    pub(super) fn apply_file_change(&mut self, id: &str, change: lumen_provider::FileChange) {
        if !self.change_already_kept(id, &change) {
            self.evidence_file(id, &change);
            self.checkpoint_record_change(id, change);
        }
    }

    fn change_already_kept(&self, id: &str, change: &lumen_provider::FileChange) -> bool {
        let Some(message) = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .filter(|run| run.joined)
            .map(|run| run.message)
        else {
            return false;
        };
        self.turn_checkpoint(id, message)
            .map(|turn| turn.id)
            .and_then(|turn| self.turn_file_texts(turn, &change.path))
            .is_some_and(|(_, after)| same_text(&after, change.after.bytes()))
    }

    pub(super) fn apply_tool_event(&mut self, id: &str, tool: ToolActivity, buffered: usize) {
        if tool.kind() == ToolKind::Todo {
            self.invalidate_todos();
        }
        if tool.status == ToolStatus::Done && tool.kind() == ToolKind::Edit {
            self.code.diag.auto_pending = true;
        }
        // A replay of a joined turn repeats the calls the run that left already ended, and
        // the ledger has them.
        let kept = self
            .chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .is_some_and(|run| run.ended_calls.contains(&tool.id));
        let mut ended = None;
        self.with_stream_msg(id, |msg| {
            if msg.tools.is_empty() {
                let lead = msg.text.len() + buffered;
                msg.lead = (lead > 0).then_some(lead);
            }
            let row = record_tool(&mut msg.tools, tool);
            ended = msg.tools.get(row).filter(|_| !kept).cloned();
        });
        if let Some(note) = ended {
            self.evidence_tool(id, &note);
        }
    }
}

/// Whether a file holding `bytes` holds the text `recorded` of a checkpoint.
fn same_text(recorded: &str, bytes: Option<&[u8]>) -> bool {
    bytes
        .and_then(|bytes| lumen_common::text_encoding::decode(bytes).ok())
        .is_some_and(|(text, _)| text == recorded)
}

/// Add a tool event to a message's rows. A call that has an id updates its own row; one without
/// is matched by name and arguments.
pub(super) fn record_tool(tools: &mut Vec<ToolNote>, tool: ToolActivity) -> usize {
    let existing = tools.iter().position(|row| {
        if tool.id.is_empty() {
            row.id.is_empty() && row.name == tool.name && row.detail == tool.detail
        } else {
            row.id == tool.id
        }
    });
    if let Some((index, row)) = existing.and_then(|index| Some((index, tools.get_mut(index)?))) {
        row.status = tool.status.to_string();
        // Arguments arrive while the call runs; a finished event's detail only previews the
        // result, so it never replaces them.
        if !tool.detail.is_empty() && (row.detail.is_empty() || tool.status == ToolStatus::Running)
        {
            row.detail = tool.detail;
        }
        if !tool.result.is_empty() {
            row.result = tool.result;
        }
        index
    } else {
        tools.push(ToolNote {
            id: tool.id,
            parent: tool.parent,
            name: tool.name,
            detail: tool.detail,
            status: tool.status.to_string(),
            result: tool.result,
        });
        tools.len() - 1
    }
}

#[cfg(test)]
mod tool_row_tests {
    use super::*;

    fn event(id: &str, parent: &str, detail: &str, status: ToolStatus) -> ToolActivity {
        ToolActivity {
            id: id.to_owned(),
            parent: parent.to_owned(),
            name: "Read".to_owned(),
            detail: detail.to_owned(),
            status,
            result: String::new(),
        }
    }

    #[test]
    fn a_replayed_change_to_a_marked_file_matches_its_recorded_text() {
        use lumen_common::text_encoding::{Encoding, encode};
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let bytes = encode("two\n", encoding);
            assert!(same_text("two\n", Some(&bytes)), "{encoding:?}");
            assert!(!same_text("one\n", Some(&bytes)), "{encoding:?}");
        }
        assert!(!same_text("", None));
    }

    #[test]
    fn a_call_keeps_one_row_under_its_parent_from_start_to_finish() {
        let mut rows = Vec::new();
        record_tool(&mut rows, event("a", "task", "", ToolStatus::Running));
        record_tool(&mut rows, event("a", "task", "a.rs", ToolStatus::Running));
        record_tool(&mut rows, event("a", "task", "fn main", ToolStatus::Done));
        // The same arguments in another call are another row.
        record_tool(&mut rows, event("b", "", "a.rs", ToolStatus::Running));
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (
                rows[0].detail.as_str(),
                rows[0].status.as_str(),
                rows[0].parent.as_str()
            ),
            ("a.rs", "done", "task")
        );
    }
}
