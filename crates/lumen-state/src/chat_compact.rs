//! Context compaction: split what to summarize from what to keep, ask the active model for a
//! summary, and build the deterministic fallback when no model call is possible.
//!
//! The planning functions are pure so they can be unit tested without a provider. `summarize`
//! runs on a worker thread and forwards usage events; the caller updates the session on the UI
//! thread.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lumen_core::session::COMPACT_MARKER;
use lumen_provider::{
    ChatEvent, ChatMessage, ChatRequest, HarnessMode, ProviderRegistry, Role, input_budget,
};

use crate::chat_context::{replay_content, replayed_images, tool_activity_block};
use crate::model::{Msg, RoleKind, is_compact_summary};
use crate::util::shorten;

/// Most characters the summary prompt shows from one old message.
const SUMMARY_MESSAGE_CHARS: usize = 3_000;
/// Most characters of the old conversation sent to the summarizer, on top of the model budget.
const SUMMARY_MIN_CHARS: usize = 4_000;
/// Characters of the deterministic fallback summary.
const FALLBACK_SUMMARY_CHARS: usize = 6_000;
/// Recent share of the history budget kept uncompacted after an automatic compaction.
const AUTO_KEEP_NUM: usize = 3;
const AUTO_KEEP_DEN: usize = 5;

pub(crate) const SUMMARY_SYSTEM_PROMPT: &str = "You compact an earlier conversation for the coding agent Lumen. Write a concise, factual summary for continuing the work. Keep: the user's goals and preferences, decisions made, files read or changed with paths, commands run and their key results, errors and unresolved questions. Do not invent details, do not call tools, and reply with only the summary text.";

/// Which messages were removed into a summary and which stay in the session.
#[derive(Clone, Debug)]
pub(crate) struct CompactionPlan {
    /// Number of leading messages summarized.
    pub(crate) cut: usize,
    /// Copies of the summarized messages (oldest first).
    pub(crate) old: Vec<Msg>,
}

/// Messages that can be summarized: not an error row, not the rolling context marker or a
/// placeholder, and with something to say (text or tool activity).
fn summarizable(msg: &Msg) -> bool {
    if msg.error || is_pending_summary(msg) {
        return false;
    }
    if crate::chat_context::is_context_marker(msg) {
        return false;
    }
    !msg.text.trim().is_empty() || !msg.tools.is_empty()
}

/// Estimated token cost of one message as replayed (tool activity and images included), cut by
/// its shake mark when `shake` is set.
fn message_tokens(msg: &Msg, estimate: &dyn Fn(&str) -> usize, shake: bool) -> usize {
    estimate(&replay_content(msg, shake))
        .saturating_add(replayed_images(msg, shake).saturating_mul(1_024))
        .saturating_add(crate::chat_context::reasoning_tokens(msg, shake))
}

/// Plan a manual `/compact`: keep the newest four messages (aligned to a user turn when
/// possible) and summarize the rest. `None` when the session has too little to compact.
pub(crate) fn manual_plan(messages: &[Msg]) -> Option<CompactionPlan> {
    let start = crate::chat_context::live_start(messages);
    if messages.len() - start <= 6 {
        return None;
    }
    let mut cut = messages.len().saturating_sub(4);
    // Prefer starting the kept tail at a user message so no turn is split in half.
    while cut < messages.len() - 2 && messages[cut].role != RoleKind::User {
        cut += 1;
    }
    if cut == 0 || cut >= messages.len() {
        return None;
    }
    let old: Vec<Msg> = messages[start..cut]
        .iter()
        .filter(|msg| summarizable(msg))
        .cloned()
        .collect();
    if old.is_empty() {
        return None;
    }
    Some(CompactionPlan { cut, old })
}

/// Plan an automatic compaction when the replayable conversation exceeds `budget_tokens`.
/// Keeps the newest turns up to [`AUTO_KEEP_NUM`]/[`AUTO_KEEP_DEN`] of the budget and summarizes
/// everything older. `None` when the conversation already fits or there is nothing to remove.
#[cfg(test)]
pub(crate) fn auto_plan(
    messages: &[Msg],
    budget_tokens: usize,
    estimate: &dyn Fn(&str) -> usize,
) -> Option<CompactionPlan> {
    auto_plan_for(messages, budget_tokens, estimate, true)
}

