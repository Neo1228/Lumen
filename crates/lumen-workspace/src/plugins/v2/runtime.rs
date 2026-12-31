//! Supervision of running `command` plugins. [`PluginRuntime::sync`] reconciles the processes with
//! the plugins that are enabled and consented; a plugin starts on first use (a command, an event, a
//! hook) or at once when it keeps live UI; a crash restarts it at most three times a minute.

use super::bridge::SharedBridge;
use super::caps::{Capability, fingerprint};
use super::host::{AppBridge, HostContext, HostParts, NetClient, NoNet};
use super::live::LiveUi;
use super::process::{NotStarted, PluginProcess, REQUEST_TIMEOUT, SpawnSpec};

use super::profile::Profile;
use super::registry::{PluginV2, active};
use crate::plugins::Plugin;
use crate::plugins::content::{Allowed, Copy};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
type SpecHook = Box<dyn Fn(SpawnSpec) -> SpawnSpec>;

#[cfg(test)]
thread_local! {
    /// Lets a test replace the program a plugin starts (the test binary acting as a fake plugin).
    pub(crate) static TEST_SPEC: std::cell::RefCell<Option<SpecHook>> = std::cell::RefCell::new(None);
}

const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    /// Registered, not started yet.
    Idle,
    Running,
    /// Crashed too often or failed to start; stays down until the plugin is reloaded.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeStatus {
    pub id: String,
    pub state: RunState,
    pub restarts: usize,
    pub last_error: Option<String>,
}

struct Slot {
    key: String,
    data_dir: PathBuf,
    plugin: PluginV2,
    ctx: Arc<HostContext>,
    process: Option<Arc<PluginProcess>>,
    /// A plugin that judges tool calls runs from a checked copy of what the user allowed.
    judged: Option<Allowed>,
    /// Dropped after the process that runs from it.
    copy: Option<Copy>,
    /// Why the last start failed.
    fault: Fault,
    /// Someone ended the process or changed its files while it ran. From then on a plugin that
    /// starts no more is not down by its own fault.
    tampered: bool,
    starts: VecDeque<Instant>,
    state: RunState,
    last_error: Option<String>,
    total_restarts: usize,
}

/// Whose fault it is that a question got no answer. An agent can bring about all but the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The plugin's own: it cannot start, crashes or answers with an error.
    Own,
    /// It let the time pass.
    Late,
    /// The files are not what the user allowed, or cannot be checked.
    Changed,
    /// The copy it ran from was changed.
    Copy,
    /// Another process ended it.
    Ended,
}

/// Why a question got no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoAnswer {
    pub(crate) why: String,
    pub(crate) fault: Fault,
}

impl NoAnswer {
    fn own(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            fault: Fault::Own,
        }
    }
}

pub struct PluginRuntime {
    data_dir: PathBuf,
    bridge: Arc<dyn AppBridge>,
    net: Arc<dyn NetClient>,
    slots: Mutex<BTreeMap<String, Slot>>,
    lives: Mutex<BTreeMap<String, Arc<LiveUi>>>,
}

impl std::fmt::Debug for PluginRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRuntime")
            .field("data_dir", &self.data_dir)
            .finish_non_exhaustive()
    }
}

fn sync_key(content_hash: &str, granted: &[Capability], workspace: Option<&Path>) -> String {
    format!(
        "{content_hash}|{}|{}",
        fingerprint(granted),
        workspace
            .map(|path| path.display().to_string())
            .unwrap_or_default()
    )
}

