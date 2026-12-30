//! The turn recorder around [`ProviderRegistry::send`]: what a turn was asked, ran, changed,
//! was allowed to do and spent, for hosts that draw no transcript of their own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_common::proc::turn_env::TurnEnv;
use serde_json::{Value, json};

use super::ProviderRegistry;
use crate::native::{WorkspaceSnapshot, capture_workspace, diff_workspace};
use crate::record::{self, Recording, TurnFile, TurnRecord};
use crate::types::{
    ApprovalHook, ChatEvent, ChatRequest, FileChange, ProviderError, Role, ToolActivity,
};

const PROMPT_CHARS: usize = 8_000;
const DETAIL_CHARS: usize = 2_000;
const OUTPUT_CHARS: usize = 2_000;

/// `path` below `root`, with the folder it sits in resolved so two spellings compare equal.
fn resolved(root: &Path, path: &str) -> PathBuf {
    let full = root.join(path);
    match (full.parent(), full.file_name()) {
        (Some(parent), Some(name)) => lumen_common::paths::canonicalize(parent)
            .map_or_else(|_| full.clone(), |parent| parent.join(name)),
        _ => full,
    }
}

/// How a ledger names a file: relative in the turn's own folder, absolute elsewhere (redacted,
/// so it carries no home folder).
fn shown(root: &Path, path: &Path) -> String {
    let name = |path: &Path| path.to_string_lossy().replace('\\', "/");
    match path.strip_prefix(root) {
        Ok(relative) => name(relative),
        Err(_) => record::clean(&name(path), DETAIL_CHARS),
    }
}

fn names_secret_file(detail: &str) -> bool {
    detail
        .split(|c: char| c.is_whitespace() || "\"'`=<>|;&()".contains(c))
        .any(|word| lumen_common::secret_paths::is_secret_path(Path::new(word)))
}

struct Turn<'a> {
    ledger: Option<PathBuf>,
    model: &'a str,
    /// The request is a side request: its own usage is an auxiliary call.
    side: bool,
    env: &'a TurnEnv,
    root: &'a Path,
    record: TurnRecord,
    /// Changes by resolved path, first `before` and last `after`.
    files: Vec<(PathBuf, TurnFile)>,
    by_path: HashMap<PathBuf, usize>,
    /// Cache-write tokens announced for the next usage report.
    cache_write: u64,
    /// Details of running calls: a finished event may only preview the result.
    running: HashMap<String, String>,
    reply: String,
    ok: bool,
}

