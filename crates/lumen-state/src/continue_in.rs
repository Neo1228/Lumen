//! Carrying work between surfaces: a chat goes on in an agent terminal and an agent terminal
//! goes on in a chat, both by the agent's own session id, and a selection in a file is quoted
//! into the composer.

use lumen_agent_history::{ScanLimits, Source, load_transcript, scan_source};
use lumen_core::textfield::boundary;

use crate::State;
use crate::agent_hibernate::find_session;
use crate::status::StatusMessage;
use crate::types::CenterTab;
use lumen_common::host::home_dir;

/// The agents whose conversations a chat and a terminal can share, with the chat's provider.
fn shared_agents() -> impl Iterator<Item = (&'static str, &'static str)> {
    lumen_agents::AGENTS
        .iter()
        .filter(|spec| spec.has_transcripts)
        .filter_map(|spec| Some((spec.id, spec.chat_provider?)))
}

/// `text` fenced as code in `lang`, with a fence longer than any backtick run inside it.
fn fenced(lang: &str, text: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for ch in text.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{lang}\n{}\n{fence}", text.trim_end_matches('\n'))
}

impl State {
    /// Resume the agent conversation behind chat `index` in a new terminal tab.
    pub fn continue_chat_in_terminal(&mut self, index: usize) {
        let Some(id) = self
            .chats
            .sessions
            .get(index)
            .map(|session| session.id.clone())
        else {
            return;
        };
        if self.chat.turn.busy_in(&id) {
            self.status = StatusMessage::info(lumen_i18n::tr("sidebar_home.continue.busy"));
            return;
        }
        let dir = self.host.data_dir.clone();
        let found = shared_agents()
            .filter_map(|(agent, provider)| {
                let (session, updated) = self
                    .chat
                    .approval
                    .agent_sessions
                    .remembered(&dir, &id, provider)?;
                Some((updated, agent, session))
            })
            .max();
        let Some((_, agent, session)) = found else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("sidebar_home.continue.no_chat_session"));
            return;
        };
        self.resume_agent_session(agent, &session);
    }

    /// Open the conversation of the agent in the active terminal tab as a chat bound to the
    /// same session id: the chat shows its transcript and the next turn resumes it.
    pub(crate) fn continue_terminal_in_chat(&mut self) {
        self.sync_terminal_pane();
        let Some(running) = self.terms.term.agent.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr("automation_dash.fork.no_agent"));
            return;
        };
        let (agent, known, cwd, launched) = (
            running.agent,
            running.session.as_ref().map(|session| session.id.clone()),
            running.cwd.clone(),
            running.launched,
        );
        let Some((_, provider)) = shared_agents().find(|(name, _)| *name == agent) else {
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "sidebar_home.continue.unsupported",
                &[("name", lumen_i18n::Arg::Str(agent))],
            ));
            return;
        };
        if self.turn_is_here() {
            self.status = StatusMessage::info(lumen_i18n::tr("sidebar_home.continue.busy"));
            return;
        }
        let history_home = self.fleet.agent_history.home.clone();
        let Some(home) = history_home
            .or_else(|| self.fleet.agent_launch.sessions_home())
            .or_else(home_dir)
        else {
            return;
        };
        self.spawn_task(
            lumen_i18n::tr("sidebar_home.continue.reading"),
            move || {
                let id = known
                    .or_else(|| find_session(&home, &cwd, agent, launched).map(|found| found.id))?;
                let limits = ScanLimits::default();
                let imported = Source::parse(agent).and_then(|source| {
                    let meta = scan_source(&home, source, &limits)
                        .into_iter()
                        .find(|meta| meta.id == id)?;
                    let transcript = load_transcript(&meta, &limits)?;
                    Some((meta.title, transcript.messages))
                });
                Some((id, imported))
            },
            move |state, found| {
                let Some((id, imported)) = found else {
                    state.status =
                        StatusMessage::info(lumen_i18n::tr("automation_dash.fork.no_session"));
                    return;
                };
                state.open_bound_chat(agent, provider, &id, imported);
            },
        );
    }

    /// A new chat tied to the agent conversation `id`, holding its transcript when one was read.
    fn open_bound_chat(
        &mut self,
        agent: &str,
        provider: &str,
        id: &str,
        imported: Option<(String, Vec<crate::model::Msg>)>,
    ) {
        self.new_session();
        let now = lumen_core::timeutil::now_secs();
        let read = imported.is_some();
        let fallback = format!("{agent} {}", id.chars().take(8).collect::<String>());
        let (title, messages) = imported.unwrap_or((fallback, Vec::new()));
        let history_len = messages.len();
        let Some(session) = self.active_session_mut() else {
            return;
        };
        session.title = title;
        session.messages = messages;
        session.updated = now;
        let chat = session.id.clone();
        self.bind_chat_to_agent(&chat, provider, id, history_len);
        // The chat must run on that agent to resume it: an unavailable one says why on send.
        let models = self.models.providers.models();
        let model = models
            .iter()
            .find(|model| model.provider == provider && model.available)
            .or_else(|| models.iter().find(|model| model.provider == provider))
            .map(|model| model.id.clone());
        if let Some(model) = model {
            self.select_model(provider, &model);
        }
        self.save();
        self.status = StatusMessage::from(lumen_i18n::tr(if read {
            "sidebar_home.continue.opened"
        } else {
            "sidebar_home.continue.opened_blank"
        }));
    }

    /// Make the next turn of chat `chat` on `provider` resume the agent's session `id`.
    pub(crate) fn bind_chat_to_agent(
        &mut self,
        chat: &str,
        provider: &str,
        id: &str,
        history_len: usize,
    ) {
        let dir = self.host.data_dir.clone();
        self.chat.approval.agent_sessions.bind(
            &dir,
            chat,
            provider,
            id,
            history_len,
            lumen_core::timeutil::now_secs(),
        );
    }

    /// Quote the editor selection (the caret line without one), or the picked line of the
    /// viewer, into the composer with its place.
    pub fn editor_add_selection_to_chat(&mut self) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_selected"));
            return;
        };
        let path = viewer.path.clone();
        let picked = match self.code.editor.as_ref().filter(|_| self.code.edit_mode) {
            Some(editor) => {
                let anchor = editor.anchor.unwrap_or(editor.cursor);
                let (mut from, mut to) = (anchor.min(editor.cursor), anchor.max(editor.cursor));
                if from == to {
                    from = boundary::line_start(&editor.text, from);
                    to = boundary::line_end(&editor.text, from);
                }
                let first = boundary::line_of(&editor.text, from);
                // A selection ending right after a line break does not include the next line.
                let inside = editor.text.get(from..to).unwrap_or_default();
                let last = first + inside.trim_end_matches('\n').matches('\n').count();
                Some((first, last, inside.to_owned()))
            }
            None => viewer
                .selected_line
                .and_then(|line| Some((line, line, viewer.lines.get(line)?.to_owned()))),
        };
        let Some((first, last, text)) = picked.filter(|(_, _, text)| !text.trim().is_empty())
        else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_selected"));
            return;
        };
        let lines = if last > first {
            format!("{}-{}", first + 1, last + 1)
        } else {
            (first + 1).to_string()
        };
        let lang = std::path::Path::new(&path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        let quote = format!("`{path}:{lines}`\n{}\n\n", fenced(lang, &text));
        self.add_to_chat(&quote);
    }

    /// Put `quote` into the composer, bringing the chat on screen when it is not.
    pub(crate) fn add_to_chat(&mut self, quote: &str) {
        self.show_chat_for_composer();
        self.focus_composer();
        self.insert_draft(quote);
        self.status = StatusMessage::info(lumen_i18n::tr("sidebar_home.continue.added"));
    }

    /// The composer lives in the primary chat pane: show the chat there when something else is.
    pub(crate) fn show_chat_for_composer(&mut self) {
        if self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
    }
}
