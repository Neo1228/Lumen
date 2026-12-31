mod calls;
mod chat;
mod mcp;
mod steps;
mod totals;
mod wire;
use calls::{StepContext, parse_args, row_id, run_call, run_reads_together};
pub(crate) use chat::Chat;
pub(crate) use mcp::start_mcp;
use steps::run_steps;
use totals::Totals;
pub(crate) use wire::{Answer, PendingCall, Reply, Transport, Used, Wire};

use super::error::ToolError;
use crate::config::truncate_chars;
use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::http::Retries;
use crate::native::approval::{
    asks_first, edited_files, execute_tool_traced, plan_denial_detail, plan_denied,
    post_edit_errors, preview_for_call, request_approval, requires_approval,
};
use crate::native::context::{
    Limits, Repeat, RepeatGuard, chars, head_tail, is_context_overflow, trim_after_overflow,
};
use crate::native::defs::{approval_detail, tool_definitions_for, tool_summary};
use crate::native::fs_tools::ToolOutcome;
use crate::native::gate::{self, Gates};
use crate::native::roots::{absolute_changes, absolute_preview, label_output, root_for_call};
use crate::native::subagents::{Sibling, TaskCall, run_batch};
use crate::native::tool_json::parse_tool_arguments;
use crate::prefix::PrefixWatch;
use crate::types::{ChatEvent, ChatRequest, HarnessMode, ProviderError, ToolActivity};
use crate::wire::{Stop, emit_stop_notice, stop_message};
use lumen_common::ToolStatus;
use lumen_workspace::tool_pipeline::{Outcome, Pipeline, ToolCall};
use serde_json::{Value, json};

/// Model round trips (each may run tools) per user message unless `LUMEN_NATIVE_MAX_TURNS` says otherwise.
pub(crate) const DEFAULT_MAX_TURNS: usize = 50;

const MAX_TURNS_LIMIT: usize = 200;

/// Longest tool result kept in the transcript and replayed on later turns.
const TOOL_RESULT_KEEP_CHARS: usize = 2_000;

/// Bound a tool result for the persisted transcript; errors usually sit at the end.
pub(super) fn bounded_tool_result(text: &str) -> String {
    head_tail(text, TOOL_RESULT_KEEP_CHARS)
}

/// The provider's own web search: the user's setting, which `LUMEN_WEB_SEARCH` (`1` or `0`)
/// overrides and the administrator can forbid. It sends queries out and the provider bills it.
/// The command sandbox and Plan mode do not limit it, as they do not limit `web_fetch`.
pub(crate) fn web_search_enabled() -> bool {
    !super::routing::current().isolated
        && lumen_common::admin_policy::current()
            .check_web_search()
            .is_ok()
        && match lumen_common::proc::login_env::var("LUMEN_WEB_SEARCH").as_deref() {
            Ok("1") => true,
            Ok("0") => false,
            _ => lumen_common::web_search::load(&crate::config::lumen_data_dir()),
        }
}

/// `LUMEN_NATIVE_MAX_TURNS` (1..=200) or the default.
pub(crate) fn max_turns() -> usize {
    parse_max_turns(
        lumen_common::proc::login_env::var("LUMEN_NATIVE_MAX_TURNS")
            .ok()
            .as_deref(),
    )
}

pub(crate) fn parse_max_turns(raw: Option<&str>) -> usize {
    raw.and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|turns| (1..=MAX_TURNS_LIMIT).contains(turns))
        .unwrap_or(DEFAULT_MAX_TURNS)
}

/// Screenshots the model keeps after a cut; older ones only cost upload and context.
pub(crate) const KEEP_TOOL_IMAGES: usize = 2;
/// Screenshots that accumulate before the next cut. Dropping one on every turn would change the
/// request prefix every time and miss the provider's prompt cache; cutting in batches keeps the
/// prefix stable for several turns.
const PRUNE_AT_IMAGES: usize = 5;

/// How many of the oldest of `total` screenshots to drop now.
pub(crate) fn images_to_drop(total: usize) -> usize {
    if total >= PRUNE_AT_IMAGES {
        total - KEEP_TOOL_IMAGES
    } else {
        0
    }
}

pub(crate) fn send_native(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let transport = Transport {
        agent: agent.clone(),
        base: base.to_owned(),
        key: key.to_owned(),
        open: Chat::open,
    };
    drive(&transport, request, emit)
}

/// Run one request over a wire and report how it ended.
pub(crate) fn drive(
    transport: &Transport,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    drive_at(transport, request, emit, 0, None)
}

/// [`drive`] at a subagent depth.
pub(super) fn drive_at(
    transport: &Transport,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    depth: usize,
    // A subagent gets its link to the batch and the gates the turn started with.
    child: Option<(&Sibling, &std::sync::Arc<Gates>)>,
) -> Result<(), ProviderError> {
    check_cancel(request, emit)?;
    let sibling = child.map(|(sibling, _)| sibling);
    let root = if request.cwd.as_os_str().is_empty() {
        Err(ProviderError::Other(
            "working directory is empty".to_string(),
        ))
    } else {
        lumen_common::paths::canonicalize(&request.cwd).map_err(|source| ProviderError::Io {
            context: "could not resolve working directory",
            source,
        })
    };
    // A wire without tools works without a folder.
    let folder = root.as_deref().unwrap_or(&request.cwd);
    let mut wire = (transport.open)(transport.clone(), request, folder);
    let root = match root {
        Ok(root) => root,
        Err(_) if !wire.agentic() => request.cwd.clone(),
        Err(err) => return fail(emit, err),
    };
    let gates = match child {
        Some((_, gates)) => std::sync::Arc::clone(gates),
        None if request.side || !wire.agentic() || super::routing::current().isolated => {
            std::sync::Arc::default()
        }
        None => std::sync::Arc::new(Gates::load(&root, &request.extra_roots)),
    };

    let mut totals = Totals {
        live: sibling.is_some(),
        ..Totals::default()
    };
    // One vault per turn, shared with its subagents and overwritten when the turn ends.
    let vault = if depth == 0 {
        super::user_input::Vault::default()
    } else {
        super::user_input::current()
    };
    let ended = super::user_input::scope(&vault, || {
        run_steps(
            transport,
            wire.as_mut(),
            request,
            &root,
            depth,
            sibling,
            &gates,
            &mut totals,
            emit,
        )
    });
    // Every exit reports what was billed, and before the event that ends the turn.
    totals.emit(emit);
    match ended {
        Ok(text) => {
            emit(ChatEvent::Done { text });
            Ok(())
        }
        Err(ProviderError::Cancelled) => cancelled(emit),
        Err(err) => fail(emit, err),
    }
}
