use super::*;

/// What a turn prepares on its own thread: the workspace instructions and `@file` attachments are
/// read there, never on the UI thread, and bounded ([`crate::chat_context`]).
pub(crate) struct TurnPrep {
    pub(crate) base_system: String,
    pub(crate) prompt: String,
    pub(crate) cwd: PathBuf,
    pub(crate) images: Vec<lumen_provider::ImageAttachment>,
    /// Skills and commands the user disabled on the Skills page.
    pub(crate) disabled_skills: Vec<String>,
    /// Approvals that instruction files and skills are checked against.
    pub(crate) pins: lumen_workspace::content_pins::ContentPins,
    /// Automatic compaction to summarize with the active model before this turn is sent.
    pub(crate) compaction: Option<CompactionPlan>,
    /// Which parts of the turn go to a cheaper model.
    pub(crate) models: crate::model_routing::TurnModels,
    /// The state's data folder, whose gates apply to the turn.
    pub(crate) data_dir: PathBuf,
}

/// Summarize the old turns, announce the pinned summary, then send the real turn.
pub(super) fn compact_before_turn(
    providers: &ProviderRegistry,
    request: &mut ChatRequest,
    plan: &CompactionPlan,
    side_model: Option<&str>,
    emit: &mut dyn FnMut(ChatEvent),
) -> bool {
    emit(ChatEvent::Status(lumen_i18n::tr(
        "state.msg.compacting_context",
    )));
    let summary_request = summary_request(
        &request.provider,
        &request.model,
        request.effort,
        &request.cwd,
        &plan.old,
        "",
        Arc::clone(&request.cancel),
    );
    // A summary's input is not the chat's prompt: it is reported as a side request, which also
    // keeps it from calibrating the context meter.
    let model = summary_request.model.clone();
    let mut side = |event: ChatEvent| {
        emit(match event {
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => ChatEvent::RoutedUsage {
                model: model.clone(),
                purpose: lumen_provider::Purpose::Compaction,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            },
            other => other,
        });
    };
    let summary = summarize_routed(providers, &summary_request, side_model, Some(&mut side));
    let outcome = match summary {
        Ok(outcome) => outcome,
        Err(_) if request.cancel.load(std::sync::atomic::Ordering::SeqCst) => {
            emit(ChatEvent::Error("cancelled".into()));
            return false;
        }
        Err(error) => {
            emit(ChatEvent::Status(lumen_i18n::tr_args(
                "state.msg.compaction_model_failed_error_using_a_local_summary",
                &[(
                    "error",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                )],
            )));
            SummaryOutcome {
                text: local_summary(&plan.old, ""),
                ..SummaryOutcome::default()
            }
        }
    };
    let pinned = pinned_summary(&outcome.text);
    emit(ChatEvent::Compacted {
        summary: pinned.clone(),
    });
    request.messages.insert(
        0,
        ChatMessage {
            role: Role::System,
            content: pinned,
            images: Vec::new(),
            rounds: Vec::new(),
        },
    );
    true
}

/// What a chat turn prepared on the UI thread for its worker.
#[derive(Default)]
pub(super) struct TurnExtras {
    /// The chat's id, so a turn after compaction is still recognised as the same conversation.
    pub(super) conversation: String,
    /// The prompt with its attachments already read, as the transcript remembers it.
    pub(super) content: Option<String>,
    /// Messages sent shaken: what they name by `shake:` id is stored before the request goes.
    pub(super) spills: Vec<ShakenRow>,
    /// A save still running that the turn has to see on disk.
    pub(super) after_save: Option<crate::editor::SaveWait>,
}

/// Run a prompt on a worker thread and return the stream of its events, which always ends with
/// `Done` or `Error`; dropping the receiver ends the worker at its next event.
/// `request.messages` holds the earlier conversation; the worker adds the system prompt and the
/// prompt with its attachments before sending.
pub(crate) fn spawn_chat_turn(
    providers: Arc<ProviderRegistry>,
    request: ChatRequest,
    prep: TurnPrep,
) -> mpsc::Receiver<ChatEvent> {
    spawn_chat_turn_with(providers, request, prep, TurnExtras::default())
}

