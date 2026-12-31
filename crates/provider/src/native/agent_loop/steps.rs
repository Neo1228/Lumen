use super::*;

/// The model steps of one request, up to the final answer's text.
#[allow(
    clippy::too_many_arguments,
    reason = "transport, request, subagent context and the two sinks are all explicit"
)]
pub(super) fn run_steps(
    transport: &Transport,
    wire: &mut dyn Wire,
    request: &ChatRequest,
    root: &std::path::Path,
    depth: usize,
    sibling: Option<&Sibling>,
    gates: &std::sync::Arc<Gates>,
    totals: &mut Totals,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<String, ProviderError> {
    let agentic = wire.agentic();
    // Subagents use the built-in tools only: they must not spawn a second copy of every MCP server.
    let mut mcp = if agentic && depth == 0 && !request.side {
        start_mcp(root, request, emit)
    } else {
        crate::mcp::McpManager::none()
    };
    let vault = super::super::user_input::current();
    let mut ctx = StepContext {
        request,
        root,
        depth,
        sibling,
        gates,
        pipeline: gate::builtin_pipeline(gates, request, sibling.is_some(), &vault),
    };
    let mut spoken = Spoken::default();
    let scope = (agentic && !request.side).then(|| crate::native::ToolScope::detect(root, request));
    let limits = Limits::for_model(wire.limits_provider(), &request.model);
    let mut repeats = RepeatGuard::default();
    let mut overflowed = false;
    // The input tokens of the last request and the messages it held.
    let mut counted = (0, 0);
    // A subagent has its own prompt and cache; only the conversation's requests are compared.
    let prefix = sibling
        .is_none()
        .then(|| PrefixWatch::new(request))
        .flatten();

    let max_turns = max_turns();
    let mut retries = Retries::default();
    for turn in 0..max_turns {
        if sibling.is_some_and(Sibling::stopped) || is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        let cap = request.budget.own;
        if cap > 0 && totals.input.saturating_add(totals.output) >= cap {
            emit(budget_reached(cap));
            return gate::unmet_stop(&ctx.pipeline).map_or(Ok(spoken.last), Err);
        }
        let tools = scope.map_or_else(Vec::new, |scope| round_tools(&mut mcp, depth, scope));
        if agentic {
            let fixed = tools.iter().map(chars).sum::<usize>() + wire.fixed_chars();
            let limits = limits.reported(counted.0, counted.1);
            if repeats.trim(wire.history(), fixed, limits)? > 0 {
                wire.rewritten();
            }
        }
        wire.prepare(tools);
        if let Some(prefix) = &prefix
            && let Some((tools, messages)) = wire.prefix()
        {
            prefix.observe(request, tools, messages, emit);
        }
        let sent = wire.history().len();
        let mut turn_text = String::new();
        let outcome = ask_and_retry(
            &ctx,
            wire,
            (turn, spoken.new_paragraph()),
            &mut retries,
            &mut turn_text,
            emit,
        )?;
        let mut reply = match outcome {
            Ok(reply) => reply,
            Err(err)
                if !overflowed
                    && is_context_overflow(&err)
                    && trim_after_overflow(wire.history()) =>
            {
                overflowed = true;
                counted = (0, 0);
                wire.rewritten();
                continue;
            }
            // The answer broke off after text was shown: it stays, and the model goes on from it.
            Err(err) if !turn_text.is_empty() && retries.wait(&err, &request.cancel, emit)? => {
                spoken.broke_off(&turn_text);
                wire.push_cut(&turn_text);
                continue;
            }
            Err(err) => return Err(wire.explain(err)),
        };
        retries = Retries::default();
        spoken.streamed |= !turn_text.is_empty();
        if let Some(used) = reply.used {
            counted = (used.input, sent);
            totals.add(used, emit);
        }
        if settle_stop(&mut reply, &mut spoken, wire, emit) {
            continue;
        }
        // A side request offers no tools: whatever the model asks for is not run.
        if reply.calls.is_empty() || request.side || !agentic {
            // Siblings take turns: a check must not run over another subagent's half-done edit.
            let turn_held = sibling.map(Sibling::take_turn);
            let feedback = gate::finish_turn(&mut ctx.pipeline, request, emit)?;
            drop(turn_held);
            let Some(feedback) = feedback else {
                return Ok(spoken.last);
            };
            wire.push_feedback(reply, feedback);
            continue;
        }

        wire.push_calls(&reply);
        let start = wire.history().len() - 1;
        let pending = std::mem::take(&mut reply.calls);
        let ids: Vec<String> = pending
            .iter()
            .enumerate()
            .map(|(index, call)| row_id(&ctx, wire, turn, index, call))
            .collect();
        let (answers, stuck) = run_calls(
            transport,
            &ctx,
            (pending, ids),
            (&mut mcp, &mut repeats),
            emit,
        );
        wire.push_results(answers);
        if sibling.is_none()
            && let Some(round) = crate::native::context::tool_round(&wire.history()[start..])
        {
            emit(ChatEvent::ToolRound(round));
        }
        if stuck {
            return Err(ProviderError::Api(
                "the agent repeated the same failing tool call and was stopped".to_string(),
            ));
        }
        wire.after_round(start);
    }

    out_of_turns(&ctx, spoken.last, max_turns, emit)
}

/// The definitions of every tool this round offers.
fn round_tools(
    mcp: &mut crate::mcp::McpManager,
    depth: usize,
    scope: crate::native::ToolScope,
) -> Vec<Value> {
    match tool_definitions_for(&mcp.tool_definitions(), depth == 0, scope) {
        Value::Array(tools) => tools,
        _ => Vec::new(),
    }
}

/// The text of one reply, which cut and paused answers deliver in pieces.
#[derive(Default)]
struct Spoken {
    /// The reply so far, which is what the request answers with.
    last: String,
    /// What earlier pieces of this reply said.
    carried: String,
    /// Text was shown in this request, so a new reply starts a new paragraph.
    streamed: bool,
    /// The next text goes on from the piece before it.
    continuing: bool,
    /// The one continue round of a cut answer is used.
    continued: bool,
}

impl Spoken {
    fn new_paragraph(&self) -> bool {
        self.streamed && !self.continuing
    }

    fn carry(&mut self, text: &str) {
        self.carried.push_str(text);
        self.last.clone_from(&self.carried);
        self.continuing |= !text.is_empty();
    }

    /// The stream broke after `text` was shown.
    fn broke_off(&mut self, text: &str) {
        self.carry(text);
        self.streamed = true;
    }

    /// The reply ends with `text`.
    fn finish(&mut self, text: &str) {
        self.continuing = false;
        let said = std::mem::take(&mut self.carried) + text;
        if !said.is_empty() {
            self.last = said;
        }
    }
}

/// Send one turn until something of it is shown, streaming its text and thoughts to the sink.
fn ask_and_retry(
    ctx: &StepContext<'_>,
    wire: &mut dyn Wire,
    (turn, new_paragraph): (usize, bool),
    retries: &mut Retries,
    turn_text: &mut String,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<Result<Reply, ProviderError>, ProviderError> {
    let (request, sibling) = (ctx.request, ctx.sibling);
    // Tokens reach the UI as they arrive. Text of an earlier tool turn is already in the transcript:
    // the first piece of this turn starts a new paragraph.
    let mut thought_shown = false;
    let outcome = loop {
        if sibling.is_some_and(|sibling| !sibling.wait_to_send()) {
            return Err(ProviderError::Cancelled);
        }
        let mut first_piece = true;
        let result = wire.send(turn, &mut |event| match event {
            ChatEvent::Delta(piece) => {
                turn_text.push_str(&piece);
                let paragraph = std::mem::take(&mut first_piece) && new_paragraph;
                emit(ChatEvent::Delta(if paragraph {
                    format!("\n\n{piece}")
                } else {
                    piece
                }));
            }
            event => {
                thought_shown |= matches!(event, ChatEvent::Thought(_));
                emit(event);
            }
        });
        // Nothing was shown yet: the same request goes again. The gateway's first request
        // is left to the key and base rotation behind this loop.
        if let Err(err) = &result
            && turn_text.is_empty()
        {
            // A subagent has no rotation, and its siblings wait out the same limit.
            if let Some(sibling) = sibling {
                if let Some(delay) = retries.delay(err) {
                    sibling.back_off(delay);
                    continue;
                }
            } else if !(turn == 0 && !thought_shown && wire.rotates())
                && retries.wait(err, &request.cancel, emit)?
            {
                continue;
            }
        }
        break result;
    };
    Ok(outcome)
}

/// Act on why the answer stopped: true when the model has to be asked again for the rest.
fn settle_stop(
    reply: &mut Reply,
    spoken: &mut Spoken,
    wire: &mut dyn Wire,
    emit: &mut dyn FnMut(ChatEvent),
) -> bool {
    let stop = reply.stop.clone();
    // The calls of a cut answer may be cut too: none of them runs.
    if stop == Stop::Length && !spoken.continued {
        spoken.continued = true;
        spoken.carry(&reply.text);
        wire.push_cut(&reply.text);
        return true;
    }
    spoken.continued = false;
    if stop == Stop::Pause {
        spoken.carry(&reply.text);
        wire.push_calls(reply);
        return true;
    }
    spoken.finish(&reply.text);
    // A reply that was cut or refused is told to the user, and its calls do not run.
    if let Some(notice) = stop_message(&stop) {
        emit_stop_notice(emit, notice);
        wire.drop_calls(reply);
    }
    false
}

/// Run the calls of one round; true when a repeated failure must stop the turn.
fn run_calls(
    transport: &Transport,
    ctx: &StepContext<'_>,
    (pending, ids): (Vec<PendingCall>, Vec<String>),
    (mcp, repeats): (&mut crate::mcp::McpManager, &mut RepeatGuard),
    emit: &mut dyn FnMut(ChatEvent),
) -> (Vec<Answer>, bool) {
    let (request, root) = (ctx.request, ctx.root);
    let mut ready = run_reads_together(&pending, ctx, &ids, emit);
    let mut stuck = false;
    let mut answers = Vec::with_capacity(pending.len());
    let mut calls = pending.into_iter().zip(ids).enumerate().peekable();
    while let Some((index, (call, id))) = calls.next() {
        if is_cancelled(request) {
            break;
        }
        // Neighbouring `task` calls run their subagents side by side.
        if call.name == "task" && ctx.depth == 0 {
            let mut batch = vec![(call, id)];
            while let Some((_, next)) = calls.next_if(|(_, (call, _))| call.name == "task") {
                batch.push(next);
            }
            let tasks = batch
                .iter()
                .map(|(call, id)| TaskCall {
                    row_id: id.clone(),
                    args: parse_args(call)
                        .map_err(|err| err.to_string())
                        .and_then(|args| screen_task(ctx, args)),
                })
                .collect();
            let results = run_batch(tasks, request, root, transport, ctx.gates, emit);
            for ((call, _), result) in batch.into_iter().zip(results) {
                let mut answer = Answer {
                    id: call.id,
                    name: call.name,
                    text: result.text,
                    image: None,
                };
                stuck |= note_repeat(repeats, &mut answer, &call.args_string, result.failed);
                answers.push(answer);
            }
            continue;
        }
        let prefetched = ready.get_mut(index).and_then(Option::take);
        // The first of a parallel batch was already announced.
        let announced = index == 0 && prefetched.is_some();
        let args = call.args_string.clone();
        let (mut answer, failed) = run_call(call, ctx, &id, mcp, emit, prefetched, announced);
        stuck |= note_repeat(repeats, &mut answer, &args, failed);
        answers.push(answer);
    }
    (answers, stuck)
}

fn budget_reached(cap: u64) -> ChatEvent {
    ChatEvent::Tool(ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: crate::SUBAGENT_BUDGET.to_string(),
        detail: cap.to_string(),
        status: ToolStatus::Done,
        result: String::new(),
    })
}

/// The end of a request that used every turn.
fn out_of_turns(
    ctx: &StepContext<'_>,
    last_content: String,
    max_turns: usize,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<String, ProviderError> {
    // Running out of turns must not pass for finishing while a check still fails.
    if let Some(error) = gate::unmet_stop(&ctx.pipeline) {
        return Err(error);
    }
    if last_content.is_empty() {
        Err(ProviderError::Api(format!(
            "agent reached the {max_turns}-turn limit without a final answer; send \"continue\" to let it keep going (LUMEN_NATIVE_MAX_TURNS raises the limit)"
        )))
    } else {
        emit(ChatEvent::Status(format!(
            "Paused after {max_turns} tool turns; send \"continue\" to keep going"
        )));
        Ok(last_content)
    }
}

/// Gate a `task` call: the delegation itself may be denied or need the user.
pub(super) fn screen_task(ctx: &StepContext<'_>, args: Value) -> Result<Value, String> {
    let request = ctx.request;
    // Only the main agent delegates, so this is its call.
    let required =
        gate::screened(
            ctx.pipeline
                .admit(&ctx.tool_call("task", &args, &[], ctx.root)),
        )?;
    if required.is_some() {
        let detail = approval_detail("task", &args);
        request_approval(
            request.mode,
            "task",
            &args,
            detail,
            None,
            request.approval.as_ref(),
            required,
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(args)
}

/// Count the call just answered; true when the turn must stop.
pub(super) fn note_repeat(
    repeats: &mut RepeatGuard,
    answer: &mut Answer,
    args: &str,
    failed: bool,
) -> bool {
    match repeats.note(&answer.name, args, &answer.text, failed) {
        Repeat::No => false,
        Repeat::Remind(note) => {
            answer.text.push_str(&note);
            false
        }
        Repeat::Stop => true,
    }
}
