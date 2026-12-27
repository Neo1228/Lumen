//! Shared tool execution for the direct HTTP API adapters: the built-in workspace tools plus MCP
//! servers, with the same Plan-mode denial, approval hook and `Tool` events as the native loop.

use std::path::PathBuf;

use serde_json::Value;

use crate::config::truncate_chars;
use crate::emit::is_cancelled;
use crate::mcp::McpManager;
use crate::native::gate::{self, Gates, StopGate};
use crate::native::{
    Limits, Repeat, RepeatGuard, ToolOutcome, ToolScope, Vault, approval_detail, asks_first,
    cancel_scope, execute_tool_traced, is_user_input, parse_tool_arguments, plan_denial_detail,
    plan_denied, preview_for_call, request_approval, requires_approval, run_user_input,
    split_image_result, start_mcp, tool_definitions_for, tool_summary, user_input_definitions,
    vault_scope,
};
use crate::types::{ChatEvent, ChatRequest, ProviderError, ToolActivity};
use lumen_common::ToolStatus;

/// Longest malformed-argument summary shown for a failed call.
const ARGS_PREVIEW_CHARS: usize = 160;

/// Tokens billed by the steps of one request, reported once however the request ends.
#[derive(Default)]
pub(crate) struct LoopUsage {
    pub(crate) input: u64,
    pub(crate) output: u64,
    pub(crate) cached: u64,
}

impl LoopUsage {
    pub(crate) fn add(&mut self, input: u64, output: u64, cached: u64) {
        self.input = self.input.saturating_add(input);
        self.output = self.output.saturating_add(output);
        self.cached = self.cached.saturating_add(cached);
    }

    pub(crate) fn emit(&self, emit: &mut dyn FnMut(ChatEvent)) {
        if self.input > 0 || self.output > 0 || self.cached > 0 {
            emit(ChatEvent::Usage {
                input_tokens: self.input,
                output_tokens: self.output,
                cached_input_tokens: self.cached,
                cost_usd: 0.0,
            });
        }
    }
}

/// How a tool loop that did not fail ended.
pub(crate) struct LoopEnd {
    pub(crate) status: Option<String>,
    pub(crate) text: String,
}

impl LoopEnd {
    pub(crate) fn emit(self, emit: &mut dyn FnMut(ChatEvent)) {
        if let Some(status) = self.status {
            emit(ChatEvent::Status(status));
        }
        emit(ChatEvent::Done { text: self.text });
    }
}

/// Per-request tool runtime: the canonical workspace root and live MCP servers.
pub(crate) struct ToolRuntime {
    root: PathBuf,
    mcp: McpManager,
    scope: ToolScope,
    repeats: RepeatGuard,
    /// What the user typed for this turn; dropped, and overwritten, with it.
    vault: Vault,
    /// The model kept repeating a failing call.
    pub(crate) stuck: bool,
    gates: Gates,
    stop: StopGate,
}

