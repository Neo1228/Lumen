//! Plugins as policy: a format-2 plugin that declares `on_pre_tool_use` is asked before a tool
//! call runs. It is asked after the workspace's own gates and can only add a refusal: its answer
//! is "refuse" or "pass", and nothing it says allows or changes a call.
//!
//! The consent record says that the user let a plugin judge calls. While it does, a plugin that
//! changed, disappeared or cannot be read counts as one that gives no answer, so its `onError`
//! decides. Turning the plugin off or withdrawing the consent ends that.
//!
//! The plugin runs as a copy of its own, in the same sandbox and with the same grants as in the
//! app, from the first call of a turn to the end of it.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde_json::Value;

use super::parse::TOOL_HOOK_TIMEOUT;
use super::{GateCall, PRE_TOOL_EVENT, checkout::main_checkout};
use crate::plugins::Plugin;
use crate::plugins::discover::{plugins_of_data_dir, plugins_of_repo};
use crate::plugins::v2::consent::{self, Judge};
use crate::plugins::v2::contrib::OnError;
use crate::plugins::v2::runtime::PluginRuntime;
use crate::plugins::v2::standalone;

/// Longest reason of a plugin that is shown, in characters.
const MAX_REASON_CHARS: usize = 1_000;
/// Notes kept until someone reads them.
const MAX_NOTES: usize = 16;

/// A plugin that gave no usable answer, whose `onError` let the call go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unanswered {
    pub plugin: String,
    pub reason: String,
}

static NOTES: Mutex<VecDeque<Unanswered>> = Mutex::new(VecDeque::new());

/// Take what was noted since the last call, oldest first.
#[must_use]
pub fn take_unanswered() -> Vec<Unanswered> {
    let mut notes = NOTES.lock().unwrap_or_else(PoisonError::into_inner);
    notes.drain(..).collect()
}

fn note(unanswered: Unanswered) {
    {
        let mut notes = NOTES.lock().unwrap_or_else(PoisonError::into_inner);
        if notes.back() == Some(&unanswered) {
            return;
        }
        if notes.len() >= MAX_NOTES {
            notes.pop_front();
        }
        notes.push_back(unanswered);
    }
    lumen_core::jobs::notify_completion();
}

/// One plugin that judges the calls of a turn.
#[derive(Debug)]
pub(crate) struct PluginGate {
    /// The folder whose calls it judges; `None` for every call.
    pub(crate) folder: Option<PathBuf>,
    id: String,
    on_error: OnError,
    limit: Duration,
    asked: Asked,
}

#[derive(Debug)]
enum Asked {
    Plugin(Box<Lazy>),
    /// Why the plugin the user allowed cannot be asked.
    Unusable(String),
}

/// A plugin whose process starts with the first question.
#[derive(Debug)]
struct Lazy {
    plugin: Plugin,
    data_dir: PathBuf,
    workspace: Option<PathBuf>,
    runtime: OnceLock<PluginRuntime>,
}

impl Lazy {
    fn runtime(&self) -> &PluginRuntime {
        self.runtime.get_or_init(|| {
            standalone::runtime(
                &self.data_dir,
                std::slice::from_ref(&self.plugin),
                self.workspace.as_deref(),
            )
        })
    }
}

/// The plugins that judge the calls of a turn working in `roots`.
pub(crate) fn load(data_dir: &Path, roots: &[PathBuf]) -> Vec<PluginGate> {
    if lumen_common::safe_mode::active() {
        return Vec::new();
    }
    let mut gates = Vec::new();
    for (id, record) in consent::load(data_dir) {
        let Some(judge) = record.judge else { continue };
        if !crate::plugins::is_enabled(data_dir, &id) {
            continue;
        }
        let Some(folder) = folder_of(&judge, roots) else {
            continue;
        };
        let (found, skipped) = match &judge.repo {
            Some(repo) => plugins_of_repo(repo, data_dir),
            None => plugins_of_data_dir(data_dir),
        };
        let asked = usable(&id, found, &skipped).map_or_else(Asked::Unusable, |plugin| {
            Asked::Plugin(Box::new(Lazy {
                plugin,
                data_dir: data_dir.to_path_buf(),
                workspace: folder.clone().or_else(|| roots.first().cloned()),
                runtime: OnceLock::new(),
            }))
        });
        gates.push(PluginGate {
            folder,
            id,
            on_error: judge.on_error,
            limit: TOOL_HOOK_TIMEOUT,
            asked,
        });
    }
    gates
}

