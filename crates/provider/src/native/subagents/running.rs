//! The turn's view of one running subagent: the rows and usage it shows for it.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lumen_common::ToolStatus;

use crate::config::truncate_chars;
use crate::native::context::head_tail;
use crate::types::{ChatEvent, ToolActivity};

/// Characters of what a subagent said that are kept on its row.
const SAID_KEEP_CHARS: usize = 2_000;

/// Tokens and cost of one subagent so far.
#[derive(Default)]
pub(super) struct Spent {
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) cost: f64,
}

/// The turn's view of one running subagent.
pub(super) struct Running {
    pub(super) row_id: String,
    pub(super) detail: String,
    /// Provider and model, to price usage the server reports without a cost.
    pub(super) priced_as: (String, String),
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) spent: Spent,
    /// Cache-write tokens of its next usage report, held so that the two are sent together.
    pub(super) cache_write: u64,
    /// Text of the message the subagent is writing.
    pub(super) said: String,
    pub(super) messages: usize,
    /// Its calls that have not reported an end.
    pub(super) open: Vec<ToolActivity>,
}

pub(super) fn row(
    id: String,
    parent: &str,
    name: &str,
    detail: String,
    status: ToolStatus,
) -> ToolActivity {
    ToolActivity {
        id,
        parent: parent.to_owned(),
        name: name.to_owned(),
        detail,
        status,
        result: String::new(),
    }
}

impl Running {
    /// The row of the message being written, when there is one.
    fn said_row(&self, status: ToolStatus) -> Option<ToolActivity> {
        let text = self.said.trim();
        if text.is_empty() {
            return None;
        }
        let line = text.lines().last().unwrap_or_default();
        let mut said = row(
            format!("{}/say{}", self.row_id, self.messages),
            &self.row_id,
            crate::SUBAGENT_MESSAGE,
            truncate_chars(line, 160),
            status,
        );
        said.result = head_tail(text, SAID_KEEP_CHARS);
        Some(said)
    }

    pub(super) fn end_message(&mut self, emit: &mut dyn FnMut(ChatEvent)) {
        if let Some(said) = self.said_row(ToolStatus::Done) {
            emit(ChatEvent::Tool(said));
            self.messages += 1;
        }
        self.said.clear();
    }

    pub(super) fn usage_row(&self, status: ToolStatus) -> ToolActivity {
        row(
            format!("{}/usage", self.row_id),
            &self.row_id,
            crate::SUBAGENT_USAGE,
            format!(
                "{} {} {:.6}",
                self.spent.input, self.spent.output, self.spent.cost
            ),
            status,
        )
    }

    /// One event of the subagent, passed on as the turn's own.
    pub(super) fn forward(&mut self, event: ChatEvent, emit: &mut dyn FnMut(ChatEvent)) {
        match event {
            ChatEvent::Delta(delta) => {
                self.said.push_str(&delta);
                if let Some(said) = self.said_row(ToolStatus::Running) {
                    emit(ChatEvent::Tool(said));
                }
            }
            ChatEvent::Tool(mut tool) => {
                self.end_message(emit);
                tool.id = format!("{}/{}", self.row_id, tool.id);
                tool.parent.clone_from(&self.row_id);
                self.open.retain(|open| open.id != tool.id);
                if tool.status == ToolStatus::Running {
                    self.open.push(tool.clone());
                }
                emit(ChatEvent::Tool(tool));
            }
            event @ (ChatEvent::FileChange(_)
            | ChatEvent::ResponseHeaders(_)
            | ChatEvent::AutoApproved { .. }) => emit(event),
            // A subagent's calls are not the model's: its report is the `task` result.
            ChatEvent::ToolRound(_) => {}
            ChatEvent::CacheWrite { tokens } => {
                self.cache_write = self.cache_write.saturating_add(tokens);
            }
            event @ (ChatEvent::Usage { .. } | ChatEvent::RoutedUsage { .. }) => {
                self.add_usage(&event);
                let tokens = std::mem::take(&mut self.cache_write);
                if tokens > 0 {
                    emit(ChatEvent::CacheWrite { tokens });
                }
                emit(event);
                emit(ChatEvent::Tool(self.usage_row(ToolStatus::Running)));
            }
            // The subagent's end arrives as its result; the rest is not the turn's to show.
            _ => {}
        }
    }

    fn add_usage(&mut self, event: &ChatEvent) {
        let (model, input_tokens, output_tokens, cached_input_tokens, cost_usd) = match event {
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => (
                &self.priced_as.1,
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                *cost_usd,
            ),
            ChatEvent::RoutedUsage {
                model,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
                ..
            } => (
                model,
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                *cost_usd,
            ),
            _ => return,
        };
        self.spent.cost += if cost_usd > 0.0 {
            cost_usd
        } else {
            crate::model_table::model_info(&self.priced_as.0, model)
                .pricing
                .cost_usd(input_tokens, cached_input_tokens, output_tokens)
        };
        self.spent.input = self.spent.input.saturating_add(input_tokens);
        self.spent.output = self.spent.output.saturating_add(output_tokens);
    }
}
