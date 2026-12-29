//! Single registry of the state's per-frame pollers and background jobs.
//!
//! [`JOBS`] is the ordered list `State::tick` runs. Each [`JobSlot`] names the fields it owns
//! (`covers_fields`) and the poll functions it drives (`covers_polls`), and supplies
//! [`PendingJob::is_pending`] so `has_pending_io`, `idle_poll_interval` and
//! `settle_background_jobs` read the same registry. Adding a job means adding one slot here; the
//! registration test fails when a worker field or `poll_*` function is left out.

use std::sync::LazyLock;
use std::sync::atomic::Ordering;

use crate::State;

/// One registered job or tick step.
pub(crate) trait PendingJob {
    /// Stable identifier, also used by diagnostics and the registration test.
    fn name(&self) -> &'static str;
    /// True while work that only a poll notices finishing is in flight.
    fn is_pending(&self, state: &State) -> bool;
    /// Advance the poll once; true when something visible changed.
    fn poll(&self, state: &mut State) -> bool;
    /// Whether `settle_background_jobs` waits for this slot. Long-lived streams and timers do not.
    fn settle(&self) -> bool;
}

/// A registered tick step.
#[derive(Clone, Copy)]
pub(crate) struct JobSlot {
    pub(crate) name: &'static str,
    /// Source fields this slot owns (used by the registration test).
    #[allow(dead_code, reason = "read by the registration test")]
    pub(crate) covers_fields: &'static [&'static str],
    /// `poll_*` functions this slot drives (used by the registration test).
    #[allow(dead_code, reason = "read by the registration test")]
    pub(crate) covers_polls: &'static [&'static str],
    pending: Option<fn(&State) -> bool>,
    poll: fn(&mut State) -> bool,
    settle: bool,
}

impl PendingJob for JobSlot {
    fn name(&self) -> &'static str {
        self.name
    }

    fn is_pending(&self, state: &State) -> bool {
        self.pending.is_some_and(|pending| pending(state))
    }

    fn poll(&self, state: &mut State) -> bool {
        (self.poll)(state)
    }

    fn settle(&self) -> bool {
        self.settle
    }
}

pub(in crate::tick) const fn slot(
    name: &'static str,
    covers_fields: &'static [&'static str],
    covers_polls: &'static [&'static str],
    pending: Option<fn(&State) -> bool>,
    poll: fn(&mut State) -> bool,
    settle: bool,
) -> JobSlot {
    JobSlot {
        name,
        covers_fields,
        covers_polls,
        pending,
        poll,
        settle,
    }
}

/// The ordered tick registry: the frozen base slots, then each owner's slots
/// (`tick/jobs_parts/<owner>.rs`). A slot is polled every tick; `is_pending` feeds
/// `has_pending_io`; slots with `settle` are awaited by `settle_background_jobs`.
pub(crate) static JOBS: LazyLock<Vec<JobSlot>> = LazyLock::new(|| {
    let mut all = BASE_JOBS.to_vec();
    all.extend(super::jobs_parts::slots());
    all
});

