//! Plugins as policy: a format-2 plugin that declares `on_pre_tool_use` is asked before a tool
//! call runs. It is asked after the workspace's own gates and can only add a refusal: its answer
//! is "refuse" or "pass", and nothing it says allows or changes a call.
//!
//! The consent record says that the user let a plugin judge calls. While it does, a plugin that
//! changed, disappeared or cannot be read counts as one that gives no answer, so its `onError`
//! decides. Turning the plugin off or withdrawing the consent ends that. While the record itself
//! cannot be read, every call is refused.
//!
//! The plugin runs as a copy of its own, made of the files the user allowed, in the same sandbox
//! and with the same grants as in the app, from the first call of a turn to the end of it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::notices::{Cause, Unanswered, clean, note};
use super::parse::TOOL_HOOK_TIMEOUT;
use super::{GateCall, PRE_TOOL_EVENT, checkout::main_checkout};
use crate::plugins::discover::{folder_at, plugin_at};
use crate::plugins::v2::consent;
use crate::plugins::v2::contrib::OnError;
use crate::plugins::v2::runtime::PluginRuntime;
use crate::plugins::v2::standalone;
use crate::plugins::{Origin, Plugin, PluginKey};

/// One plugin that judges the calls of a turn.
#[derive(Debug)]
pub(crate) struct PluginGate {
    /// The folders of the turn whose calls it judges; `None` for every call.
    pub(crate) folders: Option<Vec<PathBuf>>,
    key: PluginKey,
    /// How the user names it in a command.
    name: String,
    on_error: OnError,
    limit: Duration,
    data_dir: PathBuf,
    /// Where its files are, or would be.
    files: Option<PathBuf>,
    asked: Asked,
    /// Set once it let the time pass: it is not asked again in this turn.
    late: OnceLock<String>,
}

#[derive(Debug)]
enum Asked {
    Plugin(Box<Lazy>),
    /// Why the plugin the user allowed cannot be asked.
    Unusable(Cause, String),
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
///
/// # Errors
/// The record of the plugins that may judge cannot be read: no call may run.
pub(crate) fn load(data_dir: &Path, roots: &[PathBuf]) -> Result<Vec<PluginGate>, String> {
    if lumen_common::safe_mode::active() {
        return Ok(Vec::new());
    }
    let records = consent::load(data_dir).map_err(|damaged| damaged.to_string())?;
    let mut gates = Vec::new();
    for (key, record) in &records {
        let Some(judge) = &record.judge else { continue };
        if !crate::plugins::is_enabled(data_dir, key) {
            continue;
        }
        let (folders, repo) = match &key.origin {
            Origin::Repo(_) => match folders_of(key, roots) {
                Some((folders, repo)) => (Some(folders), repo),
                None => continue,
            },
            _ => (None, PathBuf::new()),
        };
        let shared = records
            .keys()
            .any(|other| other.id == key.id && other != key)
            || (folders.is_none()
                && roots.iter().any(|root| {
                    lumen_core::paths::workspace_file(root, "plugins")
                        .join(&key.id)
                        .exists()
                }));
        let here = folders.is_none() || roots.first().is_some_and(|root| key.is_of(root));
        let name = if here && !shared {
            key.id.clone()
        } else {
            key.to_string()
        };
        let (found, skipped) = plugin_at(key, &repo, data_dir);
        let workspace = folders.as_deref().unwrap_or(roots).first().cloned();
        let asked = match usable(&name, found, &skipped) {
            Ok(plugin) => Asked::Plugin(Box::new(Lazy {
                plugin,
                data_dir: data_dir.to_path_buf(),
                workspace,
                runtime: OnceLock::new(),
            })),
            Err((cause, why)) => Asked::Unusable(cause, why),
        };
        gates.push(PluginGate {
            folders,
            files: folder_at(key, &repo, data_dir),
            key: key.clone(),
            name,
            on_error: judge.on_error,
            limit: TOOL_HOOK_TIMEOUT,
            data_dir: data_dir.to_path_buf(),
            asked,
            late: OnceLock::new(),
        });
    }
    Ok(gates)
}

/// The folders of the turn that a repository's plugin was allowed for, and the repository; `None`
/// when it is none of them. A linked worktree keeps the plugins of its repository.
fn folders_of(key: &PluginKey, roots: &[PathBuf]) -> Option<(Vec<PathBuf>, PathBuf)> {
    let mut repo = None;
    let mut folders = Vec::new();
    for root in roots {
        let own = key.is_of(root).then(|| root.clone());
        let Some(of) = own.or_else(|| main_checkout(root).filter(|main| key.is_of(main))) else {
            continue;
        };
        repo.get_or_insert(of);
        folders.push(root.clone());
    }
    Some((folders, repo?))
}

/// The plugin `name` as the user allowed it, or why it cannot be asked.
fn usable(
    name: &str,
    found: Vec<Plugin>,
    skipped: &[(String, String)],
) -> Result<Plugin, (Cause, String)> {
    let lift = format!("`/plugins untrust {name}` ends its say");
    if let Some((_, reason)) = skipped.first() {
        let why = format!("it cannot be read ({reason}); {lift}");
        return Err((Cause::Unreadable, why));
    }
    let Some(plugin) = found.into_iter().next() else {
        return Err((Cause::Missing, format!("its folder is gone; {lift}")));
    };
    if plugin.trusted {
        Ok(plugin)
    } else {
        Err((
            Cause::Changed,
            changed("it changed since you allowed it", name),
        ))
    }
}

/// What to do about files that are not what the user allowed. A plugin that is not listed in the
/// folder of the turn has a longer name and is reviewed elsewhere.
fn changed(why: &str, name: &str) -> String {
    let lift = format!("`/plugins untrust {name}` ends its say");
    if name.contains(':') {
        format!("{why}; {lift}")
    } else {
        format!("{why}; review it with `/plugins trust {name}`, or {lift}")
    }
}

enum Answer {
    Pass,
    Refuse(String),
}

fn answer(value: &Value) -> Result<Answer, String> {
    match value.get("decision").and_then(Value::as_str) {
        Some("pass") => Ok(Answer::Pass),
        Some("refuse") => Ok(Answer::Refuse(
            value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        )),
        _ => Err("its answer is neither \"refuse\" nor \"pass\"".to_owned()),
    }
}

impl PluginGate {
    pub(crate) fn limit(&self) -> Duration {
        self.limit
    }

