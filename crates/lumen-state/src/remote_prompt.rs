//! Prompts from a paired phone. They leave the desktop where it is: the turn runs in the
//! session's own folder without switching workspace or selecting the session, and what became
//! of each request is published back to the phone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::State;
use crate::chat::{MAX_PENDING_PROMPTS, PendingPrompt};
use crate::status::StatusMessage;

/// Outcomes kept for phones to read.
const RESULTS_KEPT: usize = 20;
/// Workspaces a phone can start a task in.
const WORKSPACES_OFFERED: usize = 12;
/// Worktrees of the listed projects a phone can start a task in, on top of the recent folders.
const PROJECT_WORKSPACES_OFFERED: usize = 40;
/// Sessions whose folder is remembered before entries of deleted sessions are dropped.
const HOMES_KEPT: usize = 1_000;
/// A larger phone mirror is not read back.
const MIRROR_BYTES_MAX: u64 = 4 * 1024 * 1024;

/// What became of one phone request, as the phone reads it.
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct RemoteResult {
    request: String,
    /// `queued`, `sent` or `refused`.
    status: &'static str,
    /// Why it was refused, so the phone can say it in its own language; empty otherwise.
    code: &'static str,
    session: String,
    message: String,
}

/// The folder of every session in the phone mirror the last run wrote.
fn load_homes(data_dir: &Path) -> BTreeMap<String, String> {
    let path = data_dir.join(lumen_core::paths::COMPANION_STATE_FILE);
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > MIRROR_BYTES_MAX) {
        return BTreeMap::new();
    }
    let mirror: serde_json::Value = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    mirror
        .get("sessions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|session| {
            let id = session.get("id")?.as_str()?;
            let folder = session.get("workspace")?.as_str()?;
            Some((id.to_owned(), folder.to_owned()))
        })
        .collect()
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

impl State {
    fn session_homes(&self) -> &BTreeMap<String, String> {
        self.app
            .settings_ui
            .mobile
            .session_homes
            .get_or_init(|| load_homes(&self.host.data_dir))
    }

    /// The folder `session_id` last ran in, when known.
    pub(crate) fn session_home(&self, session_id: &str) -> Option<&str> {
        self.session_homes().get(session_id).map(String::as_str)
    }

    /// Remember that a turn of `session_id` runs in `folder`.
    pub(crate) fn note_session_home(&mut self, session_id: &str, folder: &Path) {
        let folder = folder.to_string_lossy().into_owned();
        if self.session_home(session_id) == Some(folder.as_str()) {
            return;
        }
        let Some(homes) = self.app.settings_ui.mobile.session_homes.get_mut() else {
            return;
        };
        homes.insert(session_id.to_owned(), folder);
        if homes.len() > HOMES_KEPT {
            homes.retain(|id, _| self.chats.sessions.iter().any(|session| &session.id == id));
        }
    }

    /// Folders offered to phones for a new task: the open one, then the recent ones.
    pub(crate) fn phone_workspaces(&self) -> Vec<serde_json::Value> {
        let mut seen: Vec<String> = vec![self.ws.cwd.to_string_lossy().into_owned()];
        for recent in &self.ws.recent_workspaces {
            if !seen.contains(recent) && !self.store.session_sync.adopted_recent.contains(recent) {
                seen.push(recent.clone());
            }
        }
        seen.truncate(WORKSPACES_OFFERED);
        let mut offered: Vec<(String, String)> = seen
            .into_iter()
            .map(|path| {
                let name = folder_name(Path::new(&path));
                (path, name)
            })
            .collect();
        let limit = offered.len() + PROJECT_WORKSPACES_OFFERED;
        for project in self.listed_projects() {
            for (name, path) in project.workspaces {
                if offered.len() < limit && !offered.iter().any(|(seen, _)| *seen == path) {
                    offered.push((path, format!("{} \u{b7} {name}", project.name)));
                }
            }
        }
        offered
            .into_iter()
            .map(|(path, name)| serde_json::json!({ "path": path, "name": name }))
            .collect()
    }

    /// The sidebar's projects for a phone or a headless client.
    pub(crate) fn phone_projects(&self) -> Vec<serde_json::Value> {
        self.listed_projects()
            .into_iter()
            .map(|project| {
                let workspaces: Vec<serde_json::Value> = project
                    .workspaces
                    .into_iter()
                    .map(|(name, path)| serde_json::json!({ "path": path, "name": name }))
                    .collect();
                serde_json::json!({
                    "name": project.name,
                    "root": project.root,
                    "workspaces": workspaces,
                })
            })
            .collect()
    }

    pub(crate) fn remote_results(&self) -> Vec<RemoteResult> {
        self.app
            .settings_ui
            .mobile
            .remote_results
            .iter()
            .cloned()
            .collect()
    }