/// The frozen base slots. Do not add rows here: add them to `tick/jobs_parts/<owner>.rs`.
const BASE_JOBS: &[JobSlot] = &[
    slot("workbench_save", &[], &[], None, save_workbench, false),
    slot(
        "save_worker",
        &["SaveWorker.rx"],
        &["poll_save_worker"],
        Some(save_pending),
        poll_save,
        true,
    ),
    slot(
        "file_jobs",
        &["FileOps.file_jobs", "FileJob.job"],
        &["poll_file_jobs"],
        Some(file_jobs_pending),
        poll_file_jobs,
        true,
    ),
    slot("flush_save", &[], &[], None, flush_save, false),
    slot("hydrate_cold", &[], &[], None, hydrate_cold, false),
    slot(
        "evict_cold",
        &["PersistState.spill_job"],
        &[],
        None,
        evict_cold,
        false,
    ),
    slot("view_jobs", &[], &[], None, view_jobs, false),
    slot("keepawake", &[], &[], None, keepawake, false),
    slot("status_age", &[], &[], None, age_status, false),
    // The Enter that follows a message pasted into a terminal agent.
    slot(
        "agent_handoff",
        &[],
        &["poll_agent_handoff"],
        Some(handoff_pending),
        poll_handoff,
        false,
    ),
    slot(
        "workspace_reveal",
        &[],
        &["poll_workspace_reveal"],
        None,
        poll_workspace_reveal,
        false,
    ),
    slot("toasts", &[], &["poll_toasts"], None, poll_toasts, false),
    slot(
        "clipboard_image",
        &["ClipboardImage.rx"],
        &["poll_clipboard_image"],
        Some(clipboard_image_pending),
        poll_clipboard_image,
        true,
    ),
    slot(
        "attach_picker",
        &["AttachPicker.rx"],
        &["poll_attach_picker"],
        Some(attach_picker_pending),
        poll_attach_picker,
        false,
    ),
    slot(
        "plugin_calls",
        &["Call.job", "CatalogUi.job"],
        &["poll_plugin_calls", "poll_plugin_catalog"],
        Some(plugin_calls_pending),
        poll_plugin_calls,
        false,
    ),
    slot("tooltip", &[], &[], None, tooltip, false),
    slot(
        "slash_popup",
        &[],
        &["poll_slash_popup"],
        None,
        poll_slash_popup,
        false,
    ),
    slot(
        "mention_popup",
        &[],
        &["poll_mention_popup"],
        None,
        poll_mention_popup,
        false,
    ),
    slot(
        "external_queues",
        &["SessionSync.read", "ExternalRead.job"],
        &[
            "poll_external_queues",
            "poll_external_sessions",
            "poll_cli_queue",
            "poll_companion_approvals",
            "poll_secret_cards",
            "poll_answer_guard",
        ],
        Some(external_pending),
        poll_external,
        false,
    ),
    slot(
        "format_job",
        &["EditorToolsState.format_job", "FormatJob.job"],
        &["poll_format_job"],
        Some(format_pending),
        poll_format,
        true,
    ),
    slot(
        "viewer_ext",
        &["ViewerExt.job", "ExtJob.job", "Kernel.events"],
        &["poll_viewer_ext", "poll_notebook_kernel"],
        Some(viewer_ext_pending),
        poll_viewer_ext,
        true,
    ),
    slot(
        "automation_job",
        &["AutomationState.automation_job"],
        &["poll_automation_job", "poll_automation_precheck"],
        Some(automation_pending),
        poll_automation_job,
        true,
    ),
    slot(
        "lsp_job",
        &[
            "EditorToolsState.lsp_job",
            "ApplyJob.job",
            "LspExtras.apply",
        ],
        &[
            "poll_lsp_job",
            "poll_lsp_apply",
            "poll_parked_servers",
            "poll_lsp_format_deadline",
            "poll_lsp_decor",
        ],
        Some(lsp_pending),
        poll_lsp,
        true,
    ),
    slot(
        "debug",
        &[],
        &["poll_debug", "poll_prelaunch", "poll_active_session"],
        None,
        poll_debug,
        false,
    ),
    slot(
        "quick_job",
        &["Palette.quick_job", "QuickJob.job"],
        &["poll_quick_job"],
        Some(quick_pending),
        poll_quick,
        true,
    ),
    slot(
        "grep_job",
        &["FileOps.grep_job", "GrepJob.job"],
        &["poll_grep_job"],
        Some(grep_pending),
        poll_grep,
        true,
    ),
    slot(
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
    ),
    slot(
        "editor_disk",
        &[],
        &["poll_editor_disk"],
        None,
        poll_editor_disk,
        false,
    ),
    slot(
        "automations",
        &[],
        &["poll_automations"],
        None,
        poll_automations,
        false,
    ),
    slot(
        "terminal_restore",
        &["TerminalState.restore_job", "TerminalState.snapshot_job"],
        &["poll_terminal_restore", "poll_snapshot_save"],
        Some(restore_pending),
        poll_restore,
        true,
    ),
    slot(
        "extensions_load",
        &["ExtensionsLoad.job", "ExternalPollState.extensions"],
        &["poll_extensions_load"],
        Some(extensions_pending),
        poll_extensions,
        true,
    ),
    slot(
        "terminal_session",
        &["TerminalCwd.job"],
        &[
            "poll_terminal",
            "poll_terminal_session",
            "poll_terminal_cwd",
        ],
        None,
        poll_terminal,
        false,
    ),
    slot(
        "turn_events",
        &["Run.rx"],
        &["poll_turn_events", "poll_stopping"],
        None,
        poll_turn,
        false,
    ),
    slot(
        "hook_failures",
        &["ApprovalState.hook_rx"],
        &["poll_hook_failures"],
        Some(hooks_pending),
        poll_hooks,
        false,
    ),
    slot("approval_gate", &[], &[], Some(gate_pending), noop, false),
    slot(
        "agents",
        &["AgentRun.rx"],
        &["poll_agents"],
        None,
        poll_agents,
        false,
    ),
    slot(
        "agent_launch",
        &[
            "AgentLaunchState.detect_job",
            "AgentLaunchState.sessions_job",
            "HibernateState.scan",
            "MaintainState.release_job",
            "RegistryState.job",
        ],
        &[
            "poll_agent_launch",
            "poll_agent_track",
            "poll_post_start",
            "poll_agent_hibernation",
            "poll_agent_maintain",
            "poll_release_job",
            "poll_command_run",
            "poll_agent_registry",
        ],
        Some(agent_launch_pending),
        poll_agent_launch,
        true,
    ),
    slot(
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
    ),
    slot("notes", &[], &["poll_notes"], None, poll_notes, false),
    slot(
        "dap",
        &["DapState.rx"],
        &["poll_dap"],
        None,
        poll_dap,
        false,
    ),
    slot(
        "tasks",
        &[],
        &["poll_tasks"],
        Some(tasks_pending),
        poll_tasks,
        true,
    ),
    slot(
        "held_turns",
        &["HeldWait.job"],
        &["poll_held_turns"],
        Some(held_turns_pending),
        poll_held_turns,
        true,
    ),
    slot(
        "workspace_info",
        &["WorkspaceInfo.branch_job", "WorkspaceInfo.host_job"],
        &["poll_workspace_info"],
        Some(workspace_info_pending),
        poll_workspace_info,
        true,
    ),
    slot(
        "scm",
        &[
            "ScmState.refresh",
            "ScmState.refs_job",
            "RefreshJob.job",
            "RefsJob.job",
            "ScmDepth.jobs",
            "DepthJob.job",
        ],
        &["poll_scm", "poll_depth"],
        Some(scm_pending),
        poll_scm,
        false,
    ),
    slot(
        "diff",
        &[
            "DiffView.job",
            "DiffJob.job",
            "ConflictView.job",
            "ConflictJob.job",
        ],
        &[
            "poll_diff",
            "poll_diff_wrap",
            "poll_diff_job",
            "poll_conflict_job",
        ],
        Some(diff_pending),
        poll_diff,
        true,
    ),
    slot(
        "notes_save",
        &["ReviewNotes.save"],
        &["poll_notes_save"],
        Some(notes_save_pending),
        poll_notes_save,
        true,
    ),
    slot(
        "nav",
        &[
            "CreateState.branches_job",
            "CreateState.link_job",
            "CreateState.run",
            "CreateState.tracker_job",
            "CreateRun.job",
            "ListState.job",
            "PortsState.job",
            "PrCache.job",
            "RemoveRun.job",
            "CloneRun.job",
            "TaskState.job",
            "BlameState.running",
        ],
        &[
            "poll_nav",
            "poll_create",
            "poll_cleanup",
            "poll_add_repo",
            "poll_task_group",
            "poll_setup_guide",
            "poll_workspace_list",
            "poll_ports",
            "poll_blame",
            "poll_prs",
        ],
        Some(nav_pending),
        poll_nav,
        // The workspace, ports and PR scans it starts cannot change a headless frame and may
        // outlast the settle budget in a checkout with many worktrees; the tick still polls them.
        false,
    ),
    slot(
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
    ),
    slot(
        "browser",
        &[],
        &["browser_poll"],
        Some(browser_pending),
        browser_poll,
        false,
    ),
    slot(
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
    ),
    slot(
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
    ),
    slot("pet", &[], &["poll_pet"], None, poll_pet, false),
    slot("themes", &[], &["poll_themes"], None, poll_themes, false),
    slot(
        "autosave_draft",
        &["PersistState.draft_write", "WriteJob.after"],
        &["poll_draft_write"],
        Some(draft_pending),
        autosave_draft,
        false,
    ),
    slot(
        "platform",
        &["UpdateFlow.job", "UpdateFlow.auto_job"],
        &["poll_update_jobs"],
        Some(platform_pending),
        poll_platform,
        false,
    ),
];

