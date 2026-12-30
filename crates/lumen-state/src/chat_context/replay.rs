use super::*;
use lumen_core::session::ToolRound;

/// The earlier conversation a request carries.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Context {
    pub(crate) history: Vec<ChatMessage>,
    /// Messages that did not fit the budget (oldest first); never counts a compaction summary,
    /// which is always kept.
    pub(crate) omitted: usize,
    /// Index in `messages` of the oldest kept message after the summaries (where the transcript
    /// note goes); `messages.len()` when nothing is kept.
    pub(crate) first_kept: usize,
    /// Estimated tokens of `history` (tool activity included).
    pub(crate) used_tokens: usize,
    /// What `history` cuts from recorded calls, to store before it is sent.
    pub(crate) spills: Vec<ShakenRow>,
}

/// Bytes of one turn's recorded arguments and results a request carries in full, about 40k
/// tokens: what the tool loop itself keeps. Older calls of a larger turn name the stored text.
pub(super) const TURN_CALL_BYTES: usize = 160_000;

/// Truncate `text` to `max_chars` characters, appending the omitted count so the model knows a
/// result was cut.
pub(super) fn truncate_with_note(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_owned();
    }
    let head = lumen_common::text::prefix_chars(text, max_chars);
    format!("{head} ... [{} characters truncated]", total - max_chars)
}

/// Characters of the tool names listed for the calls a replayed block leaves out.
pub(super) const TOOL_REPLAY_OMITTED_CHARS: usize = 200;

/// One replayed line of a tool call.
pub(super) fn tool_activity_line(tool: &ToolNote) -> String {
    let result = if tool.result.trim().is_empty() {
        "(no result recorded)".to_string()
    } else {
        lumen_provider::head_tail(tool.result.trim(), TOOL_REPLAY_RESULT_CHARS)
    };
    let detail = if tool.detail.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", truncate_with_note(tool.detail.trim(), 160))
    };
    format!(
        "- {}{} [{}]: {}\n",
        tool.name,
        detail,
        tool.status,
        result.replace('\n', " "),
    )
}

/// Bounded transcript of the tool calls and results of one assistant message, replayed in later
/// turns so the model can see what it already ran. The newest calls are kept, printed in call
/// order; older ones that do not fit are named in one leading line.
pub(crate) fn tool_activity_block(tools: &[ToolNote]) -> String {
    // A subagent's own steps are not the model's: its report is the call's result.
    let calls: Vec<&ToolNote> = tools.iter().filter(|tool| tool.parent.is_empty()).collect();
    let mut lines: Vec<String> = Vec::new();
    let mut used = 0usize;
    for tool in calls.iter().rev().take(TOOL_REPLAY_MAX_TOOLS) {
        let mut line = tool_activity_line(tool);
        if used + line.len() > TOOL_REPLAY_BLOCK_CHARS {
            if !lines.is_empty() {
                break;
            }
            // The newest call is always shown, cut to the block's size.
            line = truncate_with_note(&line, TOOL_REPLAY_BLOCK_CHARS / 4);
            line.push('\n');
        }
        used += line.len();
        lines.push(line);
    }
    if lines.is_empty() {
        return String::new();
    }
    let omitted = calls.len() - lines.len();
    let mut out = String::new();
    if omitted > 0 {
        let names: Vec<&str> = calls[..omitted]
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        out.push_str(&format!(
            "- {omitted} earlier calls omitted: {}\n",
            truncate_with_note(&names.join(", "), TOOL_REPLAY_OMITTED_CHARS)
        ));
    }
    out.extend(lines.into_iter().rev());
    format!("\n\n[Tool activity from this turn (results may be truncated)]\n{out}[/Tool activity]")
}

/// The rolling transcript note for `omitted` messages. [`Msg::omitted`] marks it, so nothing
/// reads its wording.
pub(crate) fn marker_message(omitted: usize) -> Msg {
    let mut msg = Msg::system(lumen_i18n::tr_with(
        "korean.msg.earlier_do_not_fit_the_context_window_an",
        &[("omitted", &omitted)],
    ));
    msg.omitted = u64::try_from(omitted).unwrap_or(u64::MAX);
    msg
}

