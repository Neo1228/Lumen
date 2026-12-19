//! Several language servers at once: opening a file of another language parks the running
//! server instead of stopping it, and coming back to its language brings it back with its
//! documents still open. Parked servers keep publishing diagnostics.

use std::path::PathBuf;
use std::time::Instant;

use lumen_editor::lsp::{Backoff, Event, ServerCaps, Session};

use crate::State;
use crate::lsp::LspPlan;
use crate::status::StatusMessage;

/// A server of another language than the one being edited.
pub(crate) struct ParkedServer {
    /// `None` while waiting for its crash-restart delay.
    session: Option<Session>,
    plan: LspPlan,
    caps: Option<ServerCaps>,
    command: Option<String>,
    /// Documents to reopen after a crash restart.
    reopen: Vec<(PathBuf, String, String)>,
    backoff: Backoff,
    due: Option<Instant>,
    restarting: bool,
}

impl ParkedServer {
    pub(crate) fn name(&self) -> &str {
        self.command
            .as_deref()
            .or_else(|| self.session.as_ref().map(Session::command))
            .unwrap_or(&self.plan.label)
    }
}

/// Whether a server started from `plan` serves `language` (the plan's own language, or any
/// language the built-in table gives to the same command).
pub(crate) fn plan_serves(plan: &LspPlan, language: &str) -> bool {
    plan.language == language
        || lumen_editor::lsp::specs_for(language).any(|spec| spec.command == plan.label)
}

impl State {
    /// Put the running server aside (nothing to do without one).
    pub(crate) fn lsp_park_active(&mut self) {
        let (Some(session), Some(plan)) = (self.tools.lsp.take(), self.tools.lsp_plan.take())
        else {
            return;
        };
        if session.is_dead() {
            std::thread::spawn(move || drop(session));
            return;
        }
        let mut backoff = Backoff::default();
        backoff.started(self.store.clock.now());
        self.tools.lsp_x.parked.push(ParkedServer {
            session: Some(session),
            plan,
            caps: self.tools.lsp_caps.take(),
            command: self.tools.lsp_command.take(),
            reopen: Vec::new(),
            backoff,
            due: None,
            restarting: false,
        });
        self.clear_lsp_popups();
        self.tools.lsp_load.reset();
        self.tools.lsp_format_wait = None;
    }

    /// Make the parked server at `index` the active one.
    pub(crate) fn lsp_unpark(&mut self, index: usize) {
        if index >= self.tools.lsp_x.parked.len() {
            return;
        }
        let parked = self.tools.lsp_x.parked.remove(index);
        let Some(session) = parked.session else {
            return;
        };
        self.lsp_park_active();
        self.tools.lsp_encoding = session.encoding();
        self.tools.lsp = Some(session);
        self.tools.lsp_plan = Some(parked.plan);
        self.tools.lsp_caps = parked.caps;
        self.tools.lsp_command = parked.command;
        self.tools.lsp_note = None;
    }

    /// The parked server that serves `language`.
    pub(crate) fn lsp_parked_for(&self, language: &str) -> Option<usize> {
        self.tools.lsp_x.parked.iter().position(|parked| {
            plan_serves(&parked.plan, language)
                && parked
                    .session
                    .as_ref()
                    .is_some_and(|session| !session.is_dead())
        })
    }

    pub(crate) fn clear_lsp_popups(&mut self) {
        self.tools.hover = None;
        self.tools.completion = None;
        self.tools.lsp_x.menu = None;
        self.tools.lsp_x.signature = None;
        self.tools.lsp_x.resolving = None;
    }

    /// Stop every parked server (off the UI thread: shutdown waits for the process).
    pub(crate) fn lsp_stop_parked(&mut self) {
        for parked in std::mem::take(&mut self.tools.lsp_x.parked) {
            std::thread::spawn(move || drop(parked));
        }
    }

