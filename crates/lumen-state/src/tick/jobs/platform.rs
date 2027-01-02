//! Tick slots of the app shell and platform services.

use super::*;

pub(super) const WORKBENCH_SAVE: JobSlot =
    slot("workbench_save", &[], &[], None, save_workbench, false);

pub(super) const SAVE_WORKER: JobSlot = slot(
    "save_worker",
    &["SaveWorker.rx"],
    &["poll_save_worker"],
    Some(State::save_worker_pending),
    State::poll_save_worker,
    true,
);

pub(super) const FLUSH_SAVE: JobSlot = slot("flush_save", &[], &[], None, flush_save, false);

pub(super) const HYDRATE_COLD: JobSlot = slot("hydrate_cold", &[], &[], None, hydrate_cold, false);

pub(super) const EVICT_COLD: JobSlot = slot(
    "evict_cold",
    &["PersistState.spill_job"],
    &[],
    None,
    evict_cold,
    false,
);

pub(super) const VIEW_JOBS: JobSlot = slot("view_jobs", &[], &[], None, view_jobs, false);

pub(super) const KEEPAWAKE: JobSlot =
    slot("keepawake", &[], &[], None, State::sync_keepawake, false);

pub(super) const STATUS_AGE: JobSlot = slot("status_age", &[], &[], None, State::age_status, false);

pub(super) const TOASTS: JobSlot = slot(
    "toasts",
    &[],
    &["poll_toasts"],
    None,
    State::tick_toasts,
    false,
);

pub(super) const PLUGIN_CALLS: JobSlot = slot(
    "plugin_calls",
    &["Call.job", "CatalogUi.job"],
    &["poll_plugin_calls", "poll_plugin_catalog"],
    Some(plugin_calls_pending),
    State::poll_plugin_calls,
    false,
);

pub(super) const TOOLTIP: JobSlot = slot("tooltip", &[], &[], None, tooltip, false);

pub(super) const EXTERNAL_QUEUES: JobSlot = slot(
    "external_queues",
    &["SessionSync.read", "ExternalRead.job"],
    &[
        "poll_external_queues",
        "poll_external_sessions",
        "poll_shared_settings",
        "poll_left_gate_notices",
        "poll_cli_queue",
        "poll_companion_approvals",
        "poll_secret_cards",
        "poll_answer_guard",
    ],
    Some(external_pending),
    poll_external,
    false,
);

pub(super) const EXTENSIONS_LOAD: JobSlot = slot(
    "extensions_load",
    &["ExtensionsLoad.job", "ExternalPollState.extensions"],
    &["poll_extensions_load"],
    Some(extensions_pending),
    State::poll_extensions_load,
    true,
);

pub(super) const ASYNC_IO: JobSlot = slot(
    "async_io",
    &[
        "FileTreeState.scan_rx",
        "FileTreeState.open_rx",
        "ExplorerState.git_job",
        "WatchThread.events",
        "DiagState.rx",
    ],
    &[
        "poll_async_io",
        "poll_scan_results",
        "poll_file_watcher",
        "poll_open_results",
        "poll_diagnostics_result",
        "poll_file_git_status",
    ],
    Some(async_io_pending),
    State::poll_async_io,
    true,
);

pub(super) const SETTINGS_UI: JobSlot = slot(
    "settings_ui",
    &[
        "EmulatorUi.pending",
        "MobileUi.tailscale_rx",
        "MobileUi.tailscale_job",
        "Restart.job",
        "MobileUi.stopping",
        "EmulatorStream.messages",
    ],
    &[
        "poll_settings_ui",
        "poll_settings_mobile",
        "poll_mobile_server",
        "poll_auto_fetch",
        "poll_emulator",
        "poll_emulator_screen",
    ],
    Some(emulator_pending),
    State::poll_settings_ui,
    false,
);

pub(super) const BROWSER: JobSlot = slot(
    "browser",
    &[],
    &["browser_poll"],
    Some(State::browser_live_pending),
    State::browser_poll,
    false,
);

pub(super) const PET: JobSlot = slot("pet", &[], &["poll_pet"], None, State::poll_pet, false);

pub(super) const THEMES: JobSlot = slot(
    "themes",
    &[],
    &["poll_themes"],
    None,
    State::poll_themes,
    false,
);

pub(super) const AUTOSAVE_DRAFT: JobSlot = slot(
    "autosave_draft",
    &["PersistState.draft_write", "WriteJob.after"],
    &["poll_draft_write"],
    Some(draft_pending),
    autosave_draft,
    false,
);

pub(super) const RECOVERY: JobSlot = slot(
    "unsaved_copies",
    &["Worker.failed"],
    &[],
    Some(State::recovery_pending),
    State::recovery_tick,
    false,
);

pub(super) const PLATFORM: JobSlot = slot(
    "platform",
    &["UpdateFlow.job", "UpdateFlow.auto_job"],
    &["poll_update_jobs"],
    Some(State::platform_has_pending_jobs),
    State::platform_tick,
    false,
);

pub(super) const IPC_WORKERS: JobSlot = slot(
    "ipc_workers",
    &["PlatformState.ipc_workers"],
    &["poll_ipc_workers"],
    Some(ipc_workers_pending),
    State::poll_ipc_workers,
    true,
);

pub(super) const PERF_NOTICES: JobSlot = slot(
    "perf_notices",
    &["PerfNotices.disk_job"],
    &["poll_disk_notice"],
    None,
    State::check_perf_notices,
    false,
);

pub(super) const REMOTE_LOCKS: JobSlot = slot(
    "remote_locks",
    &["RemoteHostsUi.lock_job"],
    &["poll_remote_locks"],
    Some(State::remote_locks_pending),
    State::poll_remote_locks,
    true,
);

fn save_workbench(state: &mut State) -> bool {
    state.save_if_workbench_changed();
    false
}

fn flush_save(state: &mut State) -> bool {
    state.flush_due_save();
    false
}

fn hydrate_cold(state: &mut State) -> bool {
    state.hydrate_active_cold();
    false
}

fn evict_cold(state: &mut State) -> bool {
    if !state.finish_eviction() {
        state.evict_cold_transcripts_due();
    }
    false
}

fn view_jobs(_: &mut State) -> bool {
    crate::view_jobs::take_finished()
}

fn plugin_calls_pending(state: &State) -> bool {
    state.plugin_calls_pending() || state.plugin_catalog_pending()
}

fn tooltip(state: &mut State) -> bool {
    state.frame.tick_tooltip()
}

fn poll_external(state: &mut State) -> bool {
    state.host.external.enabled && state.poll_external_queues()
}

fn external_pending(state: &State) -> bool {
    state.store.session_sync.read.is_some()
}

fn extensions_pending(state: &State) -> bool {
    state.host.external.extensions.is_some()
}

fn async_io_pending(state: &State) -> bool {
    state.files.tree.pending_scans > 0
        || state.files.tree.pending_open > 0
        || state.files.tree.explorer.git_job.is_some()
        || state.code.diag.running
        || state.code.diag.rx.is_some()
}

fn emulator_pending(state: &State) -> bool {
    state.emulator_probe_pending() || state.mobile_probe_pending() || state.emulator_screen_active()
}

fn autosave_draft(state: &mut State) -> bool {
    state.autosave_draft();
    false
}

fn draft_pending(state: &State) -> bool {
    state.composer.draft_dirty || state.store.draft_write.borrow().is_some()
}

fn ipc_workers_pending(state: &State) -> bool {
    !state.app.platform.ipc_workers.is_empty()
}