/// True for the rolling note, including one saved before it carried [`Msg::omitted`].
pub(crate) fn is_context_marker(msg: &Msg) -> bool {
    msg.role == RoleKind::System && (msg.omitted > 0 || msg.text.starts_with(LEGACY_MARKER_PREFIX))
}

/// [`build_context_for_model`] that also replays each message's stored images through `images_of`.
pub(crate) fn build_context_for_model_with_images(
    messages: &[Msg],
    budget_tokens: usize,
    provider: &str,
    model: &str,
    images_of: &dyn Fn(&Msg) -> Vec<ImageAttachment>,
) -> Context {
    build_context_with(
        messages,
        budget_tokens,
        applies_shake(provider),
        &|text| estimate_tokens_for_model(provider, model, text),
        images_of,
    )
}

/// Where the part of a transcript that is still sent begins: the newest compaction summary.
/// Earlier rows stay in the chat for reading only.
pub(crate) fn live_start(messages: &[Msg]) -> usize {
    messages.iter().rposition(is_live_summary).unwrap_or(0)
}

/// A compaction summary that stands for the rows before it. The placeholder of one still running
/// does not: until it is filled, everything before it is still sent. So a compaction that is
/// stopped, killed or copied by a fork never hides history.
pub(crate) fn is_live_summary(msg: &Msg) -> bool {
    msg.role == RoleKind::System
        && is_compact_summary(&msg.text)
        && !crate::chat_compact::is_pending_summary(msg)
}

/// Providers whose requests leave out what a message's [`ShakeMark`] names: the ones Lumen
/// builds every request of, with a `read_file` to get it back. Elsewhere marks are ignored.
pub(crate) fn applies_shake(provider: &str) -> bool {
    lumen_provider::provider_traits(provider).applies_shake
}

/// What a non-error transcript message sends the model, as one text for counting: attachments and
/// tool activity included, cut as its mark says when `shake` is set.
pub(crate) fn replay_content(msg: &Msg, shake: bool) -> String {
    let (mut content, rounds) = replay_parts(msg, shake);
    for round in &rounds {
        content.push_str(&round.text);
        for call in &round.calls {
            for part in [&call.name, &call.arguments, &call.result] {
                content.push('\n');
                content.push_str(part);
            }
        }
    }
    content
}

/// The reply without the text its rounds already carry.
fn closing_reply<'a>(text: &'a str, rounds: &[ToolRound]) -> &'a str {
    rounds
        .iter()
        .filter(|round| !round.text.is_empty())
        .fold(text, |rest, round| {
            rest.trim_start_matches('\n')
                .strip_prefix(round.text.as_str())
                .unwrap_or(rest)
        })
        .trim_start_matches('\n')
}

/// What a message sends: its text and, where `shake` says Lumen builds the request and the
/// reply's calls were recorded, the calls as structured rounds. Elsewhere the calls are part of
/// the text, and no rounds come back.
pub(crate) fn replay_parts(msg: &Msg, shake: bool) -> (String, Vec<ToolRound>) {
    let mark = if shake {
        msg.shake
    } else {
        ShakeMark::default()
    };
    let structured = shake && !msg.rounds.is_empty();
    let mut content = match (structured, mark.blocks_over as usize) {
        // A reply's rounds carry the text it said before its calls.
        (true, 0) => closing_reply(&msg.text, &msg.rounds).to_owned(),
        (true, min) => {
            let id = &lumen_provider::spill::id_of;
            shake::shake_blocks(closing_reply(&msg.text, &msg.rounds), min, id).0
        }
        (false, 0) => msg.attached.as_deref().unwrap_or(&msg.text).to_owned(),
        (false, min) => cut_prompt(msg, min).0,
    };
    // Calls no round holds (the turn ended inside one) are listed in the text.
    let tools = if structured {
        msg.unrecorded_tools()
    } else {
        &msg.tools
    };
    if !tools.is_empty() {
        let full = tool_activity_block(tools);
        let short = mark.tools.then(|| {
            let id = lumen_provider::spill::id_of(&shake::tool_spill_text(tools));
            shake::tool_placeholder(tools, &id)
        });
        match short {
            // A block of one short call is smaller than its stand-in.
            Some(short) if short.len() < full.len() => content.push_str(&short),
            _ => content.push_str(&full),
        }
    }
    if mark.images {
        for image in &msg.images {
            if !content.is_empty() {
                content.push('\n');
            }
            content.push_str(&shake::image_note(image));
        }
    }
    let rounds = match structured {
        true if mark.tools => shake::shake_rounds(&msg.rounds, &lumen_provider::spill::id_of).0,
        true => shake::cap_rounds(&msg.rounds, TURN_CALL_BYTES, &lumen_provider::spill::id_of).0,
        false => Vec::new(),
    };
    (content, rounds)
}

