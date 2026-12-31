//! Tick slots of the chat turn and composer.

use super::*;

pub(super) const CLIPBOARD_IMAGE: JobSlot = slot(
    "clipboard_image",
    &["ClipboardImage.rx"],
    &["poll_clipboard_image"],
    Some(clipboard_image_pending),
    poll_clipboard_image,
    true,
);

pub(super) const ATTACH_PICKER: JobSlot = slot(
    "attach_picker",
    &["AttachPicker.rx"],
    &["poll_attach_picker"],
    Some(attach_picker_pending),
    poll_attach_picker,
    false,
);

pub(super) const SLASH_POPUP: JobSlot = slot(
    "slash_popup",
    &[],
    &["poll_slash_popup"],
    None,
    poll_slash_popup,
    false,
);

pub(super) const MENTION_POPUP: JobSlot = slot(
    "mention_popup",
    &[],
    &["poll_mention_popup"],
    None,
    poll_mention_popup,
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
    poll_search,
    true,
);

pub(super) const TURN_EVENTS: JobSlot = slot(
    "turn_events",
    &["Run.rx"],
    &["poll_turn_events", "poll_stopping"],
    None,
    poll_turn,
    false,
);

pub(super) const HOOK_FAILURES: JobSlot = slot(
    "hook_failures",
    &["ApprovalState.hook_rx"],
    &["poll_hook_failures"],
    Some(hooks_pending),
    poll_hooks,
    false,
);

pub(super) const APPROVAL_GATE: JobSlot =
    slot("approval_gate", &[], &[], Some(gate_pending), noop, false);

pub(super) const HELD_TURNS: JobSlot = slot(
    "held_turns",
    &["HeldWait.job"],
    &["poll_held_turns"],
    Some(held_turns_pending),
    poll_held_turns,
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
    poll_dictation,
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
    poll_context,
    false,
);

pub(super) const MODEL_CATALOG: JobSlot = slot(
    "model_catalog",
    &["ModelCatalogState.job"],
    &["poll_model_catalog"],
    Some(model_catalog_pending),
    model_catalog_tick,
    false,
);

pub(super) const AGENT_OPTIONS: JobSlot = slot(
    "agent_options",
    &["AgentOptionsState.jobs"],
    &["poll_agent_options"],
    Some(agent_options_pending),
    agent_options_tick,
    false,
);

pub(super) const MCP_AUTH: JobSlot = slot(
    "mcp_auth",
    &["McpAuthState.probe", "McpSignIn.events"],
    &["poll_mcp_auth"],
    Some(mcp_auth_pending),
    mcp_auth_tick,
    false,
);

pub(super) const SHAKE_DETACH: JobSlot = slot(
    "shake_detach",
    &["ContextState.detaching", "DetachJob.job"],
    &["poll_shake_detach"],
    Some(shake_detach_pending),
    shake_detach_tick,
    true,
);

fn poll_clipboard_image(state: &mut State) -> bool {
    state.poll_clipboard_image()
}

fn clipboard_image_pending(state: &State) -> bool {
    state.clipboard_image_pending()
}

fn poll_attach_picker(state: &mut State) -> bool {
    state.poll_attach_picker()
}

fn attach_picker_pending(state: &State) -> bool {
    state.attach_picker_pending()
}

fn poll_slash_popup(state: &mut State) -> bool {
    state.poll_slash_popup()
}

fn poll_mention_popup(state: &mut State) -> bool {
    state.poll_mention_popup()
}

fn poll_search(state: &mut State) -> bool {
    state.poll_search_panel()
}

fn search_pending(state: &State) -> bool {
    state.files.search_panel.is_running() || state.files.search_panel.is_replacing()
}

fn poll_turn(state: &mut State) -> bool {
    state.poll_turn_events()
}

fn poll_hooks(state: &mut State) -> bool {
    state.poll_hook_failures()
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

fn poll_held_turns(state: &mut State) -> bool {
    state.poll_held_turns()
}

fn poll_dictation(state: &mut State) -> bool {
    state.poll_dictation()
}

fn dictation_pending(state: &State) -> bool {
    state.composer.dictation.is_pending()
}

fn poll_context(state: &mut State) -> bool {
    state.drain_context_jobs()
}

fn context_pending(state: &State) -> bool {
    state.chat.context.has_inflight()
}

fn model_catalog_pending(state: &State) -> bool {
    state.model_catalog_pending()
}

fn model_catalog_tick(state: &mut State) -> bool {
    state.poll_model_catalog()
}

fn agent_options_pending(state: &State) -> bool {
    state.agent_options_pending()
}

fn agent_options_tick(state: &mut State) -> bool {
    state.poll_agent_options()
}

fn mcp_auth_pending(state: &State) -> bool {
    state.mcp_auth_pending()
}

fn mcp_auth_tick(state: &mut State) -> bool {
    state.poll_mcp_auth()
}

fn shake_detach_pending(state: &State) -> bool {
    state.shake_detach_pending()
}

fn shake_detach_tick(state: &mut State) -> bool {
    state.poll_shake_detach()
}
