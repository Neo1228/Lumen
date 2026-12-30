//! Shared tool execution for the direct HTTP API adapters: the built-in workspace tools plus MCP
//! servers, with the same Plan-mode denial, approval hook and `Tool` events as the native loop.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::config::truncate_chars;
use crate::emit::is_cancelled;
use crate::mcp::McpManager;
use crate::model_table::ModelPricing;
use crate::native::direct_roots::{
    absolute_changes, absolute_preview, label_output, root_for_call,
};
use crate::native::gate::{self, Gates};
use crate::native::{
    Limits, Repeat, RepeatGuard, ToolOutcome, ToolScope, Vault, approval_detail, asks_first,
    auto_approved_rule, cancel_scope, edited_files, execute_tool_traced, head_tail, is_user_input,
    parse_tool_arguments, plan_denial_detail, plan_denied, post_edit_errors, preview_for_call,
    request_approval, requires_approval, run_user_input, split_image_result, start_mcp,
    tool_definitions_for, tool_summary, user_input_definitions, vault_scope,
};
use crate::types::{ChatEvent, ChatRequest, ProviderError, ToolActivity};
use lumen_common::ToolStatus;
use lumen_workspace::tool_pipeline::{Outcome, Pipeline, ToolCall};

/// Longest malformed-argument summary shown for a failed call.
const ARGS_PREVIEW_CHARS: usize = 160;
/// Characters of one tool result kept on its transcript row: both ends, so a closing error
/// stays readable.
const STORED_RESULT_CHARS: usize = 2_000;

fn stored_result(text: &str) -> String {
    head_tail(text, STORED_RESULT_CHARS)
}

/// Tokens billed by the steps of one request, reported once however the request ends.
#[derive(Default)]
pub(crate) struct LoopUsage {
    pub(crate) input: u64,
    pub(crate) output: u64,
    pub(crate) cached: u64,
    /// Prompt tokens written to the provider cache (included in `input`).
    pub(crate) cache_write: u64,
    /// Set by an adapter whose cache writes cost more than the input rate the registry's
    /// fallback would apply.
    pub(crate) pricing: Option<ModelPricing>,
}

impl LoopUsage {
    pub(crate) fn add(&mut self, input: u64, output: u64, cached: u64) {
        self.input = self.input.saturating_add(input);
        self.output = self.output.saturating_add(output);
        self.cached = self.cached.saturating_add(cached);
    }

    pub(crate) fn emit(&self, emit: &mut dyn FnMut(ChatEvent)) {
        if self.input > 0 || self.output > 0 || self.cached > 0 {
            // Zero leaves the price to the registry; with cache writes it has to be said here.
            let cost_usd = self
                .pricing
                .filter(|_| self.cache_write > 0)
                .map_or(0.0, |pricing| {
                    pricing.cost_usd_with_cache_write(
                        self.input,
                        self.cached,
                        self.cache_write,
                        self.output,
                    )
                });
            if self.cache_write > 0 {
                emit(ChatEvent::CacheWrite {
                    tokens: self.cache_write,
                });
            }
            emit(ChatEvent::Usage {
                input_tokens: self.input,
                output_tokens: self.output,
                cached_input_tokens: self.cached,
                cost_usd,
            });
        }
    }

