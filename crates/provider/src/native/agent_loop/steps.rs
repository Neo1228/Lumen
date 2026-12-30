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
    let mut last_content = String::new();
    let mut streamed_text = false;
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
    // Text of this reply that a cut answer left, whether the next text goes on from it, and
    // whether its one continue round is used.
    let mut carried = String::new();
    let mut continuing = false;
    let mut continued = false;
    for turn in 0..max_turns {
        if sibling.is_some_and(Sibling::stopped) || is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        let cap = request.budget.own;
        if cap > 0 && totals.input.saturating_add(totals.output) >= cap {
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: crate::SUBAGENT_BUDGET.to_string(),
                detail: cap.to_string(),
                status: ToolStatus::Done,
                result: String::new(),
            }));
            return gate::unmet_stop(&ctx.pipeline).map_or(Ok(last_content), Err);
        }
        let tools = match scope {
            Some(scope) => match tool_definitions_for(&mcp.tool_definitions(), depth == 0, scope) {
                Value::Array(tools) => tools,
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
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
        // Tokens reach the UI as they arrive. Text of an earlier tool turn is already in the transcript:
        // the first piece of this turn starts a new paragraph.
        let mut turn_text = String::new();
        let mut thought_shown = false;
        let outcome = loop {
            if sibling.is_some_and(|sibling| !sibling.wait_to_send()) {
                return Err(ProviderError::Cancelled);
            }
            let mut first_piece = true;
            let new_paragraph = streamed_text && !continuing;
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
                carried.push_str(&turn_text);
                last_content.clone_from(&carried);
                wire.push_cut(&turn_text);
                streamed_text = true;
                continuing = true;
                continue;
            }
            Err(err) => return Err(wire.explain(err)),
        };
        retries = Retries::default();
        if !turn_text.is_empty() {
            streamed_text = true;
        }
        if let Some(used) = reply.used {
            counted = (used.input, sent);
            totals.add(used, emit);
        }
        let stop = reply.stop.clone();
        // The calls of a cut answer may be cut too: none of them runs.
        if stop == Stop::Length && !continued {
            continued = true;
            carried.push_str(&reply.text);
            last_content.clone_from(&carried);
            continuing = !reply.text.is_empty() || continuing;
            wire.push_cut(&reply.text);
            continue;
        }
        continued = false;
        if stop == Stop::Pause {
            carried.push_str(&reply.text);
            last_content.clone_from(&carried);
            continuing = !reply.text.is_empty() || continuing;
            wire.push_calls(&reply);
            continue;
        }
        continuing = false;
        // The whole reply, with what earlier cut answers of it said.
        let said = std::mem::take(&mut carried) + &reply.text;
        if !said.is_empty() {
            last_content.clone_from(&said);
        }
        // A reply that was cut or refused is told to the user, and its calls do not run.
        if let Some(notice) = stop_message(&stop) {
            emit_stop_notice(emit, notice);
            wire.drop_calls(&mut reply);
        }
        // A side request offers no tools: whatever the model asks for is not run.
        if reply.calls.is_empty() || request.side || !agentic {
            // Siblings take turns: a check must not run over another subagent's half-done edit.
            let turn_held = sibling.map(Sibling::take_turn);
            let feedback = gate::finish_turn(&mut ctx.pipeline, request, emit)?;
            drop(turn_held);
            let Some(feedback) = feedback else {
                return Ok(last_content);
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
        let mut ready = run_reads_together(&pending, &ctx, &ids, emit);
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
                            .and_then(|args| screen_task(&ctx, args)),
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
                    stuck |=
                        note_repeat(&mut repeats, &mut answer, &call.args_string, result.failed);
                    answers.push(answer);
                }
                continue;
            }
            let prefetched = ready.get_mut(index).and_then(Option::take);
            // The first of a parallel batch was already announced.
            let announced = index == 0 && prefetched.is_some();
            let args = call.args_string.clone();
            let (mut answer, failed) =
                run_call(call, &ctx, &id, &mut mcp, emit, prefetched, announced);
            stuck |= note_repeat(&mut repeats, &mut answer, &args, failed);
            answers.push(answer);
        }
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