/// [`auto_plan`] for a provider that ignores shake marks when `shake` is false.
pub(crate) fn auto_plan_for(
    messages: &[Msg],
    budget_tokens: usize,
    estimate: &dyn Fn(&str) -> usize,
    shake: bool,
) -> Option<CompactionPlan> {
    let start = crate::chat_context::live_start(messages);
    if messages.len() - start <= 2 || budget_tokens == 0 {
        return None;
    }
    let total: usize = messages[start..]
        .iter()
        .map(|msg| message_tokens(msg, estimate, shake))
        .sum();
    if total <= budget_tokens {
        return None;
    }
    let keep_budget = (budget_tokens * AUTO_KEEP_NUM / AUTO_KEEP_DEN).max(512);
    // Candidate cuts are user messages (turn starts). Walk from the newest user turn backwards
    // and take the earliest tail that still fits the keep budget.
    let candidates: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(index, msg)| *index > start && msg.role == RoleKind::User && summarizable(msg))
        .map(|(index, _)| index)
        .collect();
    let mut chosen = candidates.last().copied();
    for &index in &candidates {
        let tail: usize = messages[index..]
            .iter()
            .map(|msg| message_tokens(msg, estimate, shake))
            .sum();
        if tail <= keep_budget {
            chosen = Some(index);
            break;
        }
    }
    let cut = chosen?;
    if cut == 0 || cut >= messages.len() {
        return None;
    }
    let old: Vec<Msg> = messages[start..cut]
        .iter()
        .filter(|msg| summarizable(msg))
        .cloned()
        .collect();
    if old.is_empty() {
        return None;
    }
    Some(CompactionPlan { cut, old })
}

/// Render the old messages for the summarizer, bounded to the model's input budget.
pub(crate) fn summary_transcript(old: &[Msg], provider: &str, model: &str) -> String {
    let window = lumen_provider::context_window(provider, model);
    let budget = input_budget(window).saturating_sub(512);
    let per_message_budget = if old.is_empty() {
        0
    } else {
        let total_chars = budget.saturating_mul(3);
        (total_chars / old.len()).clamp(200, SUMMARY_MESSAGE_CHARS)
    };
    let mut out = String::new();
    let max_chars = budget.saturating_mul(4).max(SUMMARY_MIN_CHARS);
    let mut included = 0usize;
    for msg in old {
        let who = match msg.role {
            RoleKind::User => "User",
            RoleKind::Assistant => "Assistant",
            RoleKind::System if is_compact_summary(&msg.text) => "Earlier summary",
            RoleKind::System => "System",
        };
        let tool_block = if msg.tools.is_empty() {
            String::new()
        } else {
            tool_activity_block(&msg.tools)
        };
        // What was sent, `@file` contents included: that is what the summary replaces.
        let text = msg.attached.as_deref().unwrap_or(&msg.text).trim();
        if text.is_empty() && tool_block.is_empty() {
            continue;
        }
        let cap = per_message_budget.min(SUMMARY_MESSAGE_CHARS);
        let tool_len = tool_block.chars().count();
        let text_cap = cap.saturating_sub(tool_len).max(80);
        let text_total = text.chars().count();
        let mut body = if text_total > text_cap {
            format!(
                "{} … [{} characters truncated]",
                text.chars().take(text_cap).collect::<String>(),
                text_total - text_cap
            )
        } else {
            text.to_owned()
        };
        if !tool_block.is_empty() {
            body.push_str(&tool_block);
        }
        let body_total = body.chars().count();
        let body = if body_total > cap {
            format!(
                "{} … [{} characters truncated]",
                body.chars().take(cap).collect::<String>(),
                body_total - cap
            )
        } else {
            body
        };
        let entry = format!("{who}:\n{body}\n\n");
        if out.len() + entry.len() > max_chars {
            let remaining = old.len().saturating_sub(included);
            out.push_str(&format!(
                "[{remaining} earlier messages omitted from the summary input]\n"
            ));
            break;
        }
        out.push_str(&entry);
        included += 1;
    }
    // Trim to the token budget as a second guard (character estimate can undershoot code/CJK).
    let max_tokens = budget;
    if lumen_provider::estimate_tokens(provider, model, &out) > max_tokens {
        let mut lo = 0usize;
        let mut hi = out.chars().count();
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let head: String = out.chars().take(mid).collect();
            if lumen_provider::estimate_tokens(provider, model, &head) <= max_tokens {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let mut head: String = out.chars().take(lo).collect();
        head.push_str("\n… [summary input truncated]");
        out = head;
    }
    out
}

/// The request that asks `provider/model` for a summary of `old`.
#[allow(
    clippy::too_many_arguments,
    reason = "the request fields mirror `ChatRequest` for one focused summary call"
)]
pub(crate) fn summary_request(
    provider: &str,
    model: &str,
    effort: lumen_provider::Effort,
    cwd: &std::path::Path,
    old: &[Msg],
    focus: &str,
    cancel: Arc<AtomicBool>,
) -> ChatRequest {
    let mut transcript = summary_transcript(old, provider, model);
    if !focus.trim().is_empty() {
        transcript.push_str("\nSummary focus from the user: ");
        transcript.push_str(focus.trim());
    }
    ChatRequest {
        provider: provider.to_owned(),
        model: model.to_owned(),
        effort,
        mode: HarnessMode::Plan,
        cwd: cwd.to_path_buf(),
        extra_roots: Vec::new(),
        system: SUMMARY_SYSTEM_PROMPT.to_owned(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: transcript,
            images: Vec::new(),
            rounds: Vec::new(),
        }],
        cancel,
        approval: None,
        mcp_servers: Vec::new(),
        budget: Default::default(),
        agent_session: None,
        diagnostics: None,
        side: true,
        env: Default::default(),
    }
}

