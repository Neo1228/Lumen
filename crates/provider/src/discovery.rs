//! What installed CLIs and configured endpoints report about themselves: models, slash commands
//! and context windows.
//!
//! Asking takes seconds, so discovery never waits for it: the answers are cached in
//! `<data dir>/model-catalog.json` and refreshed off the UI thread
//! ([`crate::ProviderRegistry::refresh_catalog`]). Protocol drivers also report what they learn
//! during a turn; those reports live in memory until the host saves them ([`save_reported`]).
//! The file holds no secrets.

use lumen_core::timeutil::now_secs;
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agentproto::wire::{Inbox, Wire};
use crate::types::Effort;

const FILE: &str = "model-catalog.json";
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_MODELS: usize = 200;
const MAX_COMMANDS: usize = 500;
const MAX_TEXT: usize = 200;
const MAX_LABEL: usize = 80;
/// A cached answer older than this is asked again.
const FRESH_SECS: u64 = 24 * 60 * 60;
/// Reported windows outside this range are a protocol error, not a model.
const WINDOW_RANGE: std::ops::RangeInclusive<u64> = 1_000..=100_000_000;

/// A model a CLI or endpoint offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliModel {
    pub id: String,
    pub label: String,
    /// Empty when the source does not say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<Effort>,
}

/// A slash command an agent runs itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliCommand {
    /// Without the leading slash.
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// Which binary or endpoint answered (path and modification time, or URL).
    #[serde(default)]
    pub(crate) stamp: String,
    #[serde(default)]
    pub(crate) fetched: u64,
    #[serde(default)]
    pub(crate) models: Vec<CliModel>,
    #[serde(default)]
    pub(crate) commands: Vec<CliCommand>,
    /// The agent has a speed option; `true` when its faster setting is its own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) speed: Option<bool>,
}