fn noop(_: &mut State) -> bool {
    false
}

fn platform_pending(state: &State) -> bool {
    state.platform_has_pending_jobs()
}

fn poll_platform(state: &mut State) -> bool {
    state.platform_tick()
}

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

fn keepawake(state: &mut State) -> bool {
    state.sync_keepawake()
}

fn age_status(state: &mut State) -> bool {
    state.age_status()
}

fn poll_workspace_reveal(state: &mut State) -> bool {
    state.poll_workspace_reveal()
}

fn tooltip(state: &mut State) -> bool {
    state.frame.tick_tooltip()
}

fn poll_slash_popup(state: &mut State) -> bool {
    state.poll_slash_popup()
}

fn poll_mention_popup(state: &mut State) -> bool {
    state.poll_mention_popup()
}

fn poll_toasts(state: &mut State) -> bool {
    state.tick_toasts()
}

fn poll_attach_picker(state: &mut State) -> bool {
    state.poll_attach_picker()
}

fn attach_picker_pending(state: &State) -> bool {
    state.attach_picker_pending()
}

fn plugin_calls_pending(state: &State) -> bool {
    state.plugin_calls_pending() || state.plugin_catalog_pending()
}

fn poll_plugin_calls(state: &mut State) -> bool {
    state.poll_plugin_calls()
}

