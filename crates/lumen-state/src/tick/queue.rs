//! Work queued by the `lumen` CLI for the running desktop app.

use std::path::PathBuf;

use lumen_companion::cli_queue::CliRequest;

use crate::State;
use crate::chat::{MAX_PENDING_PROMPTS, PendingPrompt};
use crate::status::StatusMessage;

impl State {
    pub(super) fn poll_cli_queue(&mut self) -> bool {
        let requests = lumen_companion::cli_queue::take_all(&self.data_dir);
        let mut changed = false;
        for request in requests {
            changed = true;
            self.apply_cli_request(request);
        }
        if !self.busy() && self.drain_pending_prompt() {
            changed = true;
        }
        changed
    }

    fn apply_cli_request(&mut self, request: CliRequest) {
        match request {
            CliRequest::OpenFile { path } => {
                self.open_file(&path);
                if !self.inspector_open {
                    self.inspector_open = true;
                }
            }
            CliRequest::SendPrompt {
                text,
                workspace,
                session,
            } => self.queue_cli_prompt(text, workspace, session),
            CliRequest::OpenSession { id } => {
                if let Some(index) = self.sessions.iter().position(|session| session.id == id) {
                    self.select_session(index);
                    self.status = StatusMessage::success(format!("Opened session {id}"));
                } else {
                    self.status = StatusMessage::info(format!("Session not found: {id}"));
                }
            }
            CliRequest::OpenWorkspace { path } => {
                let path = PathBuf::from(&path);
                if path.is_dir() {
                    self.set_workspace(&path);
                } else {
                    self.status =
                        StatusMessage::info(format!("Workspace not found: {}", path.display()));
                }
            }
        }
    }

    fn queue_cli_prompt(
        &mut self,
        text: String,
        workspace: Option<String>,
        session: Option<String>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let label = match &session {
            Some(id) => format!("Queued prompt for session {id}"),
            None => "Queued prompt".to_owned(),
        };
        self.turn.queue.push_back(PendingPrompt {
            text,
            workspace,
            session,
        });
        self.status = StatusMessage::from(label);
        if self.turn.queue.len() > MAX_PENDING_PROMPTS {
            self.turn.queue.pop_front();
            self.status = StatusMessage::info(format!(
                "Queued prompt limit reached ({MAX_PENDING_PROMPTS}) · dropped the oldest"
            ));
        }
    }
}