impl Entry {
    /// Take in a probe's answer, dropping what a `replaced` program offered.
    fn take_probe(&mut self, replaced: bool, models: &[CliModel], speed: Option<bool>) {
        if replaced {
            self.models.clear();
            self.speed = None;
        }
        if !models.is_empty() {
            self.models = models.to_vec();
        }
        self.speed = speed.or(self.speed);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Catalog {
    #[serde(default)]
    pub(crate) providers: BTreeMap<String, Entry>,
    /// Model ids the user typed, by provider.
    #[serde(default)]
    pub(crate) custom: BTreeMap<String, Vec<String>>,
    /// Context windows reported by the agent, by provider and model id.
    #[serde(default)]
    pub(crate) windows: BTreeMap<String, BTreeMap<String, u64>>,
    /// The speed the user chose, by provider.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) fast: BTreeMap<String, bool>,
}

impl Catalog {
    pub(crate) fn models(&self, provider: &str) -> &[CliModel] {
        self.providers
            .get(provider)
            .map_or(&[], |entry| entry.models.as_slice())
    }

    fn fresh(&self, provider: &str, stamp: &str, now: u64) -> bool {
        self.providers.get(provider).is_some_and(|entry| {
            entry.stamp == stamp && now.saturating_sub(entry.fetched) < FRESH_SECS
        })
    }
}

/// What turns reported since the process started.
static REPORTED: LazyLock<Mutex<Catalog>> = LazyLock::new(Mutex::default);
/// Serialises read-modify-write of the file.
static FILE_LOCK: Mutex<()> = Mutex::new(());

fn reported() -> MutexGuard<'static, Catalog> {
    REPORTED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn bounded(text: &str) -> String {
    lumen_common::visible::foreign_line(text, MAX_TEXT)
}

/// An id or a name that is sent back as it came: none when it holds a character no one sees.
fn verbatim(text: &str) -> Option<String> {
    let kept: String = text.trim().chars().take(MAX_TEXT).collect();
    (!lumen_common::visible::has_hidden(&kept)).then_some(kept)
}

/// A model an ACP agent lists, when its id can be used.
pub(crate) fn agent_model(id: &str, label: &str) -> Option<CliModel> {
    is_model_id(id).then(|| CliModel {
        id: id.to_owned(),
        label: lumen_common::visible::foreign_line(label, MAX_LABEL),
        efforts: Vec::new(),
    })
}

/// A model id the CLIs and APIs accept: one word of printable characters.
#[must_use]
pub fn is_model_id(id: &str) -> bool {
    (2..=MAX_TEXT).contains(&id.len())
        && !id.starts_with('-')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_./:@[]+".contains(ch))
}

/// Remember the context window an agent says `model` has.
pub(crate) fn report_context_window(provider: &str, model: &str, tokens: u64) {
    if !WINDOW_RANGE.contains(&tokens) || model.is_empty() {
        return;
    }
    reported()
        .windows
        .entry(provider.to_owned())
        .or_default()
        .insert(model.to_owned(), tokens);
}

/// The reported window of `(provider, model)`.
pub(crate) fn reported_window(provider: &str, model: &str) -> Option<usize> {
    reported()
        .windows
        .get(provider)?
        .get(model)
        .and_then(|tokens| usize::try_from(*tokens).ok())
}

/// Remember the models an agent offered during a turn.
pub(crate) fn report_models(provider: &str, mut models: Vec<CliModel>) {
    models.truncate(MAX_MODELS);
    if !models.is_empty() {
        reported()
            .providers
            .entry(provider.to_owned())
            .or_default()
            .models = models;
    }
}

/// Remember whether an agent offers a speed option and where it is set.
pub(crate) fn report_speed(provider: &str, speed: Option<bool>) {
    let mut live = reported();
    if speed.is_some() || live.providers.contains_key(provider) {
        live.providers.entry(provider.to_owned()).or_default().speed = speed;
    }
}

/// The fast switch of `provider`: `None` when its agent has no speed option, else whether the
/// next turn runs fast.
#[must_use]
pub fn fast_switch(provider: &str) -> Option<bool> {
    let live = reported();
    let default = live.providers.get(provider)?.speed?;
    Some(live.fast.get(provider).copied().unwrap_or(default))
}

/// The speed the user chose for `provider`.
pub(crate) fn chosen_speed(provider: &str) -> Option<bool> {
    reported().fast.get(provider).copied()
}

/// Keep the user's fast switch for `provider`.
pub fn set_fast_switch(data_dir: &Path, provider: &str, fast: bool) -> io::Result<()> {
    reported().fast.insert(provider.to_owned(), fast);
    update(data_dir, |catalog| {
        catalog.fast.insert(provider.to_owned(), fast);
    })
    .map(|_| ())
}

/// Cache what an ACP agent answered before any session. Models and speed are kept apart: an
/// answer without one says nothing about it, so what turns reported stays. Neither outlives the
/// program that offered it. `true` when discovering again would show something new.
pub(crate) fn record_probe(
    data_dir: &Path,
    provider: &str,
    stamp: String,
    mut models: Vec<CliModel>,
    speed: Option<bool>,
) -> bool {
    models.truncate(MAX_MODELS);
    let mut replaced = false;
    let saved = update(data_dir, |catalog| {
        let entry = catalog.providers.entry(provider.to_owned()).or_default();
        replaced = !entry.stamp.is_empty() && entry.stamp != stamp;
        entry.stamp = stamp;
        entry.fetched = now_secs();
        entry.take_probe(replaced, &models, speed);
    });
    let answered = !models.is_empty() || speed.is_some();
    if answered || replaced {
        reported()
            .providers
            .entry(provider.to_owned())
            .or_default()
            .take_probe(replaced, &models, speed);
    }
    (answered || replaced) && saved.unwrap_or(false)
}

/// Whether the cached answer of `provider` is from this build and recent.
pub(crate) fn is_fresh(data_dir: &Path, provider: &str, stamp: &str) -> bool {
    read(data_dir).fresh(provider, stamp, now_secs())
}

/// Remember the slash commands an agent offered during a turn.
pub(crate) fn report_commands(provider: &str, mut commands: Vec<CliCommand>) {
    commands.truncate(MAX_COMMANDS);
    if commands.is_empty() {
        return;
    }
    let mut live = reported();
    let entry = live.providers.entry(provider.to_owned()).or_default();
    // A names-only report keeps the descriptions already known.
    for command in &mut commands {
        if command.description.is_empty()
            && let Some(known) = entry.commands.iter().find(|c| c.name == command.name)
        {
            command.description.clone_from(&known.description);
        }
    }
    entry.commands = commands;
}

/// The slash commands `provider`'s agent said it runs, newest report first.
#[must_use]
pub fn agent_commands(provider: &str) -> Vec<CliCommand> {
    reported()
        .providers
        .get(provider)
        .map(|entry| entry.commands.clone())
        .unwrap_or_default()
}

fn read(data_dir: &Path) -> Catalog {
    let mut text = String::new();
    let Ok(file) = std::fs::File::open(data_dir.join(FILE)) else {
        return Catalog::default();
    };
    if file.take(MAX_FILE_BYTES).read_to_string(&mut text).is_err() {
        return Catalog::default();
    }
    serde_json::from_str(&text).unwrap_or_default()
}

fn write(data_dir: &Path, catalog: &Catalog) -> io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let text = serde_json::to_string_pretty(catalog).map_err(io::Error::other)?;
    let temp = data_dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, data_dir.join(FILE))
}