fn poll_clipboard_image(state: &mut State) -> bool {
    state.poll_clipboard_image()
}

fn clipboard_image_pending(state: &State) -> bool {
    state.clipboard_image_pending()
}

fn autosave_draft(state: &mut State) -> bool {
    state.autosave_draft();
    false
}

fn poll_external(state: &mut State) -> bool {
    state.host.external.enabled && state.poll_external_queues()
}

fn poll_automations(state: &mut State) -> bool {
    !state.host.scene_fixed && state.host.external.enabled && state.poll_automations()
}

fn poll_format(state: &mut State) -> bool {
    state.poll_format_job()
}

fn poll_viewer_ext(state: &mut State) -> bool {
    state.poll_viewer_ext()
}

fn poll_automation_job(state: &mut State) -> bool {
    state.poll_automation_job()
}

fn poll_lsp(state: &mut State) -> bool {
    state.poll_lsp_job()
}

fn poll_debug(state: &mut State) -> bool {
    state.poll_debug()
}

fn poll_quick(state: &mut State) -> bool {
    state.poll_quick_job()
}

fn poll_grep(state: &mut State) -> bool {
    state.poll_grep_job()
}

fn poll_search(state: &mut State) -> bool {
    state.poll_search_panel()
}

fn poll_editor_disk(state: &mut State) -> bool {
    state.poll_editor_disk()
}

fn poll_restore(state: &mut State) -> bool {
    state.settle_deferred_terminals() | state.poll_terminal_restore()
}

fn poll_extensions(state: &mut State) -> bool {
    state.poll_extensions_load()
}

