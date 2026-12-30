//! Tick slots of the editor, files and search.

use super::*;

pub(super) const FILE_JOBS: JobSlot = slot(
    "file_jobs",
    &["FileOps.file_jobs", "FileJob.job"],
    &["poll_file_jobs"],
    Some(file_jobs_pending),
    poll_file_jobs,
    true,
);

pub(super) const FORMAT_JOB: JobSlot = slot(
    "format_job",
    &["EditorToolsState.format_job", "FormatJob.job"],
    &["poll_format_job"],
    Some(format_pending),
    poll_format,
    true,
);

pub(super) const VIEWER_EXT: JobSlot = slot(
    "viewer_ext",
    &["ViewerExt.job", "ExtJob.job", "Kernel.events"],
    &["poll_viewer_ext", "poll_notebook_kernel"],
    Some(viewer_ext_pending),
    poll_viewer_ext,
    true,
);

pub(super) const LSP_JOB: JobSlot = slot(
    "lsp_job",
    &[
        "EditorToolsState.lsp_job",
        "ApplyJob.job",
        "LspExtras.apply",
    ],
    &[
        "poll_lsp_job",
        "poll_lsp_sessions",
        "poll_agent_lsp",
        "poll_lsp_apply",
        "poll_parked_servers",
        "poll_lsp_format_deadline",
        "poll_lsp_decor",
    ],
    Some(lsp_pending),
    poll_lsp,
    true,
);

pub(super) const DEBUG: JobSlot = slot(
    "debug",
    &[],
    &["poll_debug", "poll_prelaunch", "poll_active_session"],
    None,
    poll_debug,
    false,
);

pub(super) const QUICK_JOB: JobSlot = slot(
    "quick_job",
    &["Palette.quick_job", "QuickJob.job"],
    &["poll_quick_job"],
    Some(quick_pending),
    poll_quick,
    true,
);

pub(super) const RANKING: JobSlot = slot(
    "ranking",
    &["RankJob.job", "Slot.pending"],
    &["poll_ranking"],
    Some(ranking_pending),
    poll_ranking,
    true,
);

pub(super) const GREP_JOB: JobSlot = slot(
    "grep_job",
    &["FileOps.grep_job", "GrepJob.job"],
    &["poll_grep_job"],
    Some(grep_pending),
    poll_grep,
    true,
);

pub(super) const EDITOR_DISK: JobSlot = slot(
    "editor_disk",
    &[],
    &["poll_editor_disk"],
    None,
    poll_editor_disk,
    false,
);

pub(super) const DAP: JobSlot = slot(
    "dap",
    &["DapState.rx"],
    &["poll_dap"],
    None,
    poll_dap,
    false,
);

pub(super) const BACKGROUND_BUFFERS: JobSlot = slot(
    "background_buffers",
    &[],
    &["poll_background_buffers"],
    None,
    poll_background_buffers,
    false,
);

pub(super) const SAVE_JOB: JobSlot = slot(
    "save_job",
    &["EditorToolsState.save_job", "SaveFlight.job"],
    &["poll_save_job"],
    Some(editor_save_pending),
    poll_save_job,
    true,
);

pub(super) const FILE_DRAG: JobSlot = slot(
    "file_drag",
    &[],
    &["poll_file_drag"],
    Some(file_drag_pending),
    poll_file_drag,
    false,
);

pub(super) const MEDIA_PLAYER: JobSlot = slot(
    "media_player",
    &[],
    &["poll_media_player"],
    None,
    poll_media_player,
    false,
);

pub(super) const QUICK_SYMBOL: JobSlot = slot(
    "quick_symbol",
    &["QuickSymbolJob.job", "Palette.quick_symbol_job"],
    &["poll_quick_job"],
    None,
    poll_quick_symbol,
    false,
);

fn poll_file_jobs(state: &mut State) -> bool {
    state.poll_file_jobs()
}

fn file_jobs_pending(state: &State) -> bool {
    !state.files.file_jobs.is_empty()
}

fn poll_format(state: &mut State) -> bool {
    state.poll_format_job()
}

fn format_pending(state: &State) -> bool {
    state.code.tools.format_job.is_some()
}

fn poll_viewer_ext(state: &mut State) -> bool {
    state.poll_viewer_ext()
}

fn viewer_ext_pending(state: &State) -> bool {
    state.viewer_ext_pending()
}

fn poll_lsp(state: &mut State) -> bool {
    state.poll_lsp_job()
}

fn lsp_pending(state: &State) -> bool {
    let tools = &state.code.tools;
    tools.lsp_job.is_some() || tools.lsp_x.apply.is_some() || tools.agent_lsp.has_work()
}

fn poll_debug(state: &mut State) -> bool {
    state.poll_debug()
}

fn poll_quick(state: &mut State) -> bool {
    state.poll_quick_job()
}

fn poll_ranking(state: &mut State) -> bool {
    state.poll_ranking()
}

fn ranking_pending(state: &State) -> bool {
    state.palette.quick_rank.busy()
        || state.palette.mention_rank.busy()
        || state.palette.omnibox_rank.busy()
}

fn quick_pending(state: &State) -> bool {
    state.palette.quick_job.is_some()
}

fn poll_grep(state: &mut State) -> bool {
    state.poll_grep_job()
}

fn grep_pending(state: &State) -> bool {
    state.files.grep_job.is_some()
}

fn poll_editor_disk(state: &mut State) -> bool {
    state.poll_editor_disk()
}

fn poll_dap(state: &mut State) -> bool {
    state.poll_dap()
}

fn poll_background_buffers(state: &mut State) -> bool {
    state.poll_background_buffers()
}

fn editor_save_pending(state: &State) -> bool {
    state.editor_save_in_flight()
}

fn poll_save_job(state: &mut State) -> bool {
    state.poll_save_job()
}

fn file_drag_pending(state: &State) -> bool {
    state.file_drag_active()
}

fn poll_file_drag(state: &mut State) -> bool {
    state.poll_file_drag()
}

fn poll_media_player(state: &mut State) -> bool {
    state.poll_media_player()
}

fn poll_quick_symbol(state: &mut State) -> bool {
    state.poll_quick_job()
}