/// Change the file under the lock; `true` when it changed and was written.
fn update(data_dir: &Path, change: impl FnOnce(&mut Catalog)) -> io::Result<bool> {
    let _lock = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let before = read(data_dir);
    let mut after = before.clone();
    change(&mut after);
    if after == before {
        return Ok(false);
    }
    write(data_dir, &after)?;
    Ok(true)
}

/// The cached catalog. Its commands and windows are also made visible to [`agent_commands`] and
/// the model table, unless this process already heard something newer.
pub(crate) fn load(data_dir: &Path) -> Catalog {
    let catalog = read(data_dir);
    let mut live = reported();
    for (provider, models) in &catalog.windows {
        let windows = live.windows.entry(provider.clone()).or_default();
        for (model, tokens) in models {
            windows.entry(model.clone()).or_insert(*tokens);
        }
    }
    for (provider, entry) in &catalog.providers {
        let known = live.providers.entry(provider.clone()).or_default();
        if known.commands.is_empty() {
            known.commands.clone_from(&entry.commands);
        }
        known.speed = known.speed.or(entry.speed);
    }
    for (provider, fast) in &catalog.fast {
        live.fast.entry(provider.clone()).or_insert(*fast);
    }
    catalog
}

fn merge(into: &mut Catalog, from: &Catalog) {
    for (provider, entry) in &from.providers {
        let target = into.providers.entry(provider.clone()).or_default();
        if !entry.models.is_empty() {
            target.models.clone_from(&entry.models);
        }
        if !entry.commands.is_empty() {
            target.commands.clone_from(&entry.commands);
        }
        target.speed = entry.speed.or(target.speed);
    }
    into.fast.extend(from.fast.clone());
    for (provider, models) in &from.windows {
        into.windows.entry(provider.clone()).or_default().extend(
            models
                .iter()
                .map(|(model, tokens)| (model.clone(), *tokens)),
        );
    }
}

/// Write what turns reported into the cache. `true` when the models or commands changed, so the
/// host should rediscover.
pub fn save_reported(data_dir: &Path) -> io::Result<bool> {
    let live = reported().clone();
    if live == Catalog::default() {
        return Ok(false);
    }
    let _lock = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let before = read(data_dir);
    let mut after = before.clone();
    merge(&mut after, &live);
    if after == before {
        return Ok(false);
    }
    write(data_dir, &after)?;
    Ok(after.providers != before.providers)
}

/// Keep a model id the user typed.
pub(crate) fn add_custom(data_dir: &Path, provider: &str, model: &str) -> io::Result<()> {
    update(data_dir, |catalog| {
        let ids = catalog.custom.entry(provider.to_owned()).or_default();
        ids.retain(|id| id != model);
        ids.insert(0, model.to_owned());
        ids.truncate(20);
    })
    .map(|_| ())
}

/// Identifies one build of a CLI, so an update is asked again at once.
pub(crate) fn binary_stamp(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let modified = std::fs::metadata(&resolved)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs());
    format!("{}@{modified}", resolved.display())
}

/// Who a refresh can ask.
#[derive(Debug, Default)]
pub(crate) struct Sources {
    pub(crate) claude: Option<PathBuf>,
    pub(crate) codex: Option<PathBuf>,
    /// OpenAI-compatible base URL and key (empty for a server without one).
    pub(crate) openai: Option<(String, String)>,
}