    /// The folder that holds what the plugin does.
    pub(crate) fn files(&self) -> Option<&Path> {
        self.files.as_deref()
    }

    /// What the plugin says until `until`. Every text that comes from it is cleaned and cut here,
    /// those of errors too.
    fn ask(
        &self,
        payload: &Value,
        until: Instant,
        cancel: &AtomicBool,
    ) -> Result<Answer, (Cause, String)> {
        let lazy = match &self.asked {
            Asked::Unusable(cause, why) => return Err((*cause, why.clone())),
            Asked::Plugin(lazy) => lazy,
        };
        if let Some(why) = self.late.get() {
            return Err((Cause::Late, why.clone()));
        }
        let left = until.saturating_duration_since(Instant::now());
        let said = lazy
            .runtime()
            .ask_hook(&self.key.id, PRE_TOOL_EVENT, payload, left, cancel);
        match said {
            Ok(value) => match answer(&value) {
                Ok(Answer::Refuse(reason)) => Ok(Answer::Refuse(match clean(&reason).as_str() {
                    "" => "no reason given".to_owned(),
                    text => text.to_owned(),
                })),
                Ok(pass) => Ok(pass),
                Err(why) => Err((Cause::Failed, why)),
            },
            Err(none) if none.late => {
                let why = format!(
                    "{} (it had {} s and is not asked again in this turn)",
                    clean(&none.why),
                    self.limit.as_secs()
                );
                Err((Cause::Late, self.late.get_or_init(|| why).clone()))
            }
            Err(none) if none.changed => {
                Err((Cause::Changed, changed(&clean(&none.why), &self.name)))
            }
            Err(none) => Err((Cause::Failed, clean(&none.why))),
        }
    }

    /// Why the plugin keeps `call`, which runs in `dir`, from running; `None` lets it go on. It has
    /// until `until` to say so.
    pub(crate) fn refuses(
        &self,
        call: GateCall<'_>,
        dir: &Path,
        until: Instant,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let payload = super::run::pre_tool_payload(call, dir);
        let answer = self.ask(&payload, until, cancel);
        if cancel.load(Ordering::SeqCst) {
            return Some("stopped while a hook was running".to_owned());
        }
        let name = &self.name;
        match (answer, self.on_error) {
            (Ok(Answer::Pass), _) => None,
            (Ok(Answer::Refuse(reason)), _) => Some(format!(
                "denied by hook `{PRE_TOOL_EVENT}` of plugin `{name}`: {reason}"
            )),
            (Err((_, why)), OnError::Deny) => Some(format!(
                "hook `{PRE_TOOL_EVENT}` of plugin `{name}` gave no answer: {why}. Its manifest \
                 says to refuse the call then (\"onError\": \"deny\")"
            )),
            (Err((cause, reason)), OnError::Pass) => {
                let plugin = name.clone();
                note(
                    &self.data_dir,
                    Unanswered {
                        plugin,
                        cause,
                        reason,
                    },
                );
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