pub(super) fn spawn_chat_turn_with(
    providers: Arc<ProviderRegistry>,
    mut request: ChatRequest,
    prep: TurnPrep,
    extras: TurnExtras,
) -> mpsc::Receiver<ChatEvent> {
    let language = lumen_i18n::current();
    let spill_folder = lumen_provider::spill::carrying(|| ());
    stream_events(move |emit| {
        lumen_i18n::set_current(language);
        spill_folder();
        if let Some(save) = &extras.after_save {
            save.wait(&request.cancel);
        }
        store_shaken(&extras.spills, &mut request.messages);
        request.system = lumen_workspace::skills::filter_disabled_skills(
            compose_system_prompt(&prep.base_system, &prep.cwd, &prep.pins),
            &prep.cwd,
            &prep.disabled_skills,
        );
        if let Some(plan) = &prep.compaction
            && !compact_before_turn(
                &providers,
                &mut request,
                plan,
                prep.models.side.as_deref(),
                emit,
            )
        {
            return;
        }
        request.messages.push(ChatMessage {
            role: Role::User,
            content: extras
                .content
                .unwrap_or_else(|| expand_mentions(&prep.prompt, &prep.cwd)),
            images: prep.images,
            rounds: Vec::new(),
        });
        let _ = lumen_provider::in_data_folder(&prep.data_dir, || {
            lumen_provider::in_conversation(&extras.conversation, || {
                lumen_provider::routing::scope(prep.models.routing, || {
                    providers.send(&request, emit)
                })
            })
        });
    })
}

/// The events of a turn joined again after a restart: nothing is prepared or sent, the
/// provider rejoins the agent `request` names.
pub(crate) fn spawn_joined_turn(
    providers: Arc<ProviderRegistry>,
    request: ChatRequest,
    data_dir: PathBuf,
) -> mpsc::Receiver<ChatEvent> {
    let language = lumen_i18n::current();
    stream_events(move |emit| {
        lumen_i18n::set_current(language);
        let _ = lumen_provider::in_data_folder(&data_dir, || providers.send(&request, emit));
    })
}

/// The prompt as sent: `@file` content is read once here and replayed on later turns.
pub(super) fn sent_prompt(raw: &str, cwd: &Path) -> String {
    if raw.contains('@') {
        expand_mentions(raw, cwd)
    } else {
        raw.to_owned()
    }
}

/// Where cut text is kept, inside the data folder.
pub(crate) const SPILL_DIR: &str = "shake";

/// Store what the request names, and once per run drop what nothing has used for a while. A
/// message one of whose texts cannot be stored (disk full, read-only folder) goes whole: its
/// stand-in would name text that is not there. Runs on a turn's worker thread.
pub(super) fn store_shaken(rows: &[ShakenRow], messages: &mut [ChatMessage]) {
    crate::chat_purge::collect_old_spills();
    for row in rows {
        // Every text is tried, so the ones that can be written are.
        let stored = row
            .texts
            .iter()
            .filter(|text| lumen_provider::spill::put(text).is_some())
            .count();
        // Writing a stored attachment again keeps it from being collected while the chat runs.
        for id in &row.refs {
            if let Some(text) = crate::chat_shake::stored_text(id) {
                let _ = lumen_provider::spill::put(&text);
            }
        }
        if stored < row.texts.len() {
            let sent = |m: &&mut ChatMessage| m.content == row.sent.0 && m.rounds == row.sent.1;
            for message in messages.iter_mut().filter(sent) {
                message.content.clone_from(&row.whole.0);
                message.rounds.clone_from(&row.whole.1);
            }
        }
    }
}
