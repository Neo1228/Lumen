//! Language-server and diagnostics glue: the session lifecycle (start, crash and restart with
//! backoff, stop), document sync, and the `/lsp` command. What the editor shows from a server
//! (hover, completion, rename, ...) lives in `editor/intel.rs`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self};
use std::time::Duration;

use lumen_editor::diagnostics::{Diagnostic, cargo_diagnostics};
use lumen_editor::lsp::{Detection, Event, Session};

use crate::State;
use crate::status::StatusMessage;

/// Bound for a `cargo` diagnostics pass.
const DIAGNOSTICS_TIMEOUT: Duration = Duration::from_secs(20);

/// Marks "something language-server related is in flight" so the tick keeps polling.
pub(super) struct LspJob;

/// How to start (and restart) the connected server.
#[derive(Clone, Debug)]
pub(crate) struct LspPlan {
    pub(crate) binary: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) language: String,
    pub(crate) label: String,
}

/// Most diagnostics listed in `/diagnostics` summaries.
pub(super) const DIAGNOSTICS_SHOWN: usize = 30;

pub(super) fn diagnostics_summary(diagnostics: &[Diagnostic]) -> String {
    diagnostics
        .iter()
        .take(DIAGNOSTICS_SHOWN)
        .map(|diag| {
            format!(
                "{}:{}:{} [{}] {}",
                diag.path, diag.line, diag.column, diag.severity, diag.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl State {
    pub(crate) fn editor_abs_path(&self) -> Option<PathBuf> {
        let editor = self.editor.as_ref()?;
        Some(if Path::new(&editor.path).is_absolute() {
            PathBuf::from(&editor.path)
        } else {
            self.cwd.join(&editor.path)
        })
    }

    /// Start the server for the open file's language when one is installed; say so when not.
    pub(crate) fn lsp_open_editor(&mut self) {
        self.lsp_open_editor_as(false);
    }

    /// `explicit`: the user asked for a language feature, so a missing server is worth saying.
    pub(crate) fn lsp_open_editor_as(&mut self, explicit: bool) {
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        let language = lumen_editor::lsp::language_id(&path);
        if self.tools.lsp_disabled {
            if explicit {
                self.tools.lsp_note = Some(crate::i18n::tr(
                    "state.msg.the_language_server_is_stopped_lsp_start",
                ));
            }
            return;
        }
        if !(explicit || self.tools.lsp_auto || self.tools.lsp_override.is_some()) {
            return;
        }
        if self
            .tools
            .lsp_plan
            .as_ref()
            .is_some_and(|plan| crate::editor::plan_serves(plan, language))
            && self.tools.lsp.is_some()
        {
            self.lsp_send_open(&path, language);
            return;
        }
        // Another language: a server already running for it comes back, else the current one
        // is parked (not stopped) and the language's own server starts.
        if let Some(index) = self.lsp_parked_for(language) {
            self.lsp_unpark(index);
            self.lsp_send_open(&path, language);
            return;
        }
        if let Some(plan) = self.tools.lsp_override.clone() {
            self.lsp_park_active();
            self.lsp_start(
                LspPlan {
                    language: language.to_owned(),
                    ..plan
                },
                &path,
            );
            return;
        }
        match lumen_editor::lsp::detect(language, &self.cwd) {
            Detection::Found { spec, path: binary } => {
                let plan = LspPlan {
                    binary,
                    args: spec.args.iter().map(|a| (*a).to_owned()).collect(),
                    language: language.to_owned(),
                    label: spec.command.to_owned(),
                };
                self.lsp_park_active();
                self.lsp_start(plan, &path);
            }
            other => {
                self.tools.lsp_note = other.message(language);
            }
        }
    }

    fn lsp_send_open(&mut self, path: &Path, language: &str) {
        let text = self
            .editor
            .as_ref()
            .map(|e| e.text.clone())
            .unwrap_or_default();
        if let Some(session) = self.tools.lsp.as_mut() {
            session.did_open(path, language, &text);
        }
        self.lsp_schedule_decor(true);
    }

    /// Spawn the server for `plan` (replacing a running one) and open the editor's document.
    pub(crate) fn lsp_start(&mut self, plan: LspPlan, open: &Path) {
        self.lsp_stop_session();
        match Session::spawn_with(&plan.binary, &plan.args, &self.cwd, self.remote_schemas) {
            Ok(session) => {
                self.tools.lsp = Some(session);
                self.tools.lsp_command = Some(plan.label.clone());
                self.tools.lsp_backoff.started(self.store.clock.now());
                self.tools.lsp_note = None;
                self.tools.lsp_job = Some(LspJob);
                let language = plan.language.clone();
                self.tools.lsp_plan = Some(plan);
                self.lsp_send_open(open, &language);
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.starting_language_server_arg0",
                    &[(
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(
                            &(self.tools.lsp_command.clone().unwrap_or_default()),
                        )),
                    )],
                ));
            }
            Err(message) => {
                self.tools.lsp_note = Some(message.clone());
                self.status = StatusMessage::from(message);
            }
        }
    }

    /// Drop the running session off the UI thread (shutdown waits for the process).
    pub(crate) fn lsp_stop_session(&mut self) {
        if let Some(session) = self.tools.lsp.take() {
            std::thread::spawn(move || drop(session));
        }
        self.tools.lsp_job = None;
        self.tools.lsp_load.reset();
        self.clear_lsp_popups();
        self.lsp_clear_decor();
        self.tools.lsp_format_wait = None;
    }

    /// Close the editor's document on the server (the editor is going away).
    pub(crate) fn lsp_close_editor(&mut self) {
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        if let Some(session) = self.tools.lsp.as_mut() {
            session.did_close(&path);
        }
        self.clear_lsp_popups();
        self.lsp_clear_decor();
    }

    /// The buffer changed: tell the server (incrementally when it wants that).
    pub(crate) fn notify_lsp_editor(&mut self, path: &str) {
        let Some(session) = self.tools.lsp.as_mut() else {
            return;
        };
        let full = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            self.cwd.join(path)
        };
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        session.did_change(&full, &editor.text);
        self.lsp_schedule_decor(false);
    }

    pub(crate) fn notify_lsp_saved(&mut self) {
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        if let Some(session) = self.tools.lsp.as_mut() {
            session.did_save(&path);
        }
    }

    /// Drain the session, restart a dead one when its backoff is due, keep the tick polling while
    /// anything is outstanding. Returns whether something visible changed.
    pub(super) fn poll_lsp_job(&mut self) -> bool {
        let now = self.store.clock.now();
        let mut changed = self.poll_parked_servers();
        changed |= self.poll_lsp_apply();
        let applying = self.tools.lsp_x.apply.is_some();
        if self.tools.lsp.is_none() && self.tools.lsp_backoff.take_due(now) {
            changed |= self.lsp_restart();
        }
        let decor_waiting = self.tools.lsp.is_some() && self.lsp_decor_pending();
        let Some(session) = self.tools.lsp.as_mut() else {
            self.tools.lsp_job =
                (self.tools.lsp_backoff.waiting() || applying || decor_waiting).then_some(LspJob);
            return changed || self.poll_lsp_format_deadline();
        };
        let events = session.poll();
        let busy = !session.is_ready() || session.pending_count() > 0 || applying || decor_waiting;
        self.tools.lsp_job = (busy && !session.is_dead()).then_some(LspJob);
        for event in events {
            changed = true;
            self.lsp_event(event);
        }
        changed |= self.poll_lsp_decor();
        changed |= self.lsp_probe_loading();
        changed |= self.poll_lsp_format_deadline();
        changed
    }

    fn lsp_event(&mut self, event: Event) {
        match event {
            Event::Ready(caps) => {
                self.tools.lsp_encoding = caps.encoding;
                let name = if caps.name.is_empty() {
                    self.tools.lsp_command.clone().unwrap_or_default()
                } else {
                    caps.name.clone()
                };
                self.tools.lsp_caps = Some(caps);
                self.tools.lsp_note = None;
                let restarted = std::mem::take(&mut self.tools.lsp_x.restart_pending);
                self.status = StatusMessage::info(if restarted {
                    crate::i18n::tr_args(
                        "state.msg.language_server_restarted_name",
                        &[(
                            "name",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                        )],
                    )
                } else {
                    crate::i18n::tr_args(
                        "state.msg.language_server_ready_name",
                        &[(
                            "name",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                        )],
                    )
                });
                self.lsp_schedule_decor(true);
            }
            Event::Diagnostics { path, items } => {
                self.lsp_diagnostics.retain(|diag| diag.path != path);
                self.lsp_diagnostics.extend(items);
            }
            Event::Response {
                kind,
                token,
                path,
                version,
                result,
            } => self.lsp_response(kind, token, &path, version, result),
            Event::ApplyEdit { id, label, edit } => self.lsp_server_apply_edit(id, label, &edit),
            Event::Exited(reason) => self.lsp_exited(&reason),
        }
    }

    fn lsp_exited(&mut self, reason: &str) {
        let reopen = self
            .tools
            .lsp
            .as_ref()
            .map(Session::open_documents)
            .unwrap_or_default();
        self.lsp_stop_session();
        self.tools.lsp_caps = None;
        self.tools.lsp_reopen = reopen;
        self.tools.lsp_command = None;
        match self.tools.lsp_backoff.crashed(self.store.clock.now()) {
            Some(due) => {
                let wait = due.saturating_duration_since(self.store.clock.now());
                self.tools.lsp_note = Some(crate::i18n::tr_args(
                    "state.msg.language_server_stopped_reason_restarting_in_secs_s",
                    &[
                        (
                            "reason",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                        ),
                        (
                            "secs",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &(wait.as_secs().max(1)),
                            )),
                        ),
                    ],
                ));
            }
            None => {
                self.tools.lsp_note = Some(crate::i18n::tr_args(
                    "state.msg.language_server_stopped_reason_gave_up_after_repeated_cr_5d3a361",
                    &[(
                        "reason",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                    )],
                ));
            }
        }
        self.status = StatusMessage::from(self.tools.lsp_note.clone().unwrap_or_default());
    }

    fn lsp_restart(&mut self) -> bool {
        let Some(plan) = self.tools.lsp_plan.clone() else {
            return false;
        };
        let reopen = std::mem::take(&mut self.tools.lsp_reopen);
        let Some(first) = self
            .editor_abs_path()
            .or_else(|| reopen.first().map(|(p, _, _)| p.clone()))
        else {
            return false;
        };
        self.lsp_start(plan, &first);
        if let Some(session) = self.tools.lsp.as_mut() {
            for (path, language, text) in reopen {
                if Some(&path) != self.editor.as_ref().map(|_| &first) {
                    session.did_open(&path, &language, &text);
                }
            }
            self.tools.lsp_x.restart_pending = true;
        }
        true
    }

    // ---- `/lsp` ----------------------------------------------------------------------------------

    pub(super) fn handle_lsp_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        let (word, arg) = trimmed
            .split_once(char::is_whitespace)
            .map_or((trimmed, ""), |(w, a)| (w, a.trim()));
        match word {
            "" | "status" => self.lsp_status(),
            "stop" => self.lsp_stop(),
            "restart" => self.lsp_manual_restart(),
            "diagnostics" | "problems" => self.lsp_show_diagnostics(),
            "format" => self.lsp_format_command(),
            "hover" => self.lsp_hover(),
            "def" | "definition" => self.lsp_definition(),
            "complete" => self.lsp_complete(None),
            "refs" | "references" => self.lsp_references(),
            "impl" | "implementation" => self.lsp_implementation(),
            "type" | "typedef" => self.lsp_type_definition(),
            "outline" => self.lsp_outline(),
            "symbols" | "symbol" => self.lsp_workspace_symbols(arg),
            "actions" | "fix" => self.lsp_code_actions(),
            "signature" | "sig" => self.lsp_signature_command(),
            "servers" => self.lsp_servers_status(),
            "rename" => self.lsp_rename_command(arg),
            "start" => {
                self.tools.lsp_disabled = false;
                self.tools.lsp_backoff.reset();
                self.lsp_open_editor_as(true);
                if self.tools.lsp.is_none() {
                    self.status =
                        StatusMessage::from(self.tools.lsp_note.clone().unwrap_or_else(|| {
                            crate::i18n::tr("state.msg.open_a_file_in_the_editor_first")
                        }));
                }
            }
            _ => self.lsp_start_custom(trimmed),
        }
    }

    fn lsp_status(&mut self) {
        let diagnostics =
            lumen_provider::count_noun(self.lsp_diagnostics.len(), "diagnostic", "diagnostics");
        let state = match self.tools.lsp.as_ref() {
            Some(session) if session.is_ready() => crate::i18n::tr_args(
                "state.msg.lsp_connected_command",
                &[(
                    "command",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(self.tools.lsp_command.clone().unwrap_or_default()),
                    )),
                )],
            ),
            Some(_) => crate::i18n::tr("state.msg.lsp_starting"),
            None => self
                .tools
                .lsp_note
                .clone()
                .unwrap_or_else(|| crate::i18n::tr("state.msg.lsp_not_started")),
        };
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.state_diagnostics",
            &[
                (
                    "state",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&state)),
                ),
                (
                    "diagnostics",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&diagnostics)),
                ),
            ],
        ));
    }

    fn lsp_servers_status(&mut self) {
        let names = self.lsp_server_names();
        self.status = StatusMessage::info(if names.is_empty() {
            crate::i18n::tr("state.msg.no_language_server_is_running")
        } else {
            crate::i18n::tr_args(
                "state.msg.language_servers_names",
                &[(
                    "names",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(names.join(", ")))),
                )],
            )
        });
    }

    fn lsp_stop(&mut self) {
        self.lsp_stop_parked();
        self.lsp_stop_session();
        self.tools.lsp_disabled = true;
        self.tools.lsp_backoff.reset();
        self.tools.lsp_caps = None;
        self.tools.lsp_command = None;
        self.lsp_diagnostics.clear();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.lsp_stopped"));
    }

    fn lsp_manual_restart(&mut self) {
        self.tools.lsp_disabled = false;
        self.tools.lsp_backoff.reset();
        let Some(plan) = self.tools.lsp_plan.clone() else {
            self.lsp_open_editor();
            return;
        };
        let Some(path) = self.editor_abs_path() else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.open_a_file_in_the_editor_first"));
            return;
        };
        self.lsp_start(plan, &path);
        if self.tools.lsp.is_some() {
            self.tools.lsp_x.restart_pending = true;
        }
    }

    fn lsp_show_diagnostics(&mut self) {
        if self.lsp_diagnostics.is_empty() {
            self.push_system(crate::i18n::tr("korean.msg.no_lsp_diagnostics"));
        } else {
            let lines: Vec<String> = self
                .lsp_diagnostics
                .iter()
                .map(|diag| diag.summary())
                .collect();
            self.push_system(lines.join("\n"));
        }
    }

    /// `/lsp <command> [args]`: start any server by hand for the open file.
    fn lsp_start_custom(&mut self, trimmed: &str) {
        let mut parts = trimmed.split_whitespace();
        let Some(command) = parts.next() else {
            return;
        };
        let args: Vec<String> = parts.map(str::to_owned).collect();
        let search = lumen_common::proc::login_env::var(lumen_core::env::PATH).unwrap_or_default();
        let binary = if command.contains('/') {
            Some(PathBuf::from(command))
        } else {
            lumen_editor::lsp::servers::find_executable(command, &search, &[], &self.cwd)
        };
        let Some(binary) = binary else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.lsp_start_failed_command_was_not_found_on_path",
                &[(
                    "command",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&command)),
                )],
            ));
            return;
        };
        let language = self
            .editor_abs_path()
            .map_or("plaintext", |p| lumen_editor::lsp::language_id(&p))
            .to_owned();
        let plan = LspPlan {
            binary,
            args,
            language,
            label: command.to_owned(),
        };
        self.tools.lsp_disabled = false;
        let open = self.editor_abs_path().unwrap_or_else(|| self.cwd.clone());
        self.lsp_start(plan, &open);
    }

    pub fn diagnostics_for(&self, path: &str) -> Vec<&Diagnostic> {
        let path = path.trim_start_matches("./");
        if path.is_empty() {
            return Vec::new();
        }
        let suffix = format!("/{path}");
        self.diagnostics
            .iter()
            .filter(|diag| {
                diag.path == path
                    || diag.path.ends_with(&suffix)
                    || path.ends_with(&format!("/{}", diag.path))
            })
            .collect()
    }

    pub fn run_diagnostics(&mut self, print_when_done: bool) {
        if self.diag.running {
            if print_when_done {
                self.diag.requested = true;
            }
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.diag.rx = Some(rx);
        self.diag.running = true;
        self.diag.requested = print_when_done;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.running_diagnostics"));
        let cwd = self.cwd.clone();
        let check = self.diag.check.unwrap_or(cargo_diagnostics);
        std::thread::spawn(crate::i18n::inherit(move || {
            let diagnostics = check(&cwd, DIAGNOSTICS_TIMEOUT);
            let _ = tx.send(diagnostics);
        }));
    }

    /// True once a diagnostics run has completed for this state, even when the
    /// run returned zero findings.
    pub fn diagnostics_has_run(&self) -> bool {
        self.diag.completed
    }
}

/// Background `cargo check` diagnostics run and its completion channel.
#[derive(Default)]
pub(crate) struct DiagState {
    pub(crate) completed: bool,
    pub(crate) running: bool,
    pub(crate) requested: bool,
    pub(crate) auto_pending: bool,
    /// Stands in for `cargo check` in tests, which must not build whatever surrounds them.
    pub(crate) check: Option<fn(&Path, Duration) -> Vec<Diagnostic>>,
    pub(crate) rx: Option<mpsc::Receiver<Vec<Diagnostic>>>,
}