fn poll_terminal(state: &mut State) -> bool {
    state.poll_terminal()
}

fn poll_turn(state: &mut State) -> bool {
    state.poll_turn_events()
}

fn poll_hooks(state: &mut State) -> bool {
    state.poll_hook_failures()
}

fn poll_agents(state: &mut State) -> bool {
    state.poll_agents()
}

fn poll_agent_launch(state: &mut State) -> bool {
    state.poll_agent_launch()
}

fn poll_async_io(state: &mut State) -> bool {
    state.poll_async_io()
}

fn poll_notes(state: &mut State) -> bool {
    state.poll_notes()
}

fn poll_dap(state: &mut State) -> bool {
    state.poll_dap()
}

fn poll_tasks(state: &mut State) -> bool {
    state.poll_tasks()
}

fn held_turns_pending(state: &State) -> bool {
    state.chat.held_wait.is_some()
}

fn poll_held_turns(state: &mut State) -> bool {
    state.poll_held_turns()
}

fn poll_workspace_info(state: &mut State) -> bool {
    state.poll_workspace_info()
}

fn poll_scm(state: &mut State) -> bool {
    state.poll_scm()
}

fn poll_diff(state: &mut State) -> bool {
    state.poll_diff()
}

fn poll_handoff(state: &mut State) -> bool {
    state.poll_agent_handoff()
}

fn poll_notes_save(state: &mut State) -> bool {
    state.poll_notes_save()
}

fn poll_nav(state: &mut State) -> bool {
    state.poll_nav()
}

fn poll_settings_ui(state: &mut State) -> bool {
    state.poll_settings_ui()
}