impl PluginRuntime {
    pub fn new(data_dir: &Path, bridge: Arc<dyn AppBridge>, net: Arc<dyn NetClient>) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            bridge,
            net,
            slots: Mutex::default(),
            lives: Mutex::default(),
        }
    }

    /// A runtime with a private bridge and no network (tests, headless).
    pub fn detached(data_dir: &Path) -> Self {
        Self::new(data_dir, Arc::new(SharedBridge::new()), Arc::new(NoNet))
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Slot>> {
        self.slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The live UI of one plugin (status overrides, rendered trees), created on demand.
    pub fn live(&self, id: &str) -> Arc<LiveUi> {
        Arc::clone(
            self.lives
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .entry(id.to_owned())
                .or_default(),
        )
    }

    /// Reconcile with the current plugin list. Stops plugins that were removed, disabled, lost
    /// consent or changed; registers new ones; starts those that keep live UI.
    pub fn sync(&self, plugins: &[Plugin], workspace: Option<&Path>) {
        let live: Vec<String> = self.register(plugins, workspace);
        let mut slots = self.slots();
        for id in live {
            if let Some(slot) = slots.get_mut(&id) {
                Self::ensure_running(slot);
            }
        }
    }

    /// [`Self::sync`] without starting anything; the new plugins that keep live UI.
    pub(crate) fn register(&self, plugins: &[Plugin], workspace: Option<&Path>) -> Vec<String> {
        let wanted: BTreeMap<String, (&Plugin, &PluginV2)> = plugins
            .iter()
            .filter(|plugin| plugin.enabled)
            .filter_map(|plugin| plugin.v2.as_deref().map(|v2| (plugin, v2)))
            .filter(|(_, v2)| v2.manifest.profile == Profile::Command && v2.consent.is_active())
            .map(|(plugin, v2)| (v2.id().to_owned(), (plugin, v2)))
            .collect();
        debug_assert!(active(plugins).len() >= wanted.len());
        let mut slots = self.slots();
        let stale: Vec<String> = slots
            .iter()
            .filter(|(id, slot)| {
                wanted.get(*id).is_none_or(|(plugin, v2)| {
                    slot.key != sync_key(&plugin.manifest_hash, &v2.granted(), workspace)
                })
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            if let Some(slot) = slots.remove(&id)
                && let Some(process) = &slot.process
            {
                process.stop();
            }
            self.live(&id).clear();
        }
        let mut eager = Vec::new();
        for (id, (plugin, v2)) in wanted {
            if slots.contains_key(&id) {
                continue;
            }
            let granted = v2.granted();
            let ctx = Arc::new(HostContext::new(HostParts {
                manifest: Arc::clone(&v2.manifest),
                plugin_dir: v2.dir.clone(),
                data_dir: self.data_dir.clone(),
                workspace: workspace.map(Path::to_path_buf),
                granted: granted.clone(),
                bridge: Arc::clone(&self.bridge),
                net: Arc::clone(&self.net),
                live: self.live(&id),
            }));
            let c = &v2.manifest.contributes;
            if !c.status_bar_items.is_empty()
                || !c.events.is_empty()
                || c.panels.iter().chain(&c.pages).any(|p| p.tree.is_none())
            {
                eager.push(id.clone());
            }
            slots.insert(
                id,
                Slot {
                    key: sync_key(&plugin.manifest_hash, &granted, workspace),
                    data_dir: self.data_dir.clone(),
                    plugin: v2.clone(),
                    ctx,
                    process: None,
                    judged: v2.manifest.judges_calls().map(|_| Allowed::of(plugin)),
                    copy: None,
                    fault: Fault::Own,
                    tampered: false,
                    starts: VecDeque::new(),
                    state: RunState::Idle,
                    last_error: None,
                    total_restarts: 0,
                },
            );
        }
        eager
    }

    /// `folder` is where the plugin runs from: its own folder or a copy of it.
    fn spawn_spec(plugin: &PluginV2, folder: &Path, data_dir: &Path) -> Result<SpawnSpec, String> {
        let main = plugin
            .manifest
            .main
            .as_ref()
            .ok_or("the plugin has no main")?;
        let dir = lumen_common::paths::canonicalize(folder)
            .map_err(|err| format!("plugin folder: {err}"))?;
        let program = if main.program.starts_with("./") {
            let path = lumen_common::paths::canonicalize(dir.join(&main.program))
                .map_err(|err| format!("{}: {err}", main.program))?;
            if !path.starts_with(&dir) {
                return Err("main.program points outside the plugin folder".into());
            }
            path
        } else {
            PathBuf::from(&main.program)
        };
        Ok(SpawnSpec {
            program,
            args: main.args.clone(),
            env: main.env.clone(),
            cwd: dir,
            data_dir: data_dir.to_path_buf(),
            init_timeout: super::process::INIT_TIMEOUT,
            // Unit tests re-run the test binary, which no sandbox plan covers.
            sandbox: if cfg!(test) {
                super::sandbox::SandboxMode::Off
            } else {
                super::sandbox::SandboxMode::Auto
            },
        })
    }

    fn ensure_running(slot: &mut Slot) -> bool {
        Self::ensure_running_unless(slot, super::process::INIT_TIMEOUT, &AtomicBool::new(false))
    }

    /// [`Self::ensure_running`] for a caller that waits at most `limit`, less when `cancel` is set.
    fn ensure_running_unless(slot: &mut Slot, limit: Duration, cancel: &AtomicBool) -> bool {
        if slot.process.as_ref().is_some_and(|p| p.is_alive()) {
            return true;
        }
        if slot.state == RunState::Failed {
            return false;
        }
        let now = Instant::now();
        while slot
            .starts
            .front()
            .is_some_and(|at| now.duration_since(*at) > RESTART_WINDOW)
        {
            slot.starts.pop_front();
        }
        if slot.starts.len() >= MAX_RESTARTS {
            slot.state = RunState::Failed;
            slot.fault = Self::own_or_ended(slot);
            slot.last_error = Some(format!(
                "stopped after {MAX_RESTARTS} starts in a minute; reload the plugin to try again"
            ));
            return false;
        }
        if let Some(gone) = slot.process.take() {
            slot.total_restarts += 1;
            slot.tampered |= slot.judged.is_some() && gone.ended_by_another();
        }
        if let Err(err) = Self::take_copy(slot) {
            slot.fault = Fault::Changed;
            slot.last_error = Some(err);
            return false;
        }
        slot.starts.push_back(now);
        let mut allowed_time = limit;
        let folder = slot.ctx.dir();
        let spec = Self::spawn_spec(&slot.plugin, &folder, &slot.data_dir);
        let started = spec.map_err(NotStarted::own).and_then(|spec| {
            #[cfg(test)]
            let spec = match TEST_SPEC
                .with(|hook| hook.borrow().as_ref().map(|apply| apply(spec.clone())))
            {
                Some(changed) => changed,
                None => spec,
            };
            let spec = SpawnSpec {
                init_timeout: spec.init_timeout.min(limit),
                ..spec
            };
            allowed_time = spec.init_timeout;
            PluginProcess::start_unless(&spec, Arc::clone(&slot.ctx), cancel)
        });
        match started {
            Ok(process) => {
                slot.process = Some(Arc::new(process));
                slot.state = RunState::Running;
                slot.last_error = None;
                true
            }
            Err(NotStarted { why: err, ended }) => {
                slot.tampered |= ended;
                slot.fault = if ended {
                    Fault::Ended
                } else if now.elapsed() >= allowed_time {
                    Fault::Late
                } else {
                    Self::own_or_ended(slot)
                };
                if slot.starts.len() >= MAX_RESTARTS {
                    slot.state = RunState::Failed;
                    slot.last_error = Some(format!(
                        "{err}; stopped after {MAX_RESTARTS} starts in a minute, reload the plugin to try again"
                    ));
                } else {
                    slot.last_error = Some(err);
                }
                false
            }
        }
    }

    /// Before every start of a plugin that judges tool calls: a new copy of the files the user
    /// allowed. Fails when they are not what is there now.
    fn take_copy(slot: &mut Slot) -> Result<(), String> {
        let Some(judged) = &slot.judged else {
            return Ok(());
        };
        // The old copy goes first: its process has ended.
        slot.copy = None;
        let copy = judged.copy(&slot.data_dir)?;
        let mut dir = slot
            .ctx
            .copy_dir
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *dir = Some(copy.dir().to_path_buf());
        drop(dir);
        slot.copy = Some(copy);
        Ok(())
    }

    /// Run a contributed command that has no declarative action.
    pub fn run_command(&self, id: &str, command: &str, args: &Value) -> Result<Value, String> {
        let mut slots = self.slots();
        let slot = slots
            .get_mut(id)
            .ok_or_else(|| format!("plugin \"{id}\" is not running or not enabled"))?;
        if !slot
            .plugin
            .manifest
            .contributes
            .commands
            .iter()
            .any(|known| known.id == command)
        {
            return Err(format!("\"{command}\" is not a command of plugin \"{id}\""));
        }
        if !Self::ensure_running(slot) {
            return Err(slot
                .last_error
                .clone()
                .unwrap_or_else(|| "the plugin could not be started".into()));
        }
        let process = slot.process.as_ref().ok_or("the plugin is not running")?;
        process
            .request(
                "commands/run",
                &json!({"command": command, "args": args}),
                REQUEST_TIMEOUT,
            )
            .map_err(|err| err.message)
    }

    /// Deliver a Lumen lifecycle hook (`on_turn_complete`, ...) to plugins that declare it.
    pub fn fire_hook(&self, event: &str, payload: &Value) {
        for slot in self.slots().values_mut() {
            if slot
                .plugin
                .manifest
                .contributes
                .hooks
                .iter()
                .any(|hook| hook.event == event)
                && Self::ensure_running(slot)
                && let Some(process) = &slot.process
            {
                process.notify("hook", &json!({"event": event, "payload": payload}));
            }
        }
    }

    fn own_or_ended(slot: &Slot) -> Fault {
        if slot.tampered {
            Fault::Ended
        } else {
            Fault::Own
        }
    }

    /// Whether the files a judging plugin runs from are still those the user allowed. When they
    /// are not, the process is ended: what it read of them is unknown.
    fn copy_holds(slot: &mut Slot) -> bool {
        let (Some(judged), Some(copy)) = (&slot.judged, &slot.copy) else {
            return true;
        };
        if judged.is_intact(copy) {
            return true;
        }
        if let Some(process) = slot.process.take() {
            process.kill();
        }
        slot.tampered = true;
        false
    }

    /// Ask plugin `id` about `event` and wait for its answer; an error says why there is none.
    /// Starting the plugin counts towards `limit`. With `whole` the limit is all a question gets:
    /// a plugin that lets it pass is ended, as a hook command is.
    pub(crate) fn ask_hook(
        &self,
        id: &str,
        event: &str,
        payload: &Value,
        (limit, whole): (Duration, bool),
        cancel: &AtomicBool,
    ) -> Result<Value, NoAnswer> {
        const COPY: &str = "the copy it runs from was changed";
        let until = Instant::now() + limit;
        let left = || until.saturating_duration_since(Instant::now());
        let copy_changed = || NoAnswer {
            why: COPY.to_owned(),
            fault: Fault::Copy,
        };
        let process = {
            let mut slots = self.slots();
            let slot = slots
                .get_mut(id)
                .ok_or_else(|| NoAnswer::own("it is not running or not enabled"))?;
            let runs = slot.process.as_ref().is_some_and(|p| p.is_alive());
            if runs && !Self::copy_holds(slot) {
                return Err(copy_changed());
            }
            if !Self::ensure_running_unless(slot, left(), cancel) {
                let why = slot.last_error.clone();
                return Err(NoAnswer {
                    why: why.unwrap_or_else(|| "it could not be started".into()),
                    fault: slot.fault,
                });
            }
            slot.process
                .clone()
                .ok_or_else(|| NoAnswer::own("it is not running"))?
        };
        let params = json!({"event": event, "payload": payload});
        let answer = process.request_unless("hook", &params, left(), cancel);
        // It may have read its files only now.
        if let Some(slot) = self.slots().get_mut(id)
            && !Self::copy_holds(slot)
        {
            return Err(copy_changed());
        }
        let late = answer.is_err() && left().is_zero();
        if late && whole {
            process.kill();
        }
        answer.map_err(|err| NoAnswer {
            fault: if late {
                Fault::Late
            } else if process.ended_by_another() {
                Fault::Ended
            } else {
                Fault::Own
            },
            why: err.message,
        })
    }

    /// Bring a failed plugin back (the "reload" action).
    pub fn reset(&self, id: &str) {
        if let Some(slot) = self.slots().get_mut(id) {
            slot.state = RunState::Idle;
            slot.starts.clear();
            slot.last_error = None;
        }
    }

    pub fn status(&self) -> Vec<RuntimeStatus> {
        self.slots()
            .iter()
            .map(|(id, slot)| RuntimeStatus {
                id: id.clone(),
                state: if slot.process.as_ref().is_some_and(|p| p.is_alive()) {
                    RunState::Running
                } else if slot.state == RunState::Failed {
                    RunState::Failed
                } else {
                    RunState::Idle
                },
                restarts: slot.total_restarts,
                last_error: slot.last_error.clone(),
            })
            .collect()
    }

    /// The newest log lines of a plugin (stderr and `log` notifications).
    pub fn logs(&self, id: &str) -> Vec<String> {
        self.slots()
            .get(id)
            .and_then(|slot| slot.process.as_ref().map(|p| p.logs()))
            .unwrap_or_default()
    }

    pub fn stop_all(&self) {
        self.stop_within(super::process::STOP_TIMEOUT);
    }

    /// Stop every plugin; each may take `limit` to finish what it was told.
    pub(crate) fn stop_within(&self, limit: Duration) {
        let mut slots = self.slots();
        for slot in slots.values() {
            if let Some(process) = &slot.process {
                process.stop_within(limit);
            }
        }
        slots.clear();
    }
}

impl Drop for PluginRuntime {
    fn drop(&mut self) {
        self.stop_all();
    }
}