impl Turn<'_> {
    fn write(&self, record: Value) {
        if let Some(path) = &self.ledger {
            record::append_record(path, without_secrets(self.env, record));
        }
    }

    fn file(&mut self, path: PathBuf, change: FileChange, during_turn: bool) {
        self.write(json!({
            "kind": "file",
            "path": shown(self.root, &path),
            "added": change.added,
            "removed": change.removed,
            "during_turn": during_turn,
        }));
        if let Some(&index) = self.by_path.get(&path) {
            let kept = &mut self.files[index].1.change;
            kept.after = change.after;
            kept.added = kept.added.saturating_add(change.added);
            kept.removed = kept.removed.saturating_add(change.removed);
        } else {
            self.by_path.insert(path.clone(), self.files.len());
            self.files.push((
                path,
                TurnFile {
                    change,
                    during_turn,
                },
            ));
        }
    }

    fn tool(&mut self, tool: &ToolActivity) {
        if tool.name == crate::SUBAGENT_MESSAGE || tool.name == crate::SUBAGENT_USAGE {
            return;
        }
        let key = if tool.id.is_empty() {
            format!("{}\u{1f}{}", tool.name, tool.detail)
        } else {
            tool.id.clone()
        };
        if tool.status == lumen_common::ToolStatus::Running {
            if !tool.detail.is_empty() {
                self.running.insert(key, tool.detail.clone());
            }
            return;
        }
        let detail = self
            .running
            .remove(&key)
            .unwrap_or_else(|| tool.detail.clone());
        let output = if names_secret_file(&detail) {
            "[hidden]".to_owned()
        } else {
            record::clean(&tool.result, OUTPUT_CHARS)
        };
        self.write(json!({
            "kind": "tool",
            "name": tool.name,
            "detail": record::clean(&detail, DETAIL_CHARS),
            "status": tool.status.to_string(),
            "output": output,
            "parent": tool.parent,
        }));
    }

    fn usage(
        &mut self,
        model: &str,
        purpose: &str,
        input: u64,
        output: u64,
        cached: u64,
        usd: f64,
    ) {
        self.record.input_tokens = self.record.input_tokens.saturating_add(input);
        self.record.output_tokens = self.record.output_tokens.saturating_add(output);
        self.record.cached_input_tokens = self.record.cached_input_tokens.saturating_add(cached);
        let written = std::mem::take(&mut self.cache_write);
        self.record.cache_write_tokens = self.record.cache_write_tokens.saturating_add(written);
        self.record.cost_usd += usd;
        self.write(json!({
            "kind": "usage",
            "model": model,
            "purpose": purpose,
            "input_tokens": input,
            "output_tokens": output,
            "cached_tokens": cached,
            "cache_write_tokens": written,
            "cost_usd": usd,
        }));
    }

    fn observe(&mut self, event: &ChatEvent) {
        match event {
            ChatEvent::Tool(tool) => self.tool(tool),
            ChatEvent::FileChange(change) => {
                let path = resolved(self.root, &change.path);
                self.file(path, change.clone(), false);
            }
            ChatEvent::CacheWrite { tokens } => {
                self.cache_write = self.cache_write.saturating_add(*tokens);
            }
            ChatEvent::ResponseHeaders(headers)
                if headers.rate_limit_remaining.is_some() || headers.rate_limit_reset.is_some() =>
            {
                self.write(json!({
                    "kind": "rate_limit",
                    "model": self.model,
                    "remaining": headers.rate_limit_remaining,
                    "limit": headers.rate_limit_limit,
                    "reset": headers.rate_limit_reset,
                }));
            }
            ChatEvent::CacheBreak { cause, prefix } => self.write(json!({
                "kind": "cache_break",
                "cause": cause.as_str(),
                "prefix": prefix,
                "model": self.model,
            })),
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => {
                let model = self.model;
                let purpose = if self.side {
                    crate::Purpose::Side.as_str()
                } else {
                    "turn"
                };
                self.usage(
                    model,
                    purpose,
                    *input_tokens,
                    *output_tokens,
                    *cached_input_tokens,
                    *cost_usd,
                );
            }
            ChatEvent::RoutedUsage {
                model,
                purpose,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => self.usage(
                model,
                purpose.as_str(),
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                *cost_usd,
            ),
            ChatEvent::Delta(text) => self.reply.push_str(text),
            ChatEvent::Done { text } if !text.is_empty() => self.reply.clone_from(text),
            ChatEvent::Error(_) => self.ok = false,
            _ => {}
        }
    }
}