/// Ask every source whose cached answer is stale and save the answers. Blocks for seconds; never
/// call it on the UI thread. `true` when something changed.
pub(crate) fn refresh(data_dir: &Path, sources: &Sources) -> bool {
    let cached = read(data_dir);
    let now = now_secs();
    let mut answers: Vec<(&str, Entry)> = Vec::new();
    let entry = |stamp: String, models: Vec<CliModel>, commands: Vec<CliCommand>| Entry {
        stamp,
        fetched: now,
        models,
        commands,
        speed: None,
    };
    if let Some(path) = &sources.claude {
        let stamp = binary_stamp(path);
        if !cached.fresh(crate::claude::PROVIDER_ID, &stamp, now)
            && let Some((models, commands)) = probe_claude(path, data_dir)
        {
            answers.push((crate::claude::PROVIDER_ID, entry(stamp, models, commands)));
        }
    }
    if let Some(path) = &sources.codex {
        let stamp = binary_stamp(path);
        if !cached.fresh(crate::codex::PROVIDER_ID, &stamp, now)
            && let Some(models) = probe_codex(path, data_dir)
        {
            answers.push((crate::codex::PROVIDER_ID, entry(stamp, models, Vec::new())));
        }
    }
    if let Some((base, key)) = &sources.openai
        && !cached.fresh(crate::openai_compat::PROVIDER_ID, base, now)
        && let Some(models) = crate::openai_compat::fetch_models(base, key)
    {
        answers.push((
            crate::openai_compat::PROVIDER_ID,
            entry(base.clone(), models, Vec::new()),
        ));
    }
    if answers.is_empty() {
        return false;
    }
    {
        let mut live = reported();
        for (provider, answer) in &answers {
            if !answer.commands.is_empty() {
                live.providers
                    .entry((*provider).to_owned())
                    .or_default()
                    .commands
                    .clone_from(&answer.commands);
            }
        }
    }
    update(data_dir, |catalog| {
        for (provider, answer) in answers {
            catalog.providers.insert(provider.to_owned(), answer);
        }
    })
    .unwrap_or(false)
}

/// Start `command`, send `requests` and return the first reply `pick` accepts.
fn ask<T>(
    command: Command,
    requests: &[Value],
    timeout: Duration,
    pick: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    let mut wire = Wire::spawn(command).ok()?;
    let answer = converse(&mut wire, requests, timeout, pick);
    wire.kill();
    answer
}

/// The protocol half of [`ask`], split out so tests can drive it over in-process streams.
fn converse<T>(
    wire: &mut Wire,
    requests: &[Value],
    timeout: Duration,
    pick: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    converse_until(wire, requests, timeout, || false, pick)
}

/// [`converse`] that also gives up as soon as `stopped` says so.
pub(crate) fn converse_until<T>(
    wire: &mut Wire,
    requests: &[Value],
    timeout: Duration,
    stopped: impl Fn() -> bool,
    pick: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    for request in requests {
        wire.send(request).ok()?;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline && !stopped() {
        match wire.recv(Duration::from_millis(100)) {
            Some(Inbox::Line(line)) => {
                if let Ok(value) = serde_json::from_str::<Value>(line.trim())
                    && let Some(found) = pick(&value)
                {
                    return Some(found);
                }
            }
            Some(Inbox::Eof) => return None,
            _ => {}
        }
    }
    None
}

/// Claude Code's `initialize` control request answers with its models and commands without
/// starting a turn (no tokens are spent).
fn probe_claude(path: &Path, cwd: &Path) -> Option<(Vec<CliModel>, Vec<CliCommand>)> {
    let _ = std::fs::create_dir_all(cwd);
    let mut command = lumen_common::proc::command(path);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    command
        .args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
        ])
        .current_dir(cwd);
    ask(
        command,
        &[
            json!({"type": "control_request", "request_id": "lumen_catalog",
            "request": {"subtype": "initialize"}}),
        ],
        Duration::from_secs(30),
        parse_claude_initialize,
    )
}

