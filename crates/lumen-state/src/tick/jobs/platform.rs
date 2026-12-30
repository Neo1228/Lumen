//! Tick slots of the app shell and platform services.

use super::*;

pub(super) const WORKBENCH_SAVE: JobSlot =
    slot("workbench_save", &[], &[], None, save_workbench, false);

pub(super) const SAVE_WORKER: JobSlot = slot(
    "save_worker",
    &["SaveWorker.rx"],
    &["poll_save_worker"],
    Some(save_pending),
    poll_save,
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

pub(super) const KEEPAWAKE: JobSlot = slot("keepawake", &[], &[], None, keepawake, false);

pub(super) const STATUS_AGE: JobSlot = slot("status_age", &[], &[], None, age_status, false);

pub(super) const TOASTS: JobSlot = slot("toasts", &[], &["poll_toasts"], None, poll_toasts, false);

pub(super) const PLUGIN_CALLS: JobSlot = slot(
    "plugin_calls",
    &["Call.job", "CatalogUi.job"],
    &["poll_plugin_calls", "poll_plugin_catalog"],
    Some(plugin_calls_pending),
    poll_plugin_calls,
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
    poll_extensions,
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
    poll_async_io,
    true,
);

pub(super) const SETTINGS_UI: JobSlot = slot(
    "settings_ui",
    &[
        "EmulatorUi.pending",
        "MobileUi.tailscale_rx",
        "MobileUi.tailscale_job",
        "EmulatorStream.messages",
    ],
    &[
        "poll_settings_ui",
        "poll_settings_mobile",
        "poll_auto_fetch",
        "poll_emulator",
        "poll_emulator_screen",
    ],
    Some(emulator_pending),
    poll_settings_ui,
    false,
);

pub(super) const BROWSER: JobSlot = slot(
    "browser",
    &[],
    &["browser_poll"],
    Some(browser_pending),
    browser_poll,
    false,
);

pub(super) const PET: JobSlot = slot("pet", &[], &["poll_pet"], None, poll_pet, false);

pub(super) const THEMES: JobSlot = slot("themes", &[], &["poll_themes"], None, poll_themes, false);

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
    Some(recovery_pending),
    recovery_tick,
    false,
);

pub(super) const PLATFORM: JobSlot = slot(
    "platform",
    &["UpdateFlow.job", "UpdateFlow.auto_job"],
    &["poll_update_jobs"],
    Some(platform_pending),
    poll_platform,
    false,
);

pub(super) const IPC_WORKERS: JobSlot = slot(
    "ipc_workers",
    &["PlatformState.ipc_workers"],
    &["poll_ipc_workers"],
    Some(ipc_workers_pending),
    poll_ipc_workers,
    true,
);

pub(super) const PERF_NOTICES: JobSlot = slot(
    "perf_notices",
    &["PerfNotices.disk_job"],
    &["poll_disk_notice"],
    None,
    perf_notices_tick,
    false,
);

pub(super) const REMOTE_LOCKS: JobSlot = slot(
    "remote_locks",
    &["RemoteHostsUi.lock_job"],
    &["poll_remote_locks"],
    Some(remote_locks_pending),
    poll_remote_locks,
    true,
);

fn save_workbench(state: &mut State) -> bool {
    state.save_if_workbench_changed();
    false
}

fn poll_save(state: &mut State) -> bool {
    state.poll_save_worker()
}

fn save_pending(state: &State) -> bool {
    state.save_worker_pending()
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

fn keepawake(state: &mut State) -> bool {
    state.sync_keepawake()
}

fn age_status(state: &mut State) -> bool {
    state.age_status()
}

fn poll_toasts(state: &mut State) -> bool {
    state.tick_toasts()
}

fn plugin_calls_pending(state: &State) -> bool {
    state.plugin_calls_pending() || state.plugin_catalog_pending()
}

fn poll_plugin_calls(state: &mut State) -> bool {
    state.poll_plugin_calls()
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

fn poll_extensions(state: &mut State) -> bool {
    state.poll_extensions_load()
}

fn extensions_pending(state: &State) -> bool {
    state.host.external.extensions.is_some()
}

fn poll_async_io(state: &mut State) -> bool {
    state.poll_async_io()
}

fn async_io_pending(state: &State) -> bool {
    state.files.tree.pending_scans > 0
        || state.files.tree.pending_open > 0
        || state.files.tree.explorer.git_job.is_some()
        || state.code.diag.running
        || state.code.diag.rx.is_some()
}

fn poll_settings_ui(state: &mut State) -> bool {
    state.poll_settings_ui()
}

fn emulator_pending(state: &State) -> bool {
    state.emulator_probe_pending() || state.mobile_probe_pending() || state.emulator_screen_active()
}

fn browser_poll(state: &mut State) -> bool {
    state.browser_poll()
}

fn browser_pending(state: &State) -> bool {
    state.browser_live_pending()
}

fn poll_pet(state: &mut State) -> bool {
    state.poll_pet()
}

fn poll_themes(state: &mut State) -> bool {
    state.poll_themes()
}

fn autosave_draft(state: &mut State) -> bool {
    state.autosave_draft();
    false
}

fn recovery_tick(state: &mut State) -> bool {
    state.recovery_tick()
}

fn recovery_pending(state: &State) -> bool {
    state.recovery_pending()
}

fn draft_pending(state: &State) -> bool {
    state.composer.draft_dirty || state.store.draft_write.borrow().is_some()
}

fn platform_pending(state: &State) -> bool {
    state.platform_has_pending_jobs()
}

fn poll_platform(state: &mut State) -> bool {
    state.platform_tick()
}

fn poll_ipc_workers(state: &mut State) -> bool {
    state.poll_ipc_workers()
}

fn ipc_workers_pending(state: &State) -> bool {
    !state.app.platform.ipc_workers.is_empty()
}

fn perf_notices_tick(state: &mut State) -> bool {
    state.check_perf_notices()
}

fn remote_locks_pending(state: &State) -> bool {
    state.remote_locks_pending()
}

fn poll_remote_locks(state: &mut State) -> bool {
    state.poll_remote_locks()
}