/// Result of a model summary call: text and the usage that should be billed to the session.
#[derive(Clone, Debug, Default)]
pub(crate) struct SummaryOutcome {
    pub(crate) text: String,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) cached_input_tokens: u64,
    pub(crate) cost_usd: f64,
    /// What each model asked spent, the failed cheaper attempt included.
    pub(crate) spend: Vec<ModelSpend>,
}

/// One model's share of a side request.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ModelSpend {
    pub(crate) model: String,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) cached_input_tokens: u64,
    pub(crate) cost_usd: f64,
}

/// Ask for a summary, on the cheaper `side_model` first when one is given and offered by the
/// request's provider; the request's own model answers if the cheaper one fails or says nothing.
pub(crate) fn summarize_routed(
    providers: &ProviderRegistry,
    request: &ChatRequest,
    side_model: Option<&str>,
    emit: Option<&mut dyn FnMut(ChatEvent)>,
) -> Result<SummaryOutcome, String> {
    summarize_spending(providers, request, side_model, emit, &mut Vec::new())
}

/// [`summarize_routed`] that also returns what was billed, which a failed, empty or cancelled
/// summary still owes.
pub(crate) fn summarize_billed(
    providers: &ProviderRegistry,
    request: &ChatRequest,
    side_model: Option<&str>,
) -> (Result<SummaryOutcome, String>, SummaryOutcome) {
    let mut spend = Vec::new();
    let result = summarize_spending(providers, request, side_model, None, &mut spend);
    (result, billed(&spend))
}

/// The usage of every attempt in `spend`, without a text.
fn billed(spend: &[ModelSpend]) -> SummaryOutcome {
    let mut total = SummaryOutcome::default();
    for used in spend {
        total.input_tokens = total.input_tokens.saturating_add(used.input_tokens);
        total.output_tokens = total.output_tokens.saturating_add(used.output_tokens);
        total.cached_input_tokens = total
            .cached_input_tokens
            .saturating_add(used.cached_input_tokens);
        total.cost_usd += used.cost_usd;
    }
    total.spend = spend.to_vec();
    total
}

fn summarize_spending(
    providers: &ProviderRegistry,
    request: &ChatRequest,
    side_model: Option<&str>,
    mut emit: Option<&mut dyn FnMut(ChatEvent)>,
    spend: &mut Vec<ModelSpend>,
) -> Result<SummaryOutcome, String> {
    let cheap = side_model.filter(|model| {
        *model != request.model
            && providers
                .find(&request.provider, model)
                .is_some_and(|spec| spec.available)
    });
    let Some(cheap) = cheap else {
        return attempt(providers, request, false, emit, spend);
    };
    let mut routed = request.clone();
    cheap.clone_into(&mut routed.model);
    let forward = emit
        .as_mut()
        .map(|emit| &mut **emit as &mut dyn FnMut(ChatEvent));
    let first = attempt(providers, &routed, true, forward, spend);
    if first.is_ok() || request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
        return first;
    }
    attempt(providers, request, false, emit, spend)
}