/// The models and commands of a Claude Code `initialize` response.
pub(crate) fn parse_claude_initialize(value: &Value) -> Option<(Vec<CliModel>, Vec<CliCommand>)> {
    if value.get("type").and_then(Value::as_str) != Some("control_response") {
        return None;
    }
    let body = value.pointer("/response/response")?;
    let models: Vec<CliModel> = body
        .get("models")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|model| {
            let id = model.get("value").and_then(Value::as_str)?;
            let name = model
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or(id);
            let label = if name.starts_with("Claude") {
                bounded(name)
            } else {
                format!("Claude {}", bounded(name))
            };
            Some(CliModel {
                id: verbatim(id)?,
                label,
                efforts: efforts_of(model.get("supportedEffortLevels"), |level| level.as_str()),
            })
        })
        .take(MAX_MODELS)
        .collect();
    let commands = parse_commands(body.get("commands"));
    (!models.is_empty()).then_some((models, commands))
}

/// `[{name, description}]` (Claude, ACP) or plain names (Claude `system/init`).
pub(crate) fn parse_commands(list: Option<&Value>) -> Vec<CliCommand> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|command| {
            let name = command
                .as_str()
                .or_else(|| command.get("name").and_then(Value::as_str))?
                .trim()
                .trim_start_matches('/');
            if name.is_empty() || name.contains(char::is_whitespace) {
                return None;
            }
            Some(CliCommand {
                name: verbatim(name)?,
                description: command
                    .get("description")
                    .and_then(Value::as_str)
                    .map(|text| bounded(text.lines().next().unwrap_or_default()))
                    .unwrap_or_default(),
            })
        })
        .take(MAX_COMMANDS)
        .collect()
}

fn efforts_of<'a>(
    list: Option<&'a Value>,
    name: impl Fn(&'a Value) -> Option<&'a str>,
) -> Vec<Effort> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|level| name(level).and_then(Effort::parse))
        .collect()
}

/// Codex's app server lists the account's models with `model/list`.
fn probe_codex(path: &Path, cwd: &Path) -> Option<Vec<CliModel>> {
    let _ = std::fs::create_dir_all(cwd);
    let mut command = lumen_common::proc::command(path);
    lumen_common::proc::withhold_lumen_secrets(&mut command);
    command.arg("app-server").current_dir(cwd);
    ask(
        command,
        &[
            json!({"id": 1, "method": "initialize", "params": {"clientInfo":
                {"name": "lumen", "title": "Lumen", "version": env!("CARGO_PKG_VERSION")}}}),
            json!({"method": "initialized", "params": {}}),
            json!({"id": 2, "method": "model/list", "params": {}}),
        ],
        Duration::from_secs(20),
        parse_codex_models,
    )
}

