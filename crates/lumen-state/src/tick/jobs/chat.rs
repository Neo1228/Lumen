//! Tick slots of the chat turn and composer.

use super::*;

pub(super) const CLIPBOARD_IMAGE: JobSlot = slot(
    "clipboard_image",
    &["ClipboardImage.rx"],
    &["poll_clipboard_image"],
    Some(State::clipboard_image_pending),
    State::poll_clipboard_image,
    true,
);

pub(super) const ATTACH_PICKER: JobSlot = slot(
    "attach_picker",
    &["AttachPicker.rx"],
    &["poll_attach_picker"],
    Some(State::attach_picker_pending),
    State::poll_attach_picker,
    false,
);

pub(super) const SLASH_POPUP: JobSlot = slot(
    "slash_popup",
    &[],
    &["poll_slash_popup"],
    None,
    State::poll_slash_popup,
    false,
);

pub(super) const MENTION_POPUP: JobSlot = slot(
    "mention_popup",
    &[],
    &["poll_mention_popup"],
    None,
    State::poll_mention_popup,
    false,
);

pub(super) const SEARCH_PANEL: JobSlot = slot(
    "search_panel",
    &[
        "SearchPanel.job",
        "SearchPanel.replace_job",
        "SearchJob.rx",
        "ReplaceJob.job",
    ],
    &[
        "poll_search_panel",
        "poll_search_results",
        "poll_search_replace",
    ],
    Some(search_pending),
    State::poll_search_panel,
    true,
);

pub(super) const TURN_EVENTS: JobSlot = slot(
    "turn_events",
    &["Run.rx"],
    &["poll_turn_events", "poll_stopping"],
    None,
    State::poll_turn_events,
    false,
);

pub(super) const HOOK_FAILURES: JobSlot = slot(
    "hook_failures",
    &["ApprovalState.hook_rx"],
    &["poll_hook_failures", "poll_gate_notices"],
    Some(hooks_pending),
    State::poll_hook_failures,
    false,
);

pub(super) const APPROVAL_GATE: JobSlot =
    slot("approval_gate", &[], &[], Some(gate_pending), noop, false);

pub(super) const HELD_TURNS: JobSlot = slot(
    "held_turns",
    &["HeldWait.job"],
    &["poll_held_turns"],
    Some(held_turns_pending),
    State::poll_held_turns,
    true,
);

pub(super) const DICTATION: JobSlot = slot(
    "dictation",
    &[
        "DictationPipeline.rx",
        "DictationPipeline.released",
        "DictationState.model_job",
        "ModelJob.job",
        // Read by the capture worker, not by the tick.
        "Mic.audio",
        "Mic.errors",
    ],
    &["poll_dictation", "poll_voice_model_job"],
    Some(dictation_pending),
    State::poll_dictation,
    true,
);

pub(super) const CONTEXT: JobSlot = slot(
    "context",
    &[
        "RemoteJob.rx",
        "RemoteState.inflight",
        "VocabState.inflight",
        "RemoteLink.lines",
        "AskpassServer.questions",
        "Joining.link",
        // Read when the time is asked for, not by the tick.
        "Clock.answer",
    ],
    &[
        "poll_background",
        "poll_remote",
        "poll_vocab",
        "poll_askpass",
        "poll_remote_turns",
        "poll_remote_mentions",
    ],
    Some(context_pending),
    State::drain_context_jobs,
    false,
);

pub(super) const MODEL_CATALOG: JobSlot = slot(
    "model_catalog",
    &["ModelCatalogState.job"],
    &["poll_model_catalog"],
    Some(State::model_catalog_pending),
    State::poll_model_catalog,
    false,
);

pub(super) const AGENT_OPTIONS: JobSlot = slot(
    "agent_options",
    &["AgentOptionsState.jobs"],
    &["poll_agent_options"],
    Some(State::agent_options_pending),
    State::poll_agent_options,
    false,
);

pub(super) const MCP_AUTH: JobSlot = slot(
    "mcp_auth",
    &["McpAuthState.probe", "McpSignIn.events"],
    &["poll_mcp_auth"],
    Some(State::mcp_auth_pending),
    State::poll_mcp_auth,
    false,
);

pub(super) const SHAKE_DETACH: JobSlot = slot(
    "shake_detach",
    &["ContextState.detaching", "DetachJob.job"],
    &["poll_shake_detach"],
    Some(State::shake_detach_pending),
    State::poll_shake_detach,
    true,
);

fn search_pending(state: &State) -> bool {
    state.files.search_panel.is_running() || state.files.search_panel.is_replacing()
}

fn hooks_pending(state: &State) -> bool {
    state.chat.approval.hooks_running.load(Ordering::SeqCst) > 0
}

fn gate_pending(state: &State) -> bool {
    state.chat.approval.gate.pending_count() > 0
}

fn held_turns_pending(state: &State) -> bool {
    state.chat.held_wait.is_some()
}

fn dictation_pending(state: &State) -> bool {
    state.composer.dictation.is_pending()
}

fn context_pending(state: &State) -> bool {
    state.chat.context.has_inflight()
}