/// Call the request's model for a summary. Usage events are forwarded through `emit` when given,
/// as [`ChatEvent::RoutedUsage`] when `routed`. `spend` collects what every attempt cost.
fn attempt(
    providers: &ProviderRegistry,
    request: &ChatRequest,
    routed: bool,
    mut emit: Option<&mut dyn FnMut(ChatEvent)>,
    spend: &mut Vec<ModelSpend>,
) -> Result<SummaryOutcome, String> {
    let mut outcome = SummaryOutcome::default();
    let mut used = ModelSpend {
        model: request.model.clone(),
        ..ModelSpend::default()
    };
    let mut done_text = String::new();
    let mut error: Option<String> = None;
    {
        let mut collect = |event: ChatEvent| match event {
            ChatEvent::Delta(delta) => outcome.text.push_str(&delta),
            ChatEvent::Done { text } => done_text = text,
            ChatEvent::Error(message) => {
                if error.is_none() {
                    error = Some(message.message);
                }
            }
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => {
                used.input_tokens = used.input_tokens.saturating_add(input_tokens);
                used.output_tokens = used.output_tokens.saturating_add(output_tokens);
                used.cached_input_tokens =
                    used.cached_input_tokens.saturating_add(cached_input_tokens);
                used.cost_usd += if cost_usd > 0.0 {
                    cost_usd
                } else {
                    providers
                        .find(&request.provider, &request.model)
                        .map_or(0.0, |spec| {
                            spec.model_info().pricing.cost_usd(
                                input_tokens,
                                cached_input_tokens,
                                output_tokens,
                            )
                        })
                };
                if let Some(emit) = emit.as_deref_mut() {
                    emit(if routed {
                        ChatEvent::RoutedUsage {
                            model: request.model.clone(),
                            purpose: lumen_provider::Purpose::Compaction,
                            input_tokens,
                            output_tokens,
                            cached_input_tokens,
                            cost_usd,
                        }
                    } else {
                        ChatEvent::Usage {
                            input_tokens,
                            output_tokens,
                            cached_input_tokens,
                            cost_usd,
                        }
                    });
                }
            }
            ChatEvent::CacheWrite { tokens } => {
                if let Some(emit) = emit.as_deref_mut() {
                    emit(ChatEvent::CacheWrite { tokens });
                }
            }
            _ => {}
        };
        let result = providers.send(request, &mut collect);
        if result.is_err() && error.is_none() {
            error = Some("compaction request failed".to_string());
        }
    }
    if used.input_tokens > 0 || used.output_tokens > 0 || used.cost_usd > 0.0 {
        spend.push(used);
    }
    let total = billed(spend);
    outcome.input_tokens = total.input_tokens;
    outcome.output_tokens = total.output_tokens;
    outcome.cached_input_tokens = total.cached_input_tokens;
    outcome.cost_usd = total.cost_usd;
    outcome.spend = total.spend;
    if request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("cancelled".to_string());
    }
    if let Some(message) = error {
        return Err(message);
    }
    if outcome.text.trim().is_empty() {
        outcome.text = done_text;
    }
    if outcome.text.trim().is_empty() {
        return Err("the model returned an empty summary".to_string());
    }
    outcome.text = outcome.text.trim().to_owned();
    Ok(outcome)
}

/// Deterministic fallback summary used when the model is unavailable or fails.
pub(crate) fn local_summary(old: &[Msg], focus: &str) -> String {
    let mut summary = String::from(COMPACT_MARKER);
    summary.push('\n');
    if !focus.trim().is_empty() {
        summary.push_str("Focus: ");
        summary.push_str(focus.trim());
        summary.push('\n');
    }
    for msg in old {
        if msg.error {
            continue;
        }
        let who = match msg.role {
            RoleKind::User => "User",
            RoleKind::Assistant => "Assistant",
            RoleKind::System => "System",
        };
        let mut line = msg.text.replace('\n', " ");
        if !msg.tools.is_empty() {
            let names: Vec<&str> = msg.tools.iter().map(|tool| tool.name.as_str()).collect();
            line.push_str(&format!(" [tools: {}]", names.join(", ")));
        }
        let mut bounded = shorten(&line, 180);
        if bounded.chars().count() > 180 {
            bounded = format!("{}…", bounded.chars().take(180).collect::<String>());
        }
        let entry = format!("- {who}: {bounded}\n");
        if summary.len() + entry.len() > FALLBACK_SUMMARY_CHARS {
            summary.push_str("- … earlier messages omitted\n");
            break;
        }
        summary.push_str(&entry);
    }
    summary
}

/// Wrap a model summary with the pinned compaction marker.
pub(crate) fn pinned_summary(summary: &str) -> String {
    let body = summary.trim();
    if is_compact_summary(body) {
        body.to_owned()
    } else {
        format!("{COMPACT_MARKER}\n{body}")
    }
}