/// The visible models of a `model/list` reply, the account's default first.
pub(crate) fn parse_codex_models(value: &Value) -> Option<Vec<CliModel>> {
    if value.get("id").and_then(Value::as_u64) != Some(2) {
        return None;
    }
    let list = value.pointer("/result/data").and_then(Value::as_array)?;
    let mut models: Vec<(bool, CliModel)> = list
        .iter()
        .filter(|model| model.get("hidden").and_then(Value::as_bool) != Some(true))
        .filter_map(|model| {
            let id = model
                .get("model")
                .or_else(|| model.get("id"))
                .and_then(Value::as_str)?;
            let label = model
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or(id);
            Some((
                model.get("isDefault").and_then(Value::as_bool) == Some(true),
                CliModel {
                    id: verbatim(id)?,
                    label: bounded(label),
                    efforts: efforts_of(model.get("supportedReasoningEfforts"), |level| {
                        level.get("reasoningEffort").and_then(Value::as_str)
                    }),
                },
            ))
        })
        .take(MAX_MODELS)
        .collect();
    models.sort_by_key(|(default, _)| !default);
    let models: Vec<CliModel> = models.into_iter().map(|(_, model)| model).collect();
    (!models.is_empty()).then_some(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-catalog", tag)
    }

    #[test]
    fn claude_initialize_lists_models_and_commands() {
        let reply = json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": "x", "response": {
            "models": [
                {"value": "opus", "displayName": "Opus", "supportedEffortLevels": ["low", "max"]},
                {"value": "haiku", "displayName": "Haiku"}
            ],
            "commands": [{"name": "review", "description": "Review a PR\nmore"}]
        }}});
        let (models, commands) = parse_claude_initialize(&reply).unwrap();
        assert_eq!(models[0].id, "opus");
        assert_eq!(models[0].label, "Claude Opus");
        assert_eq!(models[0].efforts, [Effort::Low, Effort::Max]);
        assert_eq!(models[1].id, "haiku");
        assert_eq!(commands[0].name, "review");
        assert_eq!(commands[0].description, "Review a PR");
        assert!(parse_claude_initialize(&json!({"type": "system"})).is_none());
    }

    #[test]
    fn codex_model_list_hides_hidden_models_and_puts_the_default_first() {
        let reply = json!({"id": 2, "result": {"data": [
            {"model": "b", "displayName": "B", "hidden": false,
             "supportedReasoningEfforts": [{"reasoningEffort": "low"}]},
            {"model": "secret", "hidden": true},
            {"model": "a", "displayName": "A", "isDefault": true}
        ]}});
        let models = parse_codex_models(&reply).unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(models[1].efforts, [Effort::Low]);
    }

    #[test]
    fn a_probe_reads_the_first_matching_reply() {
        let replies = "noise\n{\"id\":1,\"result\":{}}\n{\"id\":2,\"result\":{\"data\":[{\"model\":\"m\"}]}}\n";
        let mut wire = Wire::from_streams(io::Cursor::new(replies.as_bytes().to_vec()), Vec::new());
        let models = converse(
            &mut wire,
            &[json!({"id": 2})],
            Duration::from_secs(20),
            parse_codex_models,
        )
        .unwrap();
        assert_eq!(models[0].id, "m");
    }

    #[test]
    fn custom_ids_and_reported_windows_persist() {
        let dir = temp("persist");
        add_custom(&dir, "claude-cli", "claude-x").unwrap();
        add_custom(&dir, "claude-cli", "claude-y").unwrap();
        add_custom(&dir, "claude-cli", "claude-x").unwrap();
        report_context_window("acp-persisttest", "default", 200_000);
        report_context_window("acp-persisttest", "tiny", 5);
        save_reported(&dir).unwrap();
        let catalog = load(&dir);
        assert_eq!(catalog.custom["claude-cli"], ["claude-x", "claude-y"]);
        assert_eq!(catalog.windows["acp-persisttest"]["default"], 200_000);
        assert!(!catalog.windows["acp-persisttest"].contains_key("tiny"));
        assert_eq!(
            crate::model_table::context_window("acp-persisttest", "default"),
            200_000
        );
    }

    fn listed(ids: &[&str]) -> Vec<CliModel> {
        ids.iter()
            .filter_map(|id| agent_model(id, &id.to_uppercase()))
            .collect()
    }

    fn kept(dir: &Path, provider: &str) -> (Vec<String>, Option<bool>) {
        let catalog = load(dir);
        let entry = &catalog.providers[provider];
        let ids = entry.models.iter().map(|model| model.id.clone()).collect();
        (ids, entry.speed)
    }

    #[test]
    fn a_probe_keeps_what_it_says_nothing_about() {
        let dir = temp("probe-parts");
        let probe = |models: &[&str], speed| {
            record_probe(&dir, "acp-parts", "one".into(), listed(models), speed)
        };
        assert!(probe(&["model-a"], None));
        assert!(probe(&[], Some(false)));
        let both = (vec!["model-a".to_owned()], Some(false));
        assert_eq!(kept(&dir, "acp-parts"), both);
        assert!(probe(&["model-b"], None));
        assert_eq!(fast_switch("acp-parts"), Some(false));
        // An agent that cannot say changes nothing.
        assert!(!probe(&[], None));
        let both = (vec!["model-b".to_owned()], Some(false));
        assert_eq!(kept(&dir, "acp-parts"), both);
    }

    #[test]
    fn another_program_keeps_nothing_of_the_last_one() {
        let dir = temp("probe-replaced");
        let provider = "acp-replaced";
        report_models(provider, listed(&["model-turn"]));
        save_reported(&dir).expect("save");
        assert!(record_probe(
            &dir,
            provider,
            "one".into(),
            listed(&["model-a"]),
            Some(true)
        ));
        assert_eq!(fast_switch(provider), Some(true));
        // The new one cannot say, so there is something new to show: nothing.
        assert!(record_probe(&dir, provider, "two".into(), Vec::new(), None));
        assert_eq!(kept(&dir, provider), (Vec::new(), None));
        assert_eq!(fast_switch(provider), None);
        // What turns of the old program reported does not come back with the next save.
        save_reported(&dir).expect("save");
        assert_eq!(kept(&dir, provider), (Vec::new(), None));
    }

    #[test]
    fn a_probe_keeps_two_hundred_models_and_the_file_stays_readable() {
        let dir = temp("probe-many");
        add_custom(&dir, "claude-cli", "claude-typed").expect("typed");
        let many = (0..20_000)
            .filter_map(|n| agent_model(&format!("model-{n}"), &"x".repeat(80)))
            .collect();
        assert!(record_probe(&dir, "acp-many", "one".into(), many, None));
        assert_eq!(kept(&dir, "acp-many").0.len(), MAX_MODELS);
        assert_eq!(load(&dir).custom["claude-cli"], ["claude-typed"]);
    }

    #[test]
    fn names_of_agents_are_one_short_visible_line() {
        let model = agent_model("model-1", "Best\nmodel\u{202E}gnp.exe").expect("model");
        assert_eq!(model.label, "Best model‹U+202E›gnp.exe");
        let long = agent_model("model-1", &"x".repeat(9_000)).expect("model");
        assert_eq!(long.label.chars().count(), MAX_LABEL);
        assert!(agent_model("model\n1", "One").is_none());
        let reply = json!({"id": 2, "result": {"data": [
            {"model": "a", "displayName": "A\u{200B}"}, {"model": "a\u{200B}b"}
        ]}});
        let models = parse_codex_models(&reply).expect("models");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].label, "A‹U+200B›");
        let commands = parse_commands(Some(&json!([
            {"name": "ok", "description": "a\u{202E}b"}, {"name": "no\u{202E}"}
        ])));
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].description, "a‹U+202E›b");
    }

    #[test]
    fn model_ids_reject_flags_and_spaces() {
        for good in ["claude-opus-4-1", "openai/gpt-oss:20b", "opus[1m]"] {
            assert!(is_model_id(good), "{good}");
        }
        for bad in ["", "x", "--dangerous", "two words", "a\nb"] {
            assert!(!is_model_id(bad), "{bad}");
        }
    }
}