/// The prompt of `msg` with its blocks of at least `min_bytes` cut, and the texts replaced.
/// Attached files keep no line, so a request reads the same before and after they leave the
/// session.
pub(crate) fn cut_prompt(msg: &Msg, min_bytes: usize) -> (String, Vec<String>) {
    let id = &lumen_provider::spill::id_of;
    match &msg.attached {
        Some(sent) => shake::detach_attachments(sent, &msg.text, min_bytes, min_bytes, id),
        None => shake::shake_blocks(&msg.text, min_bytes, id),
    }
}

/// Images of `msg` a request still carries.
pub(crate) fn replayed_images(msg: &Msg, shake: bool) -> usize {
    if shake && msg.shake.images {
        0
    } else {
        msg.images.len()
    }
}

/// One message a request sends shaken: the texts it names by `shake:` id, what it sends, and
/// what it sends instead when one of those texts cannot be stored.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ShakenRow {
    pub(crate) texts: Vec<String>,
    /// Ids of texts stored when attached files left the session; only the store holds them.
    pub(crate) refs: Vec<String>,
    pub(crate) sent: (String, Vec<ToolRound>),
    pub(crate) whole: (String, Vec<ToolRound>),
}

/// The texts a request built from `messages` names by `shake:` id, so they can be stored before
/// it is sent. Stored texts are collected after a while: each turn writes the ones it names.
pub(crate) fn shaken_rows(messages: &[Msg]) -> Vec<ShakenRow> {
    let mut rows = Vec::new();
    for msg in messages.iter().skip(live_start(messages)) {
        let mut refs: Vec<String> = msg
            .rounds
            .iter()
            .flat_map(|round| &round.calls)
            .flat_map(|call| {
                let mut ids = shake::stored_ids(&call.result);
                ids.extend(shake::stored_ids(&call.arguments));
                ids
            })
            .collect();
        if msg.error || (msg.shake.is_none() && msg.attached_ref.is_none() && refs.is_empty()) {
            continue;
        }
        if let Some(id) = &msg.attached_ref {
            refs.push(id.clone());
            refs.extend(shake::stored_ids(
                msg.attached.as_deref().unwrap_or_default(),
            ));
        }
        let mut texts = Vec::new();
        if msg.shake.blocks_over > 0 {
            texts.extend(cut_prompt(msg, msg.shake.blocks_over as usize).1);
        }
        if msg.shake.tools {
            texts.extend(shake::shake_rounds(&msg.rounds, &lumen_provider::spill::id_of).1);
            if !msg.unrecorded_tools().is_empty() {
                texts.push(shake::tool_spill_text(msg.unrecorded_tools()));
            }
        }
        if texts.is_empty() && refs.is_empty() {
            continue;
        }
        // Images stay left out either way: their note names no stored text.
        let mut unshaken = msg.clone();
        unshaken.shake = ShakeMark {
            images: msg.shake.images,
            ..ShakeMark::default()
        };
        rows.push(ShakenRow {
            texts,
            refs,
            sent: replay_parts(msg, true),
            whole: replay_parts(&unshaken, true),
        });
    }
    rows
}