/// The record without the values the turn was handed in secret. Each string is redacted on its
/// own, so a value that JSON escapes is found and the record keeps its shape.
fn without_secrets(env: &TurnEnv, mut record: Value) -> Value {
    fn redact(env: &TurnEnv, value: &mut Value) {
        match value {
            Value::String(text) => *text = env.redact(text),
            Value::Array(items) => items.iter_mut().for_each(|item| redact(env, item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| redact(env, item)),
            _ => {}
        }
    }
    if !env.is_empty() {
        redact(env, &mut record);
    }
    record
}

/// The approval hook of `request`, noting each answer in the ledger.
fn noted(hook: ApprovalHook, ledger: PathBuf) -> ApprovalHook {
    Arc::new(move |asked| {
        let (tool, detail) = (asked.tool.clone(), asked.detail.clone());
        record::take_answered_by();
        let decision = hook(asked);
        let mut row = json!({
            "kind": "approval",
            "tool": tool,
            "detail": record::clean(&detail, DETAIL_CHARS),
            "allowed": decision.is_approved(),
        });
        if let (Some(by), Some(row)) = (record::take_answered_by(), row.as_object_mut()) {
            row.insert("by".to_owned(), by.into());
        }
        record::append_record(&ledger, row);
        decision
    })
}

/// The digest the app finds a reply's claims by (FNV-1a of its text).
fn digest(text: &str) -> u64 {
    text.trim()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

impl ProviderRegistry {
    /// [`Self::send`], recording the turn as `recording` asks. Without a data folder this is
    /// exactly `send`.
    ///
    /// An agent CLI runs its own tools and may not report what they wrote: the turn's folders
    /// are compared before and after, and what no tool reported is listed as changed during the
    /// turn.
    pub fn send_recorded(
        &self,
        request: &ChatRequest,
        recording: &Recording,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> (Result<(), ProviderError>, TurnRecord) {
        let Some(data_dir) = recording.data_dir.as_deref() else {
            return (self.send(request, emit), TurnRecord::default());
        };
        let ledger = (!lumen_common::evidence_switch::ledger_off(data_dir))
            .then(|| record::ledger_path(data_dir, &recording.session));
        if ledger.is_none() && !recording.restore_point {
            return (self.send(request, emit), TurnRecord::default());
        }
        let roots: Vec<PathBuf> = std::iter::once(&request.cwd)
            .chain(&request.extra_roots)
            .map(|root| lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.clone()))
            .collect();
        let Some(root) = roots.first() else {
            return (self.send(request, emit), TurnRecord::default());
        };
        let mut turn = Turn {
            ledger,
            model: &request.model,
            side: request.side,
            env: &request.env,
            root,
            cache_write: 0,
            record: TurnRecord::default(),
            files: Vec::new(),
            by_path: HashMap::new(),
            running: HashMap::new(),
            reply: String::new(),
            ok: true,
        };
        if let Some(message) = request.messages.iter().rfind(|m| m.role == Role::User) {
            turn.write(json!({
                "kind": "prompt",
                "text": record::clean(&message.content, PROMPT_CHARS),
                "provider": request.provider,
                "model": request.model,
            }));
        }
        let before: Option<Vec<WorkspaceSnapshot>> = (super::table::lookup(&request.provider)
            .is_some_and(|row| row.runs_own_tools)
            && !request.side)
            .then(|| roots.iter().map(|root| capture_workspace(root)).collect());
        let mut asked = request.clone();
        if let Some(path) = &turn.ledger {
            asked.approval = asked.approval.map(|hook| noted(hook, path.clone()));
        }
        let result = crate::in_conversation(&recording.session, || {
            self.send(&asked, &mut |event| {
                turn.observe(&event);
                emit(event);
            })
        });
        if let Some(before) = before {
            let own = lumen_common::paths::canonicalize(data_dir)
                .unwrap_or_else(|_| data_dir.to_path_buf());
            for (root, before) in roots.iter().zip(&before) {
                for change in diff_workspace(before, &capture_workspace(root)) {
                    let path = resolved(root, &change.path);
                    if !turn.by_path.contains_key(&path) && !path.starts_with(&own) {
                        turn.file(path, change, true);
                    }
                }
            }
        }
        let ok = turn.ok && result.is_ok();
        turn.write(json!({ "kind": "reply", "ok": ok, "digest": digest(&turn.reply) }));
        let mut done = turn.record;
        if recording.restore_point && !turn.files.is_empty() {
            done.restore_point =
                record::save_restore_point(data_dir, &recording.session, &turn.files).ok();
        }
        done.files = turn.files.into_iter().map(|(_, file)| file).collect();
        (result, done)
    }
}

#[cfg(test)]
mod secret_tests {
    use super::*;

    #[test]
    fn a_secret_that_json_escapes_is_redacted_and_the_record_kept() {
        let env = TurnEnv::new(vec![("KEY".into(), "a\"b\\c".into())], &["KEY"]);
        let record = json!({"kind": "tool", "n": 1, "output": ["x a\"b\\c y"]});
        assert_eq!(
            without_secrets(&env, record),
            json!({"kind": "tool", "n": 1, "output": ["x [KEY] y"]})
        );
    }
}
