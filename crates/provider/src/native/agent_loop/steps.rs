use super::*;

/// The model steps of one request, up to the final answer's text.
#[allow(
    clippy::too_many_arguments,
    reason = "transport, request, subagent context and the two sinks are all explicit"
)]
pub(super) fn run_steps(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    root: &std::path::Path,
    depth: usize,
    sibling: Option<&Sibling>,
    gates: &std::sync::Arc<Gates>,
    totals: &mut Totals,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<String, ProviderError> {
    // Subagents use the built-in tools only: they must not spawn a second copy of every MCP server.
    let mut mcp = if depth == 0 && !request.side {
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
    let mut messages: Vec<Value> = messages_json(&request.system, &request.messages);
    let mut responses =
        crate::openai::responses::applies(&request.provider, base, &request.model, !request.side);
    if !responses {
        crate::openai::responses::strip_items(&mut messages);
    }
    let mut last_content = String::new();
    let mut streamed_text = false;
    let scope = crate::native::ToolScope::detect(root, request);
    let limits = Limits::for_model("lumen-native", &request.model);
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
        let tools = if request.side {
            Value::Array(Vec::new())
        } else {
            tool_definitions_for(&mcp.tool_definitions(), depth == 0, scope)
        };
        let limits = limits.reported(counted.0, counted.1);
        repeats.trim(&mut messages, chars(&tools), limits)?;
        let body = ChatBody {
            model: &request.model,
            messages: &messages,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            tool_choice: (!request.side).then_some("auto"),
            tools: (!request.side).then_some(tools),
            // One routing key per conversation keeps its requests on the same cache.
            prompt_cache_key: base
                .contains("api.openai.com")
                .then(|| cache_key(root, request)),
            reasoning_effort: crate::openai_compat::reasoning_effort(request),
        };
        if let Some(prefix) = &prefix {
            let tools = body.tools.as_ref().unwrap_or(&Value::Null);
            prefix.observe(request, tools, body.messages, emit);
        }
        // Tokens reach the UI as they arrive. Text of an earlier tool turn is already in the transcript:
        // the first piece of this turn starts a new paragraph.
        let mut turn_text = String::new();
        let outcome = send_turn(
            (agent, base, key),
            &ctx,
            &body,
            (turn, responses, streamed_text && !continuing),
            &mut retries,
            &mut turn_text,
            emit,
        )?;
        let (response, streamed) = match outcome {
            Ok(pair) => pair,
            Err(err)
                if !overflowed
                    && is_context_overflow(&err)
                    && trim_after_overflow(&mut messages) =>
            {
                overflowed = true;
                counted = (0, 0);
                continue;
            }
            // The host has no `/responses`: the same turn goes to chat completions.
            Err(err)
                if responses
                    && turn_text.is_empty()
                    && crate::openai::responses::note_missing(base, &request.model, &err) =>
            {
                responses = false;
                crate::openai::responses::strip_items(&mut messages);
                continue;
            }
            // The answer broke off after text was shown: it stays, and the model goes on from it.
            Err(err) if !turn_text.is_empty() && retries.wait(&err, &request.cancel, emit)? => {
                carried.push_str(&turn_text);
                last_content.clone_from(&carried);
                push_cut_answer(&mut messages, &turn_text);
                streamed_text = true;
                continuing = true;
                continue;
            }
            Err(err) => return Err(crate::openai::responses::explain(base, &request.model, err)),
        };
        retries = Retries::default();
        if streamed && !turn_text.is_empty() {
            streamed_text = true;
        }
        if let Some(usage) = response.get("usage").filter(|u| !u.is_null()) {
            counted = (usage_numbers(usage).input_tokens, messages.len());
            totals.add(usage, emit);
        }
        let stop = stop_of(crate::openai::responses::finish_reason(&response));
        if stop == Stop::Complete
            && let Some(status) = crate::openai::responses::early_stop(&response)
        {
            emit(ChatEvent::Status(status));
        }
        let Some(message) = response.pointer("/choices/0/message") else {
            let detail = truncate_chars(&response.to_string(), 400);
            return Err(ProviderError::Parse(format!(
                "response missing choices[0].message: {detail}"
            )));
        };
        if !streamed && let Some(thought) = reasoning_text(message) {
            emit(ChatEvent::Thought(thought.to_string()));
        }
        let content = content_text(message.get("content"));
        if !content.is_empty() && !streamed {
            // Text of an earlier tool turn is already in the transcript: start a new paragraph.
            let delta = if streamed_text && !continuing {
                format!("\n\n{content}")
            } else {
                content.clone()
            };
            streamed_text = true;
            emit(ChatEvent::Delta(delta));
        }
        // The calls of a cut answer may be cut too: none of them runs.
        if stop == Stop::Length && !continued {
            continued = true;
            carried.push_str(&content);
            last_content.clone_from(&carried);
            continuing = !content.is_empty() || continuing;
            push_cut_answer(&mut messages, &content);
            continue;
        }
        continued = false;
        continuing = false;
        // The whole reply, with what earlier cut answers of it said.
        let said = std::mem::take(&mut carried) + &content;
        if !said.is_empty() {
            last_content.clone_from(&said);
        }
        let mut tool_calls: Vec<Value> = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // A reply that was cut or refused is told to the user, and its calls do not run.
        if let Some(notice) = stop_message(&stop) {
            emit_stop_notice(emit, notice);
            tool_calls.clear();
        }
        // A side request offers no tools: whatever the model asks for is not run.
        if tool_calls.is_empty() || request.side {
            // Siblings take turns: a check must not run over another subagent's half-done edit.
            let turn_held = sibling.map(Sibling::take_turn);
            let feedback = gate::finish_turn(&mut ctx.pipeline, request, emit)?;
            drop(turn_held);
            let Some(feedback) = feedback else {
                return Ok(said);
            };
            messages.push(json!({"role": "assistant", "content": content}));
            messages.push(json!({"role": "user", "content": feedback}));
            continue;
        }

        let (sanitized_calls, pending) = collect_calls(&tool_calls, turn);
        let assistant_content = if content.is_empty() {
            Value::Null
        } else {
            Value::String(content)
        };
        messages.push(json!({
            "role": "assistant",
            "content": assistant_content,
            "tool_calls": sanitized_calls,
        }));
        // The model's reasoning goes back with its tool results.
        if let (Some(items), Some(last)) = (
            message.get(crate::openai::responses::ITEMS_KEY),
            messages.last_mut(),
        ) {
            last[crate::openai::responses::ITEMS_KEY] = items.clone();
        }
        let before = messages.len();
        let stuck = run_tool_calls(
            (agent, base, key),
            (pending, turn),
            &ctx,
            (&mut messages, &mut repeats),
            &mut mcp,
            emit,
        );
        if sibling.is_none()
            && let Some(round) = crate::native::context::tool_round(&messages[before - 1..])
        {
            emit(ChatEvent::ToolRound(round));
        }
        if stuck {
            return Err(ProviderError::Api(
                "the agent repeated the same failing tool call and was stopped".to_string(),
            ));
        }
        lift_tool_images(&mut messages, before);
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

/// Send one turn until something of it is shown, streaming its text and thoughts to the sink.
fn send_turn(
    (agent, base, key): (&ureq::Agent, &str, &str),
    ctx: &StepContext<'_>,
    body: &ChatBody<'_>,
    (turn, responses, new_paragraph): (usize, bool, bool),
    retries: &mut Retries,
    turn_text: &mut String,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<Result<(Value, bool), ProviderError>, ProviderError> {
    let request = ctx.request;
    let mut thought_shown = false;
    let outcome = loop {
        if ctx.sibling.is_some_and(|sibling| !sibling.wait_to_send()) {
            return Err(ProviderError::Cancelled);
        }
        let mut first_piece = true;
        let mut headers = None;
        let result = {
            // Both stream callbacks emit, so the sink is shared between them.
            let sink = std::cell::RefCell::new(&mut *emit);
            let mut on_text = |piece: &str| {
                let shown = if first_piece && new_paragraph {
                    format!("\n\n{piece}")
                } else {
                    piece.to_string()
                };
                first_piece = false;
                turn_text.push_str(piece);
                (sink.borrow_mut())(ChatEvent::Delta(shown));
            };
            if responses {
                crate::openai::responses::post(
                    crate::openai::responses::Target {
                        agent,
                        base,
                        key,
                        cancel: &request.cancel,
                    },
                    &crate::openai::responses::Turn {
                        model: body.model,
                        messages: body.messages,
                        tools: body.tools.as_ref(),
                        prompt_cache_key: body.prompt_cache_key.as_deref(),
                        reasoning_effort: body.reasoning_effort,
                    },
                    &mut headers,
                    &mut on_text,
                )
            } else {
                stream::post_chat_stream(
                    agent,
                    base,
                    key,
                    &body,
                    &request.cancel,
                    &mut headers,
                    &mut on_text,
                    &mut |thought| {
                        thought_shown = true;
                        (sink.borrow_mut())(ChatEvent::Thought(thought.to_string()));
                    },
                )
            }
        };
        if let Some(headers) = headers {
            emit(ChatEvent::ResponseHeaders(headers));
        }
        // Nothing was shown yet: the same request goes again. The gateway's first request
        // is left to the key and base rotation behind this loop.
        if let Err(err) = &result
            && turn_text.is_empty()
        {
            let rotated = turn == 0
                && !thought_shown
                && [crate::OPENGATEWAY_ID, crate::NATIVE_ID].contains(&request.provider.as_str());
            // A subagent has no rotation, and its siblings wait out the same limit.
            if let Some(sibling) = ctx.sibling {
                if let Some(delay) = retries.delay(err) {
                    sibling.back_off(delay);
                    continue;
                }
            } else if !rotated && retries.wait(err, &request.cancel, emit)? {
                continue;
            }
        }
        break result;
    };
    Ok(outcome)
}

/// Run the calls of one turn and add their results; true when a repeated failure must stop it.
fn run_tool_calls(
    (agent, base, key): (&ureq::Agent, &str, &str),
    (pending, turn): (Vec<PendingCall>, usize),
    ctx: &StepContext<'_>,
    (messages, repeats): (&mut Vec<Value>, &mut RepeatGuard),
    mcp: &mut crate::mcp::McpManager,
    emit: &mut dyn FnMut(ChatEvent),
) -> bool {
    let (request, root) = (ctx.request, ctx.root);
    let mut ready = run_reads_together(&pending, ctx, turn, emit);
    let mut stuck = false;
    let mut calls = pending.into_iter().enumerate().peekable();
    while let Some((index, call)) = calls.next() {
        if is_cancelled(request) {
            break;
        }
        // Neighbouring `task` calls run their subagents side by side.
        if call.name == "task" && ctx.depth == 0 {
            let mut batch = vec![(index, call)];
            while let Some(next) = calls.next_if(|(_, call)| call.name == "task") {
                batch.push(next);
            }
            let tasks = batch
                .iter()
                .map(|(index, call)| TaskCall {
                    row_id: row_id(ctx, turn, *index, &call.name),
                    args: parse_args(call)
                        .map_err(|err| err.to_string())
                        .and_then(|args| screen_task(ctx, args)),
                })
                .collect();
            let transport = Transport {
                agent: agent.clone(),
                base: base.to_owned(),
                key: key.to_owned(),
            };
            let results = run_batch(tasks, request, root, &transport, ctx.gates, emit);
            for ((_, call), result) in batch.into_iter().zip(results) {
                messages
                    .push(json!({"role": "tool", "tool_call_id": call.id, "content": result.text}));
                stuck |= note_repeat(
                    repeats,
                    messages,
                    &call.name,
                    &call.args_string,
                    result.failed,
                );
            }
            continue;
        }
        let prefetched = ready.get_mut(index).and_then(Option::take);
        // The first of a parallel batch was already announced.
        let announced = index == 0 && prefetched.is_some();
        let (name, args) = (call.name.clone(), call.args_string.clone());
        let id = row_id(ctx, turn, index, &name);
        let failed = run_call(call, ctx, &id, mcp, messages, emit, prefetched, announced);
        stuck |= note_repeat(repeats, messages, &name, &args, failed);
    }
    stuck
}

/// Send back the text of an answer that was cut, and ask for the rest.
fn push_cut_answer(messages: &mut Vec<Value>, text: &str) {
    if !text.is_empty() {
        messages.push(json!({"role": "assistant", "content": text}));
    }
    messages.push(json!({"role": "user", "content": CONTINUE_PROMPT}));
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

/// Count the call just answered by the last message; true when the turn must stop.
pub(super) fn note_repeat(
    repeats: &mut RepeatGuard,
    messages: &mut [Value],
    name: &str,
    args: &str,
    failed: bool,
) -> bool {
    let Some(message) = messages.last_mut() else {
        return false;
    };
    let result = message["content"].as_str().unwrap_or_default().to_owned();
    match repeats.note(name, args, &result, failed) {
        Repeat::No => false,
        Repeat::Remind(note) => {
            message["content"] = json!(result + &note);
            false
        }
        Repeat::Stop => true,
    }
}