/// Estimated tokens of the encrypted reasoning a message sends with its calls, which
/// [`replay_content`] leaves out: the blob is base64 of about four bytes per token.
pub(crate) fn reasoning_tokens(msg: &Msg, shake: bool) -> usize {
    if !shake {
        return 0;
    }
    msg.rounds
        .iter()
        .flat_map(|round| &round.reasoning)
        .filter_map(|item| item["encrypted_content"].as_str())
        .map(|blob| blob.len() * 3 / 16)
        .sum()
}

/// Estimated tokens of all replayable history for `(provider, model)`.
pub(crate) fn estimate_messages_for_model(messages: &[Msg], provider: &str, model: &str) -> usize {
    let shake = applies_shake(provider);
    messages
        .iter()
        .skip(live_start(messages))
        .filter(|msg| !msg.error)
        .filter(|msg| match msg.role {
            RoleKind::User => true,
            RoleKind::Assistant => !msg.text.trim().is_empty() || !msg.tools.is_empty(),
            RoleKind::System => is_live_summary(msg),
        })
        .map(|msg| {
            estimate_tokens_for_model(provider, model, &replay_content(msg, shake))
                .saturating_add(replayed_images(msg, shake).saturating_mul(1_024))
                .saturating_add(reasoning_tokens(msg, shake))
        })
        .sum()
}

pub(super) fn build_context_with(
    messages: &[Msg],
    budget_tokens: usize,
    shake: bool,
    estimate: &dyn Fn(&str) -> usize,
    images_of: &dyn Fn(&Msg) -> Vec<ImageAttachment>,
) -> Context {
    let mut eligible: Vec<(usize, &Msg, Role)> = Vec::new();
    for (index, msg) in messages.iter().enumerate().skip(live_start(messages)) {
        // Failed turns carry UI error copy, not model text; replaying them would feed the error
        // sentence back as if the assistant had said it.
        if msg.error {
            continue;
        }
        let role = match msg.role {
            RoleKind::User => Role::User,
            RoleKind::Assistant if !msg.text.trim().is_empty() || !msg.tools.is_empty() => {
                Role::Assistant
            }
            RoleKind::System if is_live_summary(msg) => Role::System,
            _ => continue,
        };
        eligible.push((index, msg, role));
    }
    let content_of = |msg: &Msg| replay_content(msg, shake);
    let images_cost = |msg: &Msg| replayed_images(msg, shake).saturating_mul(1_024);
    let pinned_cost: usize = eligible
        .iter()
        .filter(|(_, _, role)| *role == Role::System)
        .map(|(_, msg, _)| estimate(&msg.text))
        .sum();
    let mut remaining = budget_tokens.saturating_sub(pinned_cost);
    // Summaries are always kept; the rest is filled newest first until the budget is spent.
    let mut keep: Vec<bool> = eligible
        .iter()
        .map(|(_, _, role)| *role == Role::System)
        .collect();
    let mut kept_any = false;
    // A newest message that is too long for the window and already failed, cut to fit.
    let mut cut: Option<(usize, String, bool)> = None;
    // Replies whose recorded calls give up their results so they do not push out the rest.
    let mut trimmed: Vec<usize> = Vec::new();
    for (slot, (index, msg, role)) in eligible.iter().enumerate().rev() {
        if *role == Role::System {
            continue;
        }
        let whole = |msg: &Msg| {
            estimate(&content_of(msg))
                .saturating_add(images_cost(msg))
                .saturating_add(reasoning_tokens(msg, shake))
        };
        let mut cost = whole(msg);
        if shake && !msg.rounds.is_empty() && (cost > budget_tokens / 2 || cost > remaining) {
            cost = whole(&without_results(msg));
            trimmed.push(slot);
        }
        // The newest message always goes, however long; older ones only while they fit.
        if cost > remaining && kept_any {
            // The window is contiguous: nothing older leapfrogs a dropped message.
            break;
        }
        if cost > remaining && turn_failed(messages, *index) {
            // Sending it whole would fail this turn the same way.
            let images = images_cost(msg) <= remaining / 2;
            let room = remaining.saturating_sub(if images { images_cost(msg) } else { 0 });
            let short = cut_to(&content_of(msg), room, estimate);
            cost = estimate(&short).saturating_add(if images { images_cost(msg) } else { 0 });
            cut = Some((slot, short, images));
        }
        remaining = remaining.saturating_sub(cost);
        keep[slot] = true;
        kept_any = true;
    }
    let mut context = Context {
        first_kept: messages.len(),
        ..Context::default()
    };
    for (slot, (index, msg, role)) in eligible.iter().enumerate() {
        if !keep[slot] {
            context.omitted += 1;
            continue;
        }
        if *role != Role::System {
            context.first_kept = context.first_kept.min(*index);
        }
        let (content, rounds, images, counted) = match &cut {
            Some((at, short, images)) if *at == slot => {
                (short.clone(), Vec::new(), *images, estimate(short))
            }
            _ => {
                let short = trimmed.contains(&slot).then(|| without_results(msg));
                let sent = short.as_ref().unwrap_or(msg);
                let (content, rounds) = replay_parts(sent, shake);
                let counted = estimate(&content_of(sent)) + reasoning_tokens(sent, shake);
                if shake && !msg.rounds.is_empty() {
                    context
                        .spills
                        .extend(cut_calls(msg, short.is_some(), (&content, &rounds)));
                }
                (content, rounds, true, counted)
            }
        };
        context.used_tokens = context
            .used_tokens
            .saturating_add(counted.saturating_add(if images { images_cost(msg) } else { 0 }));
        context.history.push(ChatMessage {
            role: *role,
            content,
            rounds,
            images: if images && *role == Role::User && replayed_images(msg, shake) > 0 {
                images_of(msg)
            } else {
                Vec::new()
            },
        });
    }
    context
}