/// The folder of the turn the plugin was allowed for: outer `None` when it is none of them, inner
/// `None` for a plugin of the data folder. A linked worktree keeps the plugins of its repository.
#[expect(
    clippy::option_option,
    reason = "not here, everywhere and one folder are three answers"
)]
fn folder_of(judge: &Judge, roots: &[PathBuf]) -> Option<Option<PathBuf>> {
    let Some(repo) = &judge.repo else {
        return Some(None);
    };
    roots
        .iter()
        .find(|root| *root == repo || main_checkout(root).as_ref() == Some(repo))
        .map(|root| Some(root.clone()))
}

/// The plugin `id` as the user allowed it, or why it cannot be asked.
fn usable(id: &str, found: Vec<Plugin>, skipped: &[(String, String)]) -> Result<Plugin, String> {
    let lift = format!("`/plugins untrust {id}` ends its say");
    if let Some((_, reason)) = skipped.iter().find(|(skipped, _)| skipped == id) {
        return Err(format!("it cannot be read ({reason}); {lift}"));
    }
    let Some(plugin) = found.into_iter().find(|plugin| plugin.id == id) else {
        return Err(format!("its folder is gone; {lift}"));
    };
    if plugin.trusted {
        Ok(plugin)
    } else {
        Err(format!(
            "it changed since you allowed it; review it with `/plugins trust {id}`, or {lift}"
        ))
    }
}

enum Answer {
    Pass,
    Refuse(String),
}

fn answer(value: &Value) -> Result<Answer, String> {
    let reason = || {
        let text: String = value
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_REASON_CHARS)
            .collect();
        match text.trim() {
            "" => "no reason given".to_owned(),
            text => text.to_owned(),
        }
    };
    match value.get("decision").and_then(Value::as_str) {
        Some("pass") => Ok(Answer::Pass),
        Some("refuse") => Ok(Answer::Refuse(reason())),
        _ => Err("its answer is neither \"refuse\" nor \"pass\"".to_owned()),
    }
}

impl PluginGate {
    pub(crate) fn limit(&self) -> Duration {
        self.limit
    }

    fn ask(&self, payload: &Value, cancel: &AtomicBool) -> Result<Answer, String> {
        match &self.asked {
            Asked::Unusable(why) => Err(why.clone()),
            Asked::Plugin(lazy) => lazy
                .runtime()
                .ask_hook(&self.id, PRE_TOOL_EVENT, payload, self.limit, cancel)
                .and_then(|value| answer(&value)),
        }
    }

    /// Why the plugin keeps `call`, which runs in `dir`, from running; `None` lets it go on.
    pub(crate) fn refuses(
        &self,
        call: GateCall<'_>,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let payload = super::run::pre_tool_payload(call, dir);
        let answer = self.ask(&payload, cancel);
        if cancel.load(Ordering::SeqCst) {
            return Some("stopped while a hook was running".to_owned());
        }
        let id = &self.id;
        match (answer, self.on_error) {
            (Ok(Answer::Pass), _) => None,
            (Ok(Answer::Refuse(reason)), _) => Some(format!(
                "denied by hook `{PRE_TOOL_EVENT}` of plugin `{id}`: {reason}"
            )),
            (Err(why), OnError::Deny) => Some(format!(
                "hook `{PRE_TOOL_EVENT}` of plugin `{id}` gave no answer: {why}. Its manifest \
                 says to refuse the call then (\"onError\": \"deny\")"
            )),
            (Err(reason), OnError::Pass) => {
                note(Unanswered {
                    plugin: id.clone(),
                    reason,
                });
                None
            }
        }
    }

    #[cfg(all(test, unix))]
    pub(super) fn limited(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }
}