#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a failed expect is a failed test")]
mod env_secret_tests {
    use super::*;

    /// Runs `test` of this module again in a process that holds planted Lumen secrets, standing
    /// in for Lumen; true in the process that only waits for it.
    fn rerun_with_secrets(test: &str) -> bool {
        const PROBE: &str = "LUMEN_ENV_PROBE";
        if lumen_common::proc::login_env::var_os(PROBE).is_some() {
            return false;
        }
        let module = module_path!()
            .split_once("::")
            .map_or("", |(_, module)| module);
        let out = lumen_common::proc::command(std::env::current_exe().expect("test binary"))
            .args([&format!("{module}::{test}"), "--exact"])
            .env(PROBE, "1")
            .env("LUMEN_ASKPASS", "planted")
            .env("LUMEN_REMOTE_PASSWORD", "planted")
            .output()
            .expect("run the test binary");
        let report = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && report.contains("1 passed"),
            "{report}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        true
    }

    fn assert_clean(env: &str) {
        assert!(env.contains("PATH="), "{env}");
        assert!(
            !env.contains("=planted"),
            "a Lumen secret reached the child"
        );
    }

    /// A program that records its environment in `seen`, wherever it is started.
    fn env_dumper(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let script = dir.join("dump.sh");
        std::fs::write(&script, "#!/bin/sh\nenv > seen.tmp && mv seen.tmp seen\n").expect("write");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        script
    }

    fn seen(dir: &Path) -> String {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(text) = std::fs::read_to_string(dir.join("seen")) {
                return text;
            }
            assert!(Instant::now() < deadline, "the child never ran");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn catalog_probes_give_the_cli_no_lumen_secret() {
        if rerun_with_secrets("catalog_probes_give_the_cli_no_lumen_secret") {
            return;
        }
        for claude in [true, false] {
            let dir = lumen_common::testutil::TestDir::with_prefix("lumen-env", "probe");
            let program = env_dumper(&dir);
            if claude {
                probe_claude(&program, &dir);
            } else {
                probe_codex(&program, &dir);
            }
            assert_clean(&seen(&dir));
        }
    }
}
