//! `@` mentions in a remote chat rank the host's files, not this computer's.

use serde_json::{Value, json};

use crate::State;

/// The newest host search: what was asked and, once answered, the paths.
#[derive(Debug, Default)]
pub(super) struct RemoteMention {
    session: String,
    query: String,
    paths: Option<Vec<String>>,
}

impl State {
    /// Host paths for `query` in the active remote chat, `None` while unanswered.
    pub(crate) fn remote_mention_paths(&self, query: &str) -> Option<&[String]> {
        let session = &self.active_session()?.id;
        let mention = &self.app.settings_ui.remote.mention;
        (mention.session == *session && mention.query == query)
            .then_some(mention.paths.as_deref())
            .flatten()
    }

    /// Ask the host once for each new `@token`. True when a search started.
    pub(super) fn poll_remote_mentions(&mut self) -> bool {
        let Some(chat) = self.active_remote_chat().cloned() else {
            return false;
        };
        let Some((_, _, query)) = self.mention_token() else {
            return false;
        };
        let Some(session) = self.active_session().map(|session| session.id.clone()) else {
            return false;
        };
        let mention = &self.app.settings_ui.remote.mention;
        if mention.session == session && mention.query == query || !self.can_spawn_task() {
            return false;
        }
        let Some(connect) = self
            .remote_host_index(&chat.host)
            .and_then(|index| self.remote_connect_for(index))
        else {
            return false;
        };
        self.app.settings_ui.remote.mention = RemoteMention {
            session: session.clone(),
            query: query.clone(),
            paths: None,
        };
        let asked = query.clone();
        self.spawn_task(
            "ssh",
            move || {
                let mut link = connect.open(Some(&chat.workspace))?;
                let reply = link.call("search_files", json!({"query": asked}))?;
                Ok::<_, String>(
                    reply
                        .get("paths")
                        .and_then(Value::as_array)
                        .map(|paths| {
                            paths
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default(),
                )
            },
            move |state, result| {
                let mention = &mut state.app.settings_ui.remote.mention;
                if mention.session == session && mention.query == query {
                    mention.paths = Some(result.unwrap_or_default());
                    state.mark_dirty();
                }
            },
        );
        true
    }
}