/// Placeholder shown in the transcript while the summary is being produced.
pub(crate) fn pending_summary(removed: usize) -> String {
    let noun = if removed == 1 { "message" } else { "messages" };
    format!("{COMPACT_MARKER}\nCompacting {removed} earlier {noun}…")
}

/// True when a transcript message is the pending compaction placeholder: exactly what
/// [`pending_summary`] writes. A finished summary may well say "Compacting" itself.
pub(crate) fn is_pending_summary(msg: &Msg) -> bool {
    msg.role == RoleKind::System
        && is_compact_summary(&msg.text)
        && msg
            .text
            .split_once('\n')
            .and_then(|(_, body)| body.strip_prefix("Compacting "))
            .is_some_and(|rest| {
                let after = rest.trim_start_matches(|ch: char| ch.is_ascii_digit());
                after.len() < rest.len()
                    && matches!(after, " earlier message…" | " earlier messages…")
            })
}

/// The placeholder a result belongs to: the newest one.
pub(crate) fn pending_at(messages: &[Msg]) -> Option<usize> {
    messages.iter().rposition(is_pending_summary)
}

/// Turn every placeholder that no compaction will fill into a note. The row stays where it is,
/// since a running turn and the checkpoints are keyed by message index. True when any was one.
pub(crate) fn retire_pending(messages: &mut [Msg]) -> bool {
    let mut any = false;
    for msg in messages.iter_mut().filter(|msg| is_pending_summary(msg)) {
        msg.text = lumen_i18n::tr("shake.compaction_unfinished");
        any = true;
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ToolNote;

    fn convo(sizes: &[usize]) -> Vec<Msg> {
        sizes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let text = "x".repeat(*n);
                if i % 2 == 0 {
                    Msg::user(text)
                } else {
                    Msg::assistant(text)
                }
            })
            .collect()
    }

    #[test]
    fn manual_plan_keeps_the_recent_tail_and_refuses_short_sessions() {
        assert!(manual_plan(&convo(&[20; 6])).is_none());
        let messages = convo(&[100; 12]);
        let plan = manual_plan(&messages).expect("plan");
        assert_eq!(plan.cut, 8);
        assert_eq!(plan.old.len(), 8);
        assert_eq!(plan.cut, messages.len() - 4);
    }

    #[test]
    fn auto_plan_triggers_only_over_budget_and_keeps_a_useful_tail() {
        let messages = convo(&[400; 10]);
        let estimate = |text: &str| text.len().div_ceil(4);
        let total: usize = messages.iter().map(|m| estimate(&m.text)).sum();
        assert!(auto_plan(&messages, total + 100, &estimate).is_none());
        let plan = auto_plan(&messages, total / 2, &estimate).expect("plan");
        assert!(plan.cut > 0 && plan.cut < messages.len());
        assert_eq!(
            messages[plan.cut].role,
            RoleKind::User,
            "tail starts at a turn"
        );
        assert!(!plan.old.is_empty());
    }

    #[test]
    fn images_count_toward_the_budget_that_starts_a_compaction() {
        let mut messages = convo(&[40; 12]);
        for msg in messages.iter_mut().step_by(2) {
            msg.images = vec![crate::model::MsgImage {
                name: "shot.png".into(),
                media_type: "image/png".into(),
                sha256: "a".repeat(64),
                bytes: 1,
            }];
        }
        let estimate = |text: &str| text.len().div_ceil(4);
        // The text alone fits many times over; the six images do not.
        assert!(auto_plan(&messages, 3_000, &estimate).is_some());
    }

    #[test]
    fn summary_transcript_is_bounded_and_includes_tool_activity() {
        let mut messages = convo(&[20_000; 4]);
        messages[1].tools.push(ToolNote {
            id: String::new(),
            parent: String::new(),
            name: "read_file".into(),
            detail: "src/big.rs".into(),
            status: "done".into(),
            result: "y".repeat(2_000),
        });
        let transcript = summary_transcript(
            &messages,
            "lumen-native",
            "deepseek/deepseek-v4.1-flash-eco",
        );
        assert!(transcript.len() > 100);
        assert!(
            transcript.contains("characters truncated")
                || transcript.contains("summary input truncated")
        );
        assert!(
            lumen_provider::estimate_tokens(
                "lumen-native",
                "deepseek/deepseek-v4.1-flash-eco",
                &transcript
            ) <= input_budget(128_000)
        );
        assert!(transcript.contains("[Tool activity from this turn"));
    }
}