impl ToolRuntime {
    /// Resolve the working directory and start MCP servers unless the mode is Plan.
    pub(crate) fn start(
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Self, ProviderError> {
        if request.cwd.as_os_str().is_empty() {
            return Err(ProviderError::Other(
                "working directory is empty".to_string(),
            ));
        }
        let root =
            lumen_common::paths::canonicalize(&request.cwd).map_err(|err| ProviderError::Io {
                context: "could not resolve working directory",
                source: err,
            })?;
        let mcp = start_mcp(&root, request, emit);
        let scope = ToolScope::detect(&root, request);
        let gates = if request.side {
            Gates::default()
        } else {
            Gates::load(&root, &[])
        };
        Ok(Self {
            gates,
            stop: StopGate::default(),
            root,
            mcp,
            scope,
            repeats: RepeatGuard::default(),
            vault: Vault::default(),
            stuck: false,
        })
    }

    /// Ready the transcript for the next request: see [`RepeatGuard::trim`].
    pub(crate) fn trim(
        &mut self,
        messages: &mut [Value],
        fixed: usize,
        limits: Limits,
    ) -> Result<usize, ProviderError> {
        self.repeats.trim(messages, fixed, limits)
    }

    /// OpenAI-shaped function definitions for the built-in tools and every MCP tool.
    pub(crate) fn definitions(&mut self) -> Vec<Value> {
        let mcp_tools = self.mcp.tool_definitions();
        match tool_definitions_for(&mcp_tools, false, self.scope) {
            Value::Array(mut items) => {
                items.extend(user_input_definitions());
                items
            }
            _ => Vec::new(),
        }
    }

    /// Run one tool call emitted by the model and return the text for the tool result block.
    /// Malformed arguments, Plan denials and approval denials become tool error text, not loop errors.
    pub(crate) fn execute(
        &mut self,
        request: &ChatRequest,
        id: &str,
        name: &str,
        raw_args: &Value,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> String {
        let args: Result<Value, String> = match raw_args {
            Value::String(text) if text.trim().is_empty() => Ok(serde_json::json!({})),
            Value::String(text) => parse_tool_arguments(text).map_err(|err| err.to_string()),
            Value::Object(_) => Ok(raw_args.clone()),
            _ => Err("arguments must be a JSON object".to_string()),
        };
        let args = match args {
            Ok(args) => args,
            Err(detail) => {
                emit(ChatEvent::Tool(ToolActivity {
                    id: String::new(),
                    parent: String::new(),
                    name: name.to_string(),
                    detail: truncate_chars(&raw_args.to_string(), ARGS_PREVIEW_CHARS),
                    status: ToolStatus::Error,
                    result: String::new(),
                }));
                return detail;
            }
        };
        let summary = tool_summary(name, &args);
        if plan_denied(request.mode, name, &args) {
            let detail = plan_denial_detail(name);
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: name.to_string(),
                detail: summary,
                status: ToolStatus::Denied,
                result: truncate_chars(&detail, 2_000),
            }));
            return detail;
        }
        let screened = crate::native::admin_check(name, &args).and_then(|()| {
            let call = gate::call(name, &args, false);
            gate::screened(self.gates.before(call, &self.root, &request.cancel))
        });
        let required = match screened {
            Ok(required) => required.map(|reason| self.vault.scrub(reason)),
            Err(detail) => {
                let detail = self.vault.scrub(detail);
                emit(ChatEvent::Tool(ToolActivity {
                    id: String::new(),
                    parent: String::new(),
                    name: name.to_string(),
                    detail: summary,
                    status: ToolStatus::Denied,
                    result: truncate_chars(&detail, 2_000),
                }));
                return detail;
            }
        };
        let preview = if asks_first(request.mode)
            && requires_approval(name, &args)
            && request.approval.is_some()
        {
            match preview_for_call(&self.root, request.mode, name, &args) {
                Ok(preview) => preview,
                Err(message) => {
                    emit(ChatEvent::Tool(ToolActivity {
                        id: String::new(),
                        parent: String::new(),
                        name: name.to_string(),
                        detail: summary,
                        status: ToolStatus::Error,
                        result: truncate_chars(&message, 2_000),
                    }));
                    return message;
                }
            }
        } else {
            None
        };
        let preview = preview.map(|mut preview| {
            self.vault.scrub_preview(&mut preview);
            preview
        });
        let selection = match vault_scope(&self.vault, || {
            request_approval(
                request.mode,
                name,
                &args,
                approval_detail(name, &args),
                preview,
                request.approval.as_ref(),
                required,
            )
        }) {
            Ok(selection) => selection,
            Err(detail) => {
                let detail = detail.to_string();
                emit(ChatEvent::Tool(ToolActivity {
                    id: String::new(),
                    parent: String::new(),
                    name: name.to_string(),
                    detail: summary,
                    status: ToolStatus::Denied,
                    result: truncate_chars(&detail, 2_000),
                }));
                return detail;
            }
        };
        emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: name.to_string(),
            detail: summary.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        }));
        if is_cancelled(request) {
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: name.to_string(),
                detail: summary,
                status: ToolStatus::Denied,
                result: "Request cancelled".to_string(),
            }));
            return "Request cancelled".to_string();
        }
        // Only a call that can change something can touch the protected files.
        let watch = requires_approval(name, &args).then(|| self.gates.watch());
        let targets = watch
            .is_some()
            .then(|| gate::file_tool_targets(&self.root, name, &args))
            .flatten();
        let mut reverted_paths = Vec::new();
        let (mut result, mut status) = if crate::mcp::runs_on_mcp(name) {
            match cancel_scope(&request.cancel, || self.mcp.call_tool(name, &args)) {
                Ok(text) => (text, ToolStatus::Done),
                Err(err) => (err.to_string(), ToolStatus::Error),
            }
        } else if is_user_input(name) {
            vault_scope(&self.vault, || run_user_input(name, &args, request))
        } else {
            let (outcome, mut changes) = vault_scope(&self.vault, || {
                cancel_scope(&request.cancel, || {
                    execute_tool_traced(&self.root, request.mode, name, &args, selection.as_deref())
                })
            });
            let undone = watch.as_ref().and_then(|watch| {
                let written = gate::written(targets, &self.root, &changes);
                watch.settle(
                    name,
                    written.as_deref(),
                    request.approval.as_ref(),
                    &self.vault,
                )
            });
            self.vault.scrub_changes(&mut changes);
            let (text, status) = match outcome {
                ToolOutcome::Done(text) => (text, ToolStatus::Done),
                ToolOutcome::Denied(text) => (text, ToolStatus::Denied),
                ToolOutcome::Error(text) => (text, ToolStatus::Error),
            };
            let (text, status) = match undone {
                Some(reverted) => {
                    reverted_paths = reverted.paths;
                    (text + &reverted.note, ToolStatus::Error)
                }
                None => (text, status),
            };
            for change in changes {
                if !reverted_paths
                    .iter()
                    .any(|path| path.ends_with(&change.path))
                {
                    emit(ChatEvent::FileChange(change));
                }
            }
            (text, status)
        };
        if crate::mcp::runs_on_mcp(name)
            && let Some(reverted) = watch
                .and_then(|watch| watch.settle(name, None, request.approval.as_ref(), &self.vault))
        {
            result.push_str(&reverted.note);
            status = ToolStatus::Error;
        }
        // Everything hooks, the model, the transcript and the logs get from here on.
        result = self.vault.scrub(result);
        if status != ToolStatus::Denied
            && let Some(report) = self.gates.after(
                gate::call(name, &args, false),
                split_image_result(&result).0,
                status == ToolStatus::Error,
                &self.root,
                &request.cancel,
            )
            // Appending to an image result would corrupt its data.
            && split_image_result(&result).1.is_none()
        {
            result = format!("{result}\n{}", self.vault.scrub(report));
        }
        let _ = id;
        emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: name.to_string(),
            detail: summary,
            status,
            result: truncate_chars(split_image_result(&result).0, 2_000),
        }));
        let failed = status == ToolStatus::Error;
        match self.repeats.note(name, &args.to_string(), &result, failed) {
            Repeat::No => result,
            Repeat::Remind(note) => result + &note,
            Repeat::Stop => {
                self.stuck = true;
                result
            }
        }
    }
}

impl ToolRuntime {
    /// The stop checks, run when the model wants to finish: `Some(text)` sends it back.
    pub(crate) fn stop_check(
        &mut self,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Option<String>, ProviderError> {
        self.stop
            .check(&self.gates, request, false, &self.vault, emit)
    }

    /// The error of a turn that ran out of steps while a stop check still failed.
    pub(crate) fn unmet_stop(&self) -> Option<ProviderError> {
        self.stop.unmet()
    }
}

/// Convert an OpenAI function definition (`{type:function, function:{name,description,parameters}}`)
/// into its function object. Returns `None` for shapes that carry no name.
pub(crate) fn function_object(def: &Value) -> Option<&Value> {
    def.get("function").filter(|function| function.is_object())
}
