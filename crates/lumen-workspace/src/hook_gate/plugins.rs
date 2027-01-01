//! Plugins as policy: a format-2 plugin that declares `on_pre_tool_use` is asked before a tool
//! call runs. It is asked after the workspace's own gates and can only add a refusal: its answer
//! is "refuse" or "pass", and nothing it says allows or changes a call.
//!
//! A plugin that is not there to answer refuses the call, whatever the reason. `onError: pass`
//! lets a call go on in one case only: see [`PluginGate::bad_answer`].
//!
//! The consent record says that the user let a plugin judge calls. Turning the plugin off or withdrawing the consent ends that. While the record itself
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
use crate::plugins::Allowed;
use crate::plugins::discover::{folder_at, plugin_at};
use crate::plugins::v2::consent;
use crate::plugins::v2::contrib::OnError;
use crate::plugins::v2::fault::Fault;
use crate::plugins::v2::rpc::MAX_LINE_BYTES;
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
    /// What the user allowed.
    record: consent::Record,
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
        let asked = match usable(&name, record, found, &skipped) {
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
            record: record.clone(),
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

/// The plugin `name` as the user allowed it in `record`, or why it cannot be asked.
fn usable(
    name: &str,
    record: &consent::Record,
    found: Vec<Plugin>,
    skipped: &[(String, String)],
) -> Result<Plugin, (Cause, String)> {
    if let Some((_, reason)) = skipped.first() {
        return Err((Cause::Unreadable, format!("it cannot be read ({reason})")));
    }
    let Some(plugin) = found.into_iter().next() else {
        return Err((Cause::Missing, "its folder is gone".to_owned()));
    };
    // Trust alone does not do: a manifest that asks for nothing needs none.
    let judges = plugin.v2.as_ref().and_then(|v2| v2.manifest.judges_calls());
    if plugin.trusted
        && plugin.enabled
        && plugin.manifest_hash == record.content_hash
        && judges == record.judge.as_ref().map(|judge| judge.on_error)
    {
        Ok(plugin)
    } else {
        Err((Cause::Changed, changed(CHANGED, name)))
    }
}

const CHANGED: &str = "it changed since you allowed it";

/// What to do about files that are not what the user allowed. A plugin that is not listed in the
/// folder of the turn has a longer name and is reviewed elsewhere.
fn changed(why: &str, name: &str) -> String {
    if name.contains(':') {
        why.to_owned()
    } else {
        format!("{why}; review it with `/plugins trust {name}`")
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
    /// The time it has for a whole call.
    pub(crate) fn limit(&self) -> Duration {
        self.limit
    }

    /// The folder that holds what the plugin does.
    pub(crate) fn files(&self) -> Option<&Path> {
        self.files.as_deref()
    }

    /// What the plugin says until `until`. `first`: no other question of the call came before, so
    /// this one has the whole time. Every text that comes from the plugin is cleaned and cut here,
    /// those of errors too.
    fn ask(
        &self,
        payload: &Value,
        until: Instant,
        first: bool,
        cancel: &AtomicBool,
    ) -> Result<Answer, (Cause, String)> {
        let lazy = match &self.asked {
            Asked::Unusable(cause, why) => return Err((*cause, why.clone())),
            Asked::Plugin(lazy) => lazy,
        };
        if let Some(why) = self.late.get() {
            return Err((Cause::Late, why.clone()));
        }
        // What surrounds the payload in the message is short.
        if payload.to_string().len() + 1024 > MAX_LINE_BYTES {
            let why = "the call is too large to be judged; split it into smaller calls";
            return Err((Cause::TooLarge, why.to_owned()));
        }
        let split = || {
            let why = format!(
                "it could not judge every file of this call in {} s; split the call into smaller \
                 ones",
                self.limit.as_secs()
            );
            (Cause::Split, why)
        };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() && !first {
            return Err(split());
        }
        let time = (left, first);
        let said = lazy
            .runtime()
            .ask_hook(&self.key.id, PRE_TOOL_EVENT, payload, time, cancel);
        let none = match said {
            Ok(answered) => {
                return match answered.value.and_then(|value| answer(&value)) {
                    Ok(Answer::Refuse(reason)) => {
                        Ok(Answer::Refuse(match clean(&reason).as_str() {
                            "" => "no reason given".to_owned(),
                            text => text.to_owned(),
                        }))
                    }
                    Ok(pass) => Ok(pass),
                    Err(why) if answered.host_failed => {
                        let why = clean(&why);
                        let why = format!("{why}, after Lumen had refused or failed a host call");
                        Err((Cause::HostCall, why))
                    }
                    Err(why) => Err(self.bad_answer(&lazy.plugin, clean(&why))),
                };
            }
            Err(none) => none,
        };
        let why = clean(&none.why);
        Err(match none.fault {
            Fault::Changed => (Cause::Changed, changed(&why, &self.name)),
            Fault::Copy => (Cause::Copy, why),
            Fault::Ended => (Cause::Ended, format!("a signal ended it: {why}")),
            Fault::NoProgram => {
                let why = format!("its program or what runs it is not there: {why}");
                (Cause::NoProgram, why)
            }
            Fault::Exited => (Cause::Ended, format!("its process ended: {why}")),
            Fault::TooLarge => {
                let why = format!("{why}; split the call into smaller ones");
                (Cause::TooLarge, why)
            }
            Fault::Garbled => (Cause::Garbled, why),
            Fault::Unknown => (Cause::Unclear, why),
            Fault::Late if !first => split(),
            // It did not have all of its time.
            Fault::Late if Instant::now() < until => (Cause::Late, why),
            Fault::Late => {
                let why = format!(
                    "{why} (it had {} s and is not asked again in this turn)",
                    self.limit.as_secs()
                );
                // Stopping the turn is no fault of the plugin.
                if cancel.load(Ordering::SeqCst) {
                    (Cause::Late, why)
                } else {
                    (Cause::Late, self.late.get_or_init(|| why).clone())
                }
            }
        })
    }

    /// The plugin answered in time with something that is no answer: the only thing `onError`
    /// decides about, while the plugin and what the user allowed are what they were when the turn
    /// began.
    fn bad_answer(&self, plugin: &Plugin, why: String) -> (Cause, String) {
        let unchanged = consent::load(&self.data_dir)
            .is_ok_and(|records| records.get(&self.key) == Some(&self.record))
            && crate::plugins::is_enabled(&self.data_dir, &self.key)
            && Allowed::of(plugin).stands();
        if unchanged {
            (Cause::BadAnswer, why)
        } else {
            let why = format!("{why}, and {CHANGED}");
            (Cause::Changed, changed(&why, &self.name))
        }
    }

    /// Why the plugin keeps `call`, which runs in `dir`, from running; `None` lets it go on. It is
    /// shown the call once with each of `views` as its arguments, all within its limit.
    pub(crate) fn refuses(
        &self,
        call: GateCall<'_>,
        dir: &Path,
        views: &[Value],
        cancel: &AtomicBool,
    ) -> Option<String> {
        let until = Instant::now() + self.limit;
        views.iter().enumerate().find_map(|(index, arguments)| {
            let payload = super::run::pre_tool_payload(GateCall { arguments, ..call }, dir);
            let answer = self.ask(&payload, until, index == 0, cancel);
            if cancel.load(Ordering::SeqCst) {
                return Some("stopped while a hook was running".to_owned());
            }
            self.decide(answer)
        })
    }

    fn decide(&self, answer: Result<Answer, (Cause, String)>) -> Option<String> {
        let name = &self.name;
        let (cause, reason) = match answer {
            Ok(Answer::Pass) => return None,
            Ok(Answer::Refuse(reason)) => {
                return Some(format!(
                    "denied by hook `{PRE_TOOL_EVENT}` of plugin `{name}`: {reason}"
                ));
            }
            Err(none) => none,
        };
        let deny = self.on_error == OnError::Deny;
        let refusal = (deny || cause.refuses()).then(|| {
            let rule = if deny {
                "Its manifest says to refuse the call then (\"onError\": \"deny\")"
            } else {
                "An agent can bring this about, so the call is refused"
            };
            let ways_out = consent::ways_out(Some(name));
            format!(
                "hook `{PRE_TOOL_EVENT}` of plugin `{name}` gave no answer: {reason}. {rule}. \
                 {ways_out}"
            )
        });
        // A plugin that denies is known for it. One that was tampered with is always reported.
        if !deny || cause == Cause::Copy {
            let plugin = name.clone();
            let reason = if cause.refuses() {
                format!("{reason}. {}", consent::ways_out(Some(name)))
            } else {
                reason
            };
            note(
                &self.data_dir,
                Unanswered {
                    plugin,
                    cause,
                    reason,
                },
            );
        }
        refusal
    }

    #[cfg(all(test, unix))]
    pub(super) fn limited(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }
}