fn emulator_pending(state: &State) -> bool {
    state.emulator_probe_pending() || state.mobile_probe_pending() || state.emulator_screen_active()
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

fn poll_pet(state: &mut State) -> bool {
    state.poll_pet()
}

fn browser_poll(state: &mut State) -> bool {
    state.browser_poll()
}

fn browser_pending(state: &State) -> bool {
    state.browser_live_pending()
}

fn poll_themes(state: &mut State) -> bool {
    state.poll_themes()
}

fn poll_save(state: &mut State) -> bool {
    state.poll_save_worker()
}

fn poll_file_jobs(state: &mut State) -> bool {
    state.poll_file_jobs()
}

fn save_pending(state: &State) -> bool {
    state.save_worker_pending()
}

fn file_jobs_pending(state: &State) -> bool {
    !state.files.file_jobs.is_empty()
}

fn format_pending(state: &State) -> bool {
    state.code.tools.format_job.is_some()
}

fn viewer_ext_pending(state: &State) -> bool {
    state.viewer_ext_pending()
}

fn automation_pending(state: &State) -> bool {
    state.automation.automation_job.is_some() || !state.automation.automation_inflight.is_empty()
}

fn lsp_pending(state: &State) -> bool {
    state.code.tools.lsp_job.is_some() || state.code.tools.lsp_x.apply.is_some()
}

fn quick_pending(state: &State) -> bool {
    state.palette.quick_job.is_some()
}

fn grep_pending(state: &State) -> bool {
    state.files.grep_job.is_some()
}

fn search_pending(state: &State) -> bool {
    state.files.search_panel.is_running() || state.files.search_panel.is_replacing()
}

fn restore_pending(state: &State) -> bool {
    state.terms.term.restore_job.is_some() || state.terms.term.snapshot_job.is_some()
}

fn extensions_pending(state: &State) -> bool {
    state.host.external.extensions.is_some()
}

fn hooks_pending(state: &State) -> bool {
    state.chat.approval.hooks_running.load(Ordering::SeqCst) > 0
}

fn gate_pending(state: &State) -> bool {
    state.chat.approval.gate.pending_count() > 0
}

fn agent_launch_pending(state: &State) -> bool {
    state.agent_launch_pending()
}

fn async_io_pending(state: &State) -> bool {
    state.files.tree.pending_scans > 0
        || state.files.tree.pending_open > 0
        || state.files.tree.explorer.git_job.is_some()
        || state.code.diag.running
        || state.code.diag.rx.is_some()
}

fn tasks_pending(state: &State) -> bool {
    !state.host.tasks.is_empty()
}

fn workspace_info_pending(state: &State) -> bool {
    state.info_jobs_pending()
}

fn scm_pending(state: &State) -> bool {
    state.scm_pending()
}

fn diff_pending(state: &State) -> bool {
    state
        .scm
        .diff
        .as_ref()
        .is_some_and(|diff| diff.job.is_some())
        || state
            .scm
            .conflict
            .as_ref()
            .is_some_and(|view| view.job.is_some())
}

fn handoff_pending(state: &State) -> bool {
    state.handoff_pending()
}

fn notes_save_pending(state: &State) -> bool {
    state.notes_save_pending()
}

fn nav_pending(state: &State) -> bool {
    state.nav_pending()
}

fn external_pending(state: &State) -> bool {
    state.store.session_sync.read.is_some()
}

fn draft_pending(state: &State) -> bool {
    state.composer.draft_dirty || state.store.draft_write.borrow().is_some()
}

impl State {
    /// True while any registered slot other than `ignored` is pending.
    pub(crate) fn pending_work_except(&self, ignored: &str) -> bool {
        JOBS.iter()
            .any(|slot| slot.name() != ignored && slot.is_pending(self))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;

    fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name == "tests") {
                    continue;
                }
                source_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name == "tests.rs" || name.ends_with("_tests.rs") {
                    continue;
                }
                out.push(path);
            }
        }
    }

    /// Next `(owner, body)` of a struct in `source` from `*cursor` on; advances past the body.
    fn next_struct<'a>(source: &'a str, cursor: &mut usize) -> Option<(&'a str, &'a str)> {
        let bytes = source.as_bytes();
        let found = source[*cursor..].find("struct ")?;
        let start = *cursor + found + "struct ".len();
        let mut name_end = start;
        while name_end < bytes.len()
            && (bytes[name_end].is_ascii_alphanumeric() || bytes[name_end] == b'_')
        {
            name_end += 1;
        }
        let owner = &source[start..name_end];
        let brace_rel = source[name_end..].find('{')?;
        let brace = name_end + brace_rel;
        let mut depth = 0usize;
        let mut end = brace;
        for (offset, ch) in source[brace..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = brace + offset;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body_end = end.max(brace + 1);
        *cursor = body_end;
        Some((owner, &source[brace + 1..body_end]))
    }

    /// Top-level fields of a struct body, each trimmed with comments and attributes removed.
    fn struct_fields(body: &str) -> Vec<String> {
        let mut field = String::new();
        let mut nested = 0usize;
        let mut fields = Vec::new();
        for ch in body.chars() {
            match ch {
                '{' => nested += 1,
                '}' => nested = nested.saturating_sub(1),
                ',' if nested == 0 => fields.push(std::mem::take(&mut field)),
                _ if nested == 0 => field.push(ch),
                _ => {}
            }
        }
        fields.push(field);
        fields
            .into_iter()
            .map(|text| {
                let cleaned: Vec<&str> = text
                    .lines()
                    .map(str::trim)
                    .filter(|line| {
                        !line.is_empty() && !line.starts_with("//") && !line.starts_with("#[")
                    })
                    .collect();
                cleaned.join(" ")
            })
            .collect()
    }

    /// `(field name, field type)` when `field` declares a valid field name and a type.
    fn field_name_and_type(field: &str) -> Option<(&str, &str)> {
        let (field_name, field_type) = field.split_once(':')?;
        let field_name = field_name
            .rsplit([' ', '\t', '\n'])
            .next()
            .unwrap_or("")
            .trim();
        if field_name.is_empty()
            || !field_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        Some((field_name, field_type))
    }

    /// True when the field names or holds a background job or channel.
    fn is_job_field(field_name: &str, field_type: &str) -> bool {
        let words: Vec<&str> = field_type
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|word| !word.is_empty())
            .collect();
        if words.contains(&"Sender") || words.contains(&"bool") {
            return false;
        }
        words
            .iter()
            .any(|word| *word == "Job" || word.ends_with("Job"))
            || words.contains(&"Receiver")
            || field_name.ends_with("_job")
            || field_name.ends_with("_rx")
    }

    /// `(struct, field)` pairs whose type names or holds a background job or channel.
    fn job_fields(source: &str, out: &mut Vec<(String, String)>) {
        let mut cursor = 0;
        while let Some((owner, body)) = next_struct(source, &mut cursor) {
            for field in struct_fields(body) {
                let Some((field_name, field_type)) = field_name_and_type(&field) else {
                    continue;
                };
                if is_job_field(field_name, field_type) {
                    out.push((owner.to_owned(), field_name.to_owned()));
                }
            }
        }
    }

    fn poll_functions(source: &str, out: &mut Vec<String>) {
        let mut cursor = 0;
        while let Some(found) = source[cursor..].find("fn poll_") {
            let start = cursor + found + "fn ".len();
            let mut end = start;
            let bytes = source.as_bytes();
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            out.push(source[start..end].to_owned());
            cursor = end;
        }
    }

    #[test]
    fn every_job_field_and_poll_is_registered() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        source_files(&root, &mut files);
        assert!(!files.is_empty(), "source files found");

        let mut fields = Vec::new();
        let mut polls = Vec::new();
        for path in &files {
            let Ok(source) = fs::read_to_string(path) else {
                continue;
            };
            if path.ends_with("tick/jobs.rs") {
                continue;
            }
            job_fields(&source, &mut fields);
            // A part file's wrapper functions are not state pollers; its slots name the real ones.
            if !path
                .parent()
                .is_some_and(|dir| dir.ends_with("tick/jobs_parts"))
            {
                poll_functions(&source, &mut polls);
            }
        }

        let covered_fields: HashSet<&str> = JOBS
            .iter()
            .flat_map(|slot| slot.covers_fields.iter().copied())
            .collect();
        let covered_polls: HashSet<&str> = JOBS
            .iter()
            .flat_map(|slot| slot.covers_polls.iter().copied())
            .collect();
        let mut seen = HashSet::new();
        for slot in JOBS.iter() {
            assert!(
                seen.insert(slot.name()),
                "duplicate job slot name {}",
                slot.name()
            );
        }

        let unregistered_fields: Vec<&(String, String)> = fields
            .iter()
            .filter(|(owner, field)| {
                let qualified = format!("{owner}.{field}");
                !covered_fields.contains(qualified.as_str())
                    && !covered_fields.contains(field.as_str())
            })
            .collect();
        assert!(
            unregistered_fields.is_empty(),
            "job fields missing from the tick registry: {unregistered_fields:?}"
        );

        let unregistered_polls: Vec<&str> = polls
            .iter()
            .filter(|poll| !covered_polls.contains(poll.as_str()))
            .map(String::as_str)
            .collect();
        assert!(
            unregistered_polls.is_empty(),
            "poll_* functions missing from the tick registry: {unregistered_polls:?}"
        );
    }

    /// Headless `--snap`/`--tree` wait only for work that changes the frame; the nav scans can
    /// outlast the settle budget in a checkout with many worktrees, so the tick polls that slot
    /// but nothing awaits it.
    #[test]
    fn the_nav_scan_slot_is_not_awaited_by_headless_settle() {
        let nav = JOBS.iter().find(|slot| slot.name == "nav");
        assert!(nav.is_some_and(|slot| !slot.settle()));
    }

    #[test]
    fn settled_slots_report_when_they_are_pending() {
        for slot in JOBS.iter() {
            if slot.settle() {
                assert!(
                    slot.pending.is_some(),
                    "settled slot {} must report pending",
                    slot.name()
                );
            }
        }
    }
}
