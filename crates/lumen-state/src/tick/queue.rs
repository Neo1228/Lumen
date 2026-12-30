//! Work queued by the `lumen` CLI for the running desktop app.

use std::path::PathBuf;

use lumen_companion::cli_queue::CliRequest;

use crate::State;
use crate::chat::{MAX_PENDING_PROMPTS, PendingPrompt};
use crate::status::StatusMessage;

impl State {
    pub(super) fn poll_cli_queue(&mut self) -> bool {
        // A phone's Stop is for the process that runs that chat; the others leave it queued.
        let requests =
            lumen_companion::cli_queue::take_where(&self.host.data_dir, |request| match request {
                CliRequest::StopTurn { session } => {
                    self.chat.turn.busy_in(session)
                        || (self.session_on_screen(session) && self.busy())
                }
                _ => true,
            });
        let mut changed = false;
        for request in requests {
            changed = true;
            self.apply_cli_request(request);
        }
        if self.drain_pending_prompt() {
            changed = true;
        }
        changed
    }

    pub(crate) fn apply_cli_request(&mut self, request: CliRequest) {
        match request {
            CliRequest::SetCheckpoint {
                workspace,
                comment,
                status,
            } => {
                let path = PathBuf::from(workspace);
                if path.is_dir() {
                    self.set_checkpoint(&path, comment, status);
                    self.request_workspace_scan();
                }
            }
            CliRequest::OpenFile { path } => {
                self.open_file(&path);
                self.reveal_inspector();
            }
            CliRequest::SendPrompt {
                text,
                workspace,
                session,
            } => self.queue_cli_prompt(text, workspace, session),
            CliRequest::RemotePrompt {
                request,
                text,
                session,
                workspace,
            } => self.queue_remote_prompt(request, text, session, workspace),
            CliRequest::OpenSession { id } => {
                if let Some(index) = self
                    .chats
                    .sessions
                    .iter()
                    .position(|session| session.id == id)
                {
                    self.select_session(index);
                    self.status = StatusMessage::success(lumen_i18n::tr_args(
                        "state.msg.opened_session_id",
                        &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
                    ));
                } else {
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.session_not_found_id",
                        &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
                    ));
                }
            }
            CliRequest::StopTurn { session } => {
                if self.session_on_screen(&session) {
                    self.stop_turn_here();
                } else if self.chat.turn.busy_in(&session) {
                    self.stop_chat_turn(&session);
                    self.halt_goal_check(&session);
                    self.save();
                }
            }
            CliRequest::OpenLink { url } => self.open_deep_link(&url),
            CliRequest::OpenWorkspace { path } => {
                let path = PathBuf::from(&path);
                if path.is_dir() {
                    self.set_workspace(&path);
                } else {
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.workspace_not_found_arg0",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(path.display()))),
                        )],
                    ));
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
            Some(id) => lumen_i18n::tr_args(
                "state.msg.queued_prompt_for_session_id",
                &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
            ),
            None => lumen_i18n::tr("state.msg.queued_prompt"),
        };
        self.chat.turn.queue.push_back(PendingPrompt {
            text,
            workspace,
            session,
            remote: None,
            notes: Vec::new(),
            held: false,
            terminal: None,
            model: None,
        });
        self.status = StatusMessage::from(label);
        if self.chat.turn.queue.len() > MAX_PENDING_PROMPTS {
            if let Some(dropped) = self.chat.turn.queue.pop_front()
                && let Some(request) = dropped.remote
            {
                self.refuse_dropped_remote(&request);
            }
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.queued_prompt_limit_reached_max_pending_prompts_dropped_e70cdc2",
                &[(
                    "MAX_PENDING_PROMPTS",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&MAX_PENDING_PROMPTS)),
                )],
            ));
        }
    }
}
