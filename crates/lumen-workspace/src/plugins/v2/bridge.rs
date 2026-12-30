//! The default [`AppBridge`]: reads are answered from snapshots the app
//! publishes each tick, actions are queued as [`Effect`]s the app drains and performs on its own
//! thread. A plugin process never blocks the UI thread and never touches app state directly.

use super::host::{AppBridge, HostError, code};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

/// Methods answered from a published snapshot.
pub(crate) const SNAPSHOT_METHODS: [&str; 8] = [
    "workspace.readContext",
    "workspace.list",
    "terminal.list",
    "terminal.read",
    "agents.list",
    "appearance.read",
    "automation.list",
    "agent.listSessions",
];

/// Methods that become an action for the app to perform.
pub(crate) const EFFECT_METHODS: [&str; 17] = [
    "notifications.show",
    "terminal.sendText",
    "terminal.create",
    "terminal.focus",
    "terminal.close",
    "workspace.open",
    "editor.open",
    "commands.run",
    "agent.launch",
    "agent.resume",
    "appearance.apply",
    "automation.create",
    "automation.update",
    "automation.delete",
    "shell.openExternal",
    "plugin.request",
    "statusBar.notify",
];

const MAX_PENDING: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub plugin: String,
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Default)]
pub struct SharedBridge {
    snapshots: Mutex<BTreeMap<String, Value>>,
    effects: Mutex<VecDeque<Effect>>,
}

impl SharedBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// Publish the answer for a snapshot method.
    pub fn publish(&self, method: &str, value: Value) {
        self.snapshots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(method.to_owned(), value);
    }

    /// Take the queued actions (oldest first).
    pub fn drain_effects(&self) -> Vec<Effect> {
        self.effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .drain(..)
            .collect()
    }
}

impl AppBridge for SharedBridge {
    fn call(&self, plugin: &str, method: &str, params: &Value) -> Result<Value, HostError> {
        if SNAPSHOT_METHODS.contains(&method) {
            let snapshots = self
                .snapshots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let value = snapshots.get(method).cloned().ok_or_else(|| {
                HostError::new(code::FAILED, format!("{method} is not available right now"))
            })?;
            if method == "terminal.read" {
                let id = params
                    .get("terminalId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                return value
                    .get(id)
                    .map(|text| json!({"text": text}))
                    .ok_or_else(|| HostError::new(code::INVALID_PARAMS, "unknown terminalId"));
            }
            return Ok(value);
        }
        if EFFECT_METHODS.contains(&method) {
            let mut effects = self
                .effects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if effects.len() >= MAX_PENDING {
                return Err(HostError::new(
                    code::RATE_LIMITED,
                    "too many pending actions; slow down",
                ));
            }
            effects.push_back(Effect {
                plugin: plugin.to_owned(),
                method: method.to_owned(),
                params: params.clone(),
            });
            return Ok(json!({"queued": true}));
        }
        Err(HostError::new(
            code::METHOD_NOT_FOUND,
            format!("unknown method {method}"),
        ))
    }
}