    fn record_remote(
        &mut self,
        request: &str,
        status: &'static str,
        session: &str,
        (code, message): (&'static str, String),
    ) {
        let results = &mut self.app.settings_ui.mobile.remote_results;
        results.retain(|result| result.request != request);
        results.push_back(RemoteResult {
            request: request.to_owned(),
            status,
            code,
            session: session.to_owned(),
            message,
        });
        while results.len() > RESULTS_KEPT {
            results.pop_front();
        }
    }

    fn refuse_remote(
        &mut self,
        request: &str,
        session: &str,
        (code, reason): (&'static str, String),
    ) {
        self.status = StatusMessage::error(lumen_i18n::tr_args(
            "phone.refused",
            &[("reason", lumen_i18n::Arg::Str(&reason))],
        ));
        self.record_remote(request, "refused", session, (code, reason));
    }

    /// A queued phone prompt fell off the end of a full queue.
    pub(crate) fn refuse_dropped_remote(&mut self, request: &str) {
        let reason = lumen_i18n::tr("phone.queue_full");
        self.refuse_remote(request, "", ("queue_full", reason));
    }

    /// Put a phone's prompt in line behind the running turn.
    pub(crate) fn queue_remote_prompt(
        &mut self,
        request: String,
        text: String,
        session: String,
        workspace: String,
    ) {
        if self.chat.turn.queue.len() >= MAX_PENDING_PROMPTS {
            let reason = lumen_i18n::tr("phone.queue_full");
            self.refuse_remote(&request, &session, ("queue_full", reason));
        } else {
            self.record_remote(&request, "queued", &session, ("", String::new()));
            self.status = StatusMessage::info(lumen_i18n::tr("phone.queued"));
            self.chat.turn.queue.push_back(PendingPrompt {
                text,
                workspace: Some(workspace).filter(|path| !path.is_empty()),
                session: Some(session).filter(|id| !id.is_empty()),
                remote: Some(request),
                notes: Vec::new(),
                held: false,
                terminal: None,
                model: None,
            });
        }
        self.save();
    }

    /// Start the turn of a queued phone prompt and publish the outcome.
    pub(crate) fn run_remote_prompt(&mut self, request: &str, prompt: &PendingPrompt) {
        match self.start_remote_turn(prompt) {
            Ok(session) => self.record_remote(request, "sent", &session, ("", String::new())),
            Err(refusal) => {
                let session = prompt.session.clone().unwrap_or_default();
                self.refuse_remote(request, &session, refusal);
            }
        }
        self.save();
    }

    /// The session id the turn started in, or why it did not.
    fn start_remote_turn(
        &mut self,
        prompt: &PendingPrompt,
    ) -> Result<String, (&'static str, String)> {
        let gone = || {
            (
                "session_gone",
                lumen_i18n::tr("state.msg.that_session_no_longer_exists"),
            )
        };
        let existing = match &prompt.session {
            Some(id) => Some(
                self.chats
                    .sessions
                    .iter()
                    .position(|session| &session.id == id)
                    .ok_or_else(gone)?,
            ),
            None => None,
        };
        let folder = match &prompt.session {
            Some(id) => self.session_home(id).map(PathBuf::from),
            None => prompt.workspace.as_ref().map(PathBuf::from),
        }
        .unwrap_or_else(|| self.ws.cwd.clone());
        let folder = lumen_common::paths::canonicalize(&folder)
            .ok()
            .filter(|path| path.is_dir())
            .ok_or_else(|| {
                let reason = lumen_i18n::tr_args(
                    "state.msg.queued_prompt_not_sent_workspace_not_found_workspace",
                    &[(
                        "workspace",
                        lumen_i18n::Arg::Str(&folder.display().to_string()),
                    )],
                );
                ("workspace", reason)
            })?;
        // Checked here: the turn start reports these in the session the desktop shows.
        if !self.has_connection() {
            return Err((
                "sign_in",
                lumen_i18n::tr("sidebar_home.connect.send_blocked"),
            ));
        }
        if self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .is_none_or(|spec| !spec.available)
        {
            return Err(("no_model", lumen_i18n::tr("phone.no_model")));
        }
        let index = existing.unwrap_or_else(|| self.new_background_session());
        let id = self
            .chats
            .sessions
            .get(index)
            .map(|session| session.id.clone())
            .ok_or_else(gone)?;
        self.hydrate_session(&id);
        if self.start_remote_chat(index, prompt.text.trim().to_owned(), folder) {
            Ok(id)
        } else {
            Err(("not_started", lumen_i18n::tr("phone.not_started")))
        }
    }
}