    /// Drain parked servers: their diagnostics still count; a crashed one restarts after its
    /// backoff with its documents reopened. Returns whether anything changed.
    pub(crate) fn poll_parked_servers(&mut self) -> bool {
        let now = self.store.clock.now();
        let mut changed = false;
        let mut lost = Vec::new();
        let mut restarted_name: Option<String> = None;
        for (index, parked) in self.tools.lsp_x.parked.iter_mut().enumerate() {
            let parked_name = parked
                .command
                .clone()
                .unwrap_or_else(|| parked.plan.label.clone());
            let Some(session) = parked.session.as_mut() else {
                continue;
            };
            for event in session.poll() {
                match event {
                    Event::Ready(caps) => {
                        parked.caps = Some(caps);
                        parked.backoff.started(now);
                        if parked.restarting {
                            parked.restarting = false;
                            parked.due = None;
                            restarted_name = Some(parked_name.clone());
                        }
                        changed = true;
                    }
                    Event::Diagnostics { path, items } => {
                        self.lsp_diagnostics.retain(|diag| diag.path != path);
                        self.lsp_diagnostics.extend(items);
                        changed = true;
                    }
                    Event::ApplyEdit { id, .. } => session.reply_apply_edit(
                        &id,
                        false,
                        Some("that language server is not the one being edited"),
                    ),
                    Event::Exited(reason) => lost.push((index, reason)),
                    Event::Response { .. } => {}
                }
            }
        }
        if let Some(name) = restarted_name {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.language_server_restarted_name",
                &[(
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                )],
            ));
        }
        for (index, reason) in lost.into_iter().rev() {
            let mut parked = self.tools.lsp_x.parked.remove(index);
            let reopen = parked
                .session
                .as_ref()
                .map(Session::open_documents)
                .unwrap_or_default();
            if let Some(session) = parked.session.take() {
                std::thread::spawn(move || drop(session));
            }
            let name = parked.name().to_owned();
            match parked.backoff.crashed(now) {
                Some(due) => {
                    parked.reopen = reopen;
                    parked.caps = None;
                    parked.due = Some(due);
                    parked.restarting = true;
                    self.tools.lsp_x.parked.insert(index, parked);
                    self.status = StatusMessage::from(crate::i18n::tr_args(
                        "state.msg.language_server_name_stopped_reason_restarting_in_arg0_s",
                        &[
                            (
                                "name",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                            ),
                            (
                                "reason",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                            ),
                            (
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                    &(due.saturating_duration_since(now).as_secs().max(1)),
                                )),
                            ),
                        ],
                    ));
                }
                None => {
                    self.status = StatusMessage::from(crate::i18n::tr_args(
                        "state.msg.language_server_name_stopped_reason_gave_up_after_repeat_c7775cb",
                        &[
                            (
                                "name",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                            ),
                            (
                                "reason",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                            ),
                        ],
                    ));
                }
            }
            changed = true;
        }
        changed |= self.restart_due_parked(now);
        changed
    }

    /// Restart parked servers whose crash delay is due.
    fn restart_due_parked(&mut self, now: Instant) -> bool {
        let mut changed = false;
        let due: Vec<usize> = self
            .tools
            .lsp_x
            .parked
            .iter()
            .enumerate()
            .filter(|(_, parked)| {
                parked.session.is_none() && parked.due.is_some_and(|due| now >= due)
            })
            .map(|(index, _)| index)
            .collect();
        for index in due.into_iter().rev() {
            let mut parked = self.tools.lsp_x.parked.remove(index);
            parked.due = None;
            let reopen = std::mem::take(&mut parked.reopen);
            let name = parked.name().to_owned();
            match Session::spawn(&parked.plan.binary, &parked.plan.args, &self.cwd) {
                Ok(mut session) => {
                    for (path, language, text) in reopen {
                        session.did_open(&path, &language, &text);
                    }
                    parked.session = Some(session);
                    parked.caps = None;
                    parked.restarting = true;
                    parked.backoff.started(now);
                    self.tools.lsp_x.parked.insert(index, parked);
                    changed = true;
                }
                Err(message) => {
                    parked.reopen = reopen;
                    if let Some(due) = parked.backoff.crashed(now) {
                        parked.due = Some(due);
                        parked.restarting = true;
                        self.tools.lsp_x.parked.insert(index, parked);
                        self.status = StatusMessage::from(crate::i18n::tr_args(
                            "state.msg.language_server_name_failed_to_restart_message_retrying_cb8011b",
                            &[
                                (
                                    "name",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                                ),
                                (
                                    "message",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&message)),
                                ),
                                (
                                    "arg0",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                        &(due.saturating_duration_since(now).as_secs().max(1)),
                                    )),
                                ),
                            ],
                        ));
                    } else {
                        self.status = StatusMessage::from(crate::i18n::tr_args(
                            "state.msg.language_server_name_failed_to_restart_message",
                            &[
                                (
                                    "name",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                                ),
                                (
                                    "message",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&message)),
                                ),
                            ],
                        ));
                    }
                    changed = true;
                }
            }
        }
        changed
    }

    /// Names of the running servers, the active one first.
    pub fn lsp_server_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tools.lsp_command.iter().cloned().collect();
        names.extend(
            self.tools
                .lsp_x
                .parked
                .iter()
                .map(|parked| parked.name().to_owned()),
        );
        names
    }
}

#[cfg(test)]
impl State {
    /// Make the parked server's document crash (tests the parked crash restart).
    pub(crate) fn crash_parked_for_test(&mut self, index: usize) -> bool {
        let Some(parked) = self.tools.lsp_x.parked.get_mut(index) else {
            return false;
        };
        let Some(session) = parked.session.as_mut() else {
            return false;
        };
        let docs = session.open_documents();
        if let Some((path, _, original)) = docs.first() {
            let (path, original) = (path.clone(), original.clone());
            session.did_change(&path, "CRASH\n");
            // The server exits on the first change; keep the Session's copy of the document intact
            // so the restart reopens the real text.
            session.did_change(&path, &original);
        } else {
            // No document is open on the parked server: open one that crashes it and close it
            // again in the local bookkeeping.
            let path = session.root().join(".lumen-crash.rs");
            session.did_open(&path, "rust", "CRASH\n");
            session.did_close(&path);
        }
        true
    }
}