    /// True once the request's own token budget is spent; says so on a transcript row.
    pub(crate) fn over_budget(
        &self,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> bool {
        let cap = request.budget.own;
        if cap == 0 || self.input.saturating_add(self.output) < cap {
            return false;
        }
        emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: crate::SUBAGENT_BUDGET.to_string(),
            detail: cap.to_string(),
            status: ToolStatus::Done,
            result: String::new(),
        }));
        true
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
    gates: Arc<Gates>,
    /// The turn's gates, protected files, masking and stop checks.
    pipeline: Pipeline,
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
            Gates::load(&root, &request.extra_roots)
        };
        let vault = Vault::default();
        let gates = Arc::new(gates);
        Ok(Self {
            pipeline: gate::builtin_pipeline(&gates, request, false, &vault),
            gates,
            root,
            mcp,
            scope,
            repeats: RepeatGuard::default(),
            vault,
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
                    id: id.to_string(),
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
                id: id.to_string(),
                parent: String::new(),
                name: name.to_string(),
                detail: summary,
                status: ToolStatus::Denied,
                result: stored_result(&detail),
            }));
            return detail;
        }
        // The folder this call works in: the working directory or another chosen repository.
        let target = Pipeline::forbidden(name, &args).map_or_else(
            || {
                root_for_call(&self.root, &request.extra_roots, name, &args)
                    .map(std::path::Path::to_path_buf)
                    .map_err(|err| err.to_string())
            },
            Err,
        );
        let root = match target {
            Ok(root) => root,
            Err(detail) => {
                let detail = self.vault.scrub(detail);
                emit(ChatEvent::Tool(ToolActivity {
                    id: id.to_string(),
                    parent: String::new(),
                    name: name.to_string(),
                    detail: summary,
                    status: ToolStatus::Denied,
                    result: stored_result(&detail),
                }));
                return detail;
            }
        };
        let patched = gate::patched_files(&self.gates, &root, name, &args);
        let tool = ToolCall {
            agent: gate::BUILTIN_AGENT,
            subagent: false,
            name,
            args: &args,
            paths: &patched,
            root: &root,
        };
        let required = match gate::screened(self.pipeline.admit(&tool)) {
            Ok(required) => required,
            Err(detail) => {
                emit(ChatEvent::Tool(ToolActivity {
                    id: id.to_string(),
                    parent: String::new(),
                    name: name.to_string(),
                    detail: summary,
                    status: ToolStatus::Denied,
                    result: stored_result(&detail),
                }));
                return detail;
            }
        };
        let preview = if asks_first(request.mode)
            && requires_approval(name, &args)
            && request.approval.is_some()
        {
            match preview_for_call(&root, request.mode, name, &args) {
                Ok(preview) => absolute_preview(&self.root, &root, preview),
                Err(message) => {
                    emit(ChatEvent::Tool(ToolActivity {
                        id: id.to_string(),
                        parent: String::new(),
                        name: name.to_string(),
                        detail: summary,
                        status: ToolStatus::Error,
                        result: stored_result(&message),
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
        let gated = required.is_some();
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
                    id: id.to_string(),
                    parent: String::new(),
                    name: name.to_string(),
                    detail: summary,
                    status: ToolStatus::Denied,
                    result: stored_result(&detail),
                }));
                return detail;
            }
        };
        emit(ChatEvent::Tool(ToolActivity {
            id: id.to_string(),
            parent: String::new(),
            name: name.to_string(),
            detail: summary.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        }));
        if is_cancelled(request) {
            emit(ChatEvent::Tool(ToolActivity {
                id: id.to_string(),
                parent: String::new(),
                name: name.to_string(),
                detail: summary,
                status: ToolStatus::Denied,
                result: "Request cancelled".to_string(),
            }));
            return "Request cancelled".to_string();
        }
        if let Some(by) = vault_scope(&self.vault, || {
            auto_approved_rule(request.mode, name, &args, gated)
        }) {
            emit(ChatEvent::AutoApproved {
                tool: name.to_string(),
                detail: summary.clone(),
                by,
            });
        }
        let mut watched = Some(self.pipeline.watch(&tool));
        let mut edited = Vec::new();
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
                    execute_tool_traced(&root, request.mode, name, &args, selection.as_deref())
                })
            });
            let changed: Vec<String> = changes.iter().map(|change| change.path.clone()).collect();
            let undone = watched.take().and_then(|watched| watched.settle(&changed));
            if let Some(reverted) = &undone {
                changes.retain(|change| {
                    !reverted
                        .paths
                        .iter()
                        .any(|path| path.ends_with(&change.path))
                });
            }
            edited = edited_files(&root, name, &changes);
            absolute_changes(&self.root, &root, &mut changes);
            self.vault.scrub_changes(&mut changes);
            let (text, status) = match outcome {
                ToolOutcome::Done(text) => (
                    label_output(&self.root, &root, name, text),
                    ToolStatus::Done,
                ),
                ToolOutcome::Denied(text) => (text, ToolStatus::Denied),
                ToolOutcome::Error(text) => (text, ToolStatus::Error),
            };
            let (text, status) = match undone {
                Some(reverted) => (text + &reverted.note, ToolStatus::Error),
                None => (text, status),
            };
            for change in changes {
                emit(ChatEvent::FileChange(change));
            }
            (text, status)
        };
        if crate::mcp::runs_on_mcp(name)
            && let Some(reverted) = watched.and_then(|watched| watched.settle(&[]))
        {
            result.push_str(&reverted.note);
            status = ToolStatus::Error;
        }
        if let Some(report) = post_edit_errors(request.diagnostics.as_ref(), &edited) {
            result.push_str(&report);
        }
        // Everything hooks, the model, the transcript and the logs get from here on.
        result = self.vault.scrub(result);
        let outcome = Outcome {
            result: split_image_result(&result).0,
            failed: status == ToolStatus::Error,
        };
        if status != ToolStatus::Denied
            && let Some(report) = self.pipeline.settle(&tool, &outcome).checks
            // Appending to an image result would corrupt its data.
            && split_image_result(&result).1.is_none()
        {
            result = format!("{result}\n{report}");
        }
        emit(ChatEvent::Tool(ToolActivity {
            id: id.to_string(),
            parent: String::new(),
            name: name.to_string(),
            detail: summary,
            status,
            result: stored_result(split_image_result(&result).0),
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
        gate::finish_turn(&mut self.pipeline, request, emit)
    }

    /// The error of a turn that ran out of steps while a stop check still failed.
    pub(crate) fn unmet_stop(&self) -> Option<ProviderError> {
        gate::unmet_stop(&self.pipeline)
    }
}

/// Convert an OpenAI function definition (`{type:function, function:{name,description,parameters}}`)
/// into its function object. Returns `None` for shapes that carry no name.
pub(crate) fn function_object(def: &Value) -> Option<&Value> {
    def.get("function").filter(|function| function.is_object())
}