/// `msg` as a shake of its tool results leaves it.
fn without_results(msg: &Msg) -> Msg {
    let mut short = msg.clone();
    short.shake.tools = true;
    short
}

/// The row that stores what a request cuts from the recorded calls of `msg` without a mark:
/// all their long texts when `trimmed`, else those over [`TURN_CALL_BYTES`].
fn cut_calls(msg: &Msg, trimmed: bool, sent: (&str, &[ToolRound])) -> Option<ShakenRow> {
    if msg.shake.tools {
        return None;
    }
    let id = &lumen_provider::spill::id_of;
    let texts = if trimmed {
        shake::shake_rounds(&msg.rounds, id).1
    } else {
        shake::cap_rounds(&msg.rounds, TURN_CALL_BYTES, id).1
    };
    if texts.is_empty() {
        return None;
    }
    // When a text cannot be stored, the calls go whole.
    let (content, _) = replay_parts(msg, true);
    Some(ShakenRow {
        texts,
        refs: Vec::new(),
        sent: (sent.0.to_owned(), sent.1.to_vec()),
        whole: (content, msg.rounds.clone()),
    })
}

/// Whether the prompt at `index` got an error instead of a reply.
pub(super) fn turn_failed(messages: &[Msg], index: usize) -> bool {
    messages
        .get(index)
        .is_some_and(|msg| msg.role == RoleKind::User)
        && messages[index + 1..]
            .iter()
            .find(|msg| msg.role != RoleKind::System)
            .is_some_and(|reply| reply.error)
}

/// `content` with its middle left out until it is estimated at three quarters of `budget`, which
/// leaves room for the estimate being low.
pub(super) fn cut_to(content: &str, budget: usize, estimate: &dyn Fn(&str) -> usize) -> String {
    let target = budget / 4 * 3;
    let mut limit = content.chars().count();
    let mut short = content.to_owned();
    loop {
        let tokens = estimate(&short);
        if tokens <= target || limit <= CUT_FLOOR_CHARS {
            return short;
        }
        // Scaled by what is over, and always smaller so the loop ends.
        limit = (limit / tokens.max(1) * target)
            .min(limit / 4 * 3)
            .max(CUT_FLOOR_CHARS);
        short = lumen_provider::head_tail(content, limit);
    }
}

/// Characters a cut message keeps however small the budget.
pub(super) const CUT_FLOOR_CHARS: usize = 400;
