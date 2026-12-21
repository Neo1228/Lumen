//! The message catalog: stable ids and English source templates.
//!
//! [`BASE`] is the frozen set of ids that existed before the per-owner layout: entries are sorted
//! by id (the test checks it). New ids live in `parts/<owner>.rs` (see [`super::parts`]); the
//! readable catalog, [`catalog`], is both merged once and looked up by binary search. Every other
//! language is a sparse overlay in `lang_<code>.rs` (see [`super::language`]) plus the part
//! files; a message missing from an overlay falls back to the English source at runtime.
//!
//! **Do not add entries here.** Add them to the part file of the agent that owns the change.

use super::Language;

/// One message: a stable id and the English source template.
#[derive(Clone, Copy, Debug)]
pub struct Message {
    pub id: &'static str,
    pub source: &'static str,
}

impl Message {
    /// The template for `language`, falling back to the English source.
    pub fn template(&self, language: Language) -> &'static str {
        super::language::template_for(language, self.id, self.source)
    }
}

/// The frozen base messages, sorted by id.
pub(super) static BASE: &[Message] = &[
    Message {
        id: "about.about_settings",
        source: "About settings",
    },
    Message {
        id: "about.check_updates",
        source: "Check for updates",
    },
    Message {
        id: "about.checking",
        source: "Checking for updates…",
    },
    Message {
        id: "about.close",
        source: "Close",
    },
    Message {
        id: "about.close_dialog",
        source: "Close dialog",
    },
    Message {
        id: "about.idle_hint",
        source: "Check the configured release feed for a newer version.",
    },
    Message {
        id: "about.no_channel",
        source: "no update channel configured",
    },
    Message {
        id: "about.platform",
        source: "Platform",
    },
    Message {
        id: "about.release_feed",
        source: "Release feed",
    },
    Message {
        id: "about.title",
        source: "About Lumen",
    },
    Message {
        id: "about.up_to_date",
        source: "Up to date · newest release {latest}",
    },
    Message {
        id: "about.update_available",
        source: "Update available: {latest}",
    },
    Message {
        id: "about.update_available_url",
        source: "Update available: {latest} · {url}",
    },
    Message {
        id: "about.update_channel",
        source: "Update channel",
    },
    Message {
        id: "about.version",
        source: "Version",
    },
    Message {
        id: "about.version_line",
        source: "{version} {app_version} · {build}",
    },
    Message {
        id: "access.approval_needed",
        source: "Approval needed: {detail}",
    },
    Message {
        id: "access.assistant_responding",
        source: "Assistant is responding",
    },
    Message {
        id: "access.response_complete",
        source: "Response complete",
    },
    Message {
        id: "access.streaming",
        source: "Streaming: …{tail}",
    },
    Message {
        id: "addrepo.added",
        source: "Added {path}",
    },
    Message {
        id: "addrepo.back",
        source: "Back",
    },
    Message {
        id: "addrepo.cancel",
        source: "Cancel",
    },
    Message {
        id: "addrepo.clone.button",
        source: "Clone",
    },
    Message {
        id: "addrepo.clone.desc",
        source: "Download a repository with git.",
    },
    Message {
        id: "addrepo.clone.hint",
        source: "Enter the Git URL and choose where to clone it.",
    },
    Message {
        id: "addrepo.clone.title",
        source: "Clone from URL",
    },
    Message {
        id: "addrepo.cloning",
        source: "Cloning…",
    },
    Message {
        id: "addrepo.create.button",
        source: "Create",
    },
    Message {
        id: "addrepo.create.desc",
        source: "Make a folder and run git init in it.",
    },
    Message {
        id: "addrepo.create.hint",
        source: "Lumen makes the folder and runs git init in it.",
    },
    Message {
        id: "addrepo.create.title",
        source: "Create a new project",
    },
    Message {
        id: "addrepo.err.auth",
        source: "Git could not sign in. Check the URL and your credentials (SSH key or credential helper).",
    },
    Message {
        id: "addrepo.err.cancelled",
        source: "Clone cancelled.",
    },
    Message {
        id: "addrepo.err.exists",
        source: "That folder already exists and is not empty.",
    },
    Message {
        id: "addrepo.err.failed",
        source: "Git failed without a message.",
    },
    Message {
        id: "addrepo.err.name_empty",
        source: "Enter a name for the project.",
    },
    Message {
        id: "addrepo.err.name_invalid",
        source: "A name cannot contain slashes or start with a dash.",
    },
    Message {
        id: "addrepo.err.network",
        source: "Could not reach the host. Check the network and the URL.",
    },
    Message {
        id: "addrepo.err.not_a_folder",
        source: "That path is not a folder.",
    },
    Message {
        id: "addrepo.err.not_found",
        source: "Repository not found. Check the URL.",
    },
    Message {
        id: "addrepo.err.parent_create",
        source: "Could not create the folder: {reason}",
    },
    Message {
        id: "addrepo.err.parent_empty",
        source: "Choose a parent folder.",
    },
    Message {
        id: "addrepo.err.parent_file",
        source: "The parent folder is a file.",
    },
    Message {
        id: "addrepo.err.path_empty",
        source: "Enter the folder to open.",
    },
    Message {
        id: "addrepo.err.url_empty",
        source: "Enter a Git URL.",
    },
    Message {
        id: "addrepo.err.url_invalid",
        source: "That does not look like a Git URL.",
    },
    Message {
        id: "addrepo.host",
        source: "Host",
    },
    Message {
        id: "addrepo.host_local",
        source: "This computer",
    },
    Message {
        id: "addrepo.host_local_mac",
        source: "Local Mac",
    },
    Message {
        id: "addrepo.host_menu",
        source: "Choose host",
    },
    Message {
        id: "addrepo.name",
        source: "Project name",
    },
    Message {
        id: "addrepo.name.placeholder",
        source: "my-project",
    },
    Message {
        id: "addrepo.open.button",
        source: "Open",
    },
    Message {
        id: "addrepo.open.desc",
        source: "Use a Git repository or folder already on this computer.",
    },
    Message {
        id: "addrepo.open.hint",
        source: "Enter the path of the folder.",
    },
    Message {
        id: "addrepo.open.title",
        source: "Open a folder",
    },
    Message {
        id: "addrepo.other",
        source: "Other ways to add",
    },
    Message {
        id: "addrepo.parent",
        source: "Parent folder",
    },
    Message {
        id: "addrepo.parent.placeholder",
        source: "/path/to/projects",
    },
    Message {
        id: "addrepo.path",
        source: "Folder path",
    },
    Message {
        id: "addrepo.preparing",
        source: "Preparing…",
    },
    Message {
        id: "addrepo.subtitle_empty",
        source: "Add a project to get started with Lumen.",
    },
    Message {
        id: "addrepo.target",
        source: "Will be created at {path}",
    },
    Message {
        id: "addrepo.title",
        source: "Add a project",
    },
    Message {
        id: "addrepo.url",
        source: "Git URL",
    },
    Message {
        id: "addrepo.url.placeholder",
        source: "https://github.com/user/repo.git",
    },
    Message {
        id: "agents.agents",
        source: "Agents",
    },
    Message {
        id: "agents.all_installed",
        source: "Every catalog agent is installed.",
    },
    Message {
        id: "agents.available",
        source: "Available to install",
    },
    Message {
        id: "agents.checking",
        source: "Checking…",
    },
    Message {
        id: "agents.close_catalog",
        source: "Close agent catalog",
    },
    Message {
        id: "agents.continue_hint",
        source: "Claude and Codex sessions for this workspace",
    },
    Message {
        id: "agents.continue_session",
        source: "Continue a session",
    },
    Message {
        id: "agents.copy",
        source: "Copy",
    },
    Message {
        id: "agents.detected_n",
        source: "{n} detected",
    },
    Message {
        id: "agents.detecting",
        source: "Detecting…",
    },
    Message {
        id: "agents.detecting_installed",
        source: "Detecting installed agents…",
    },
    Message {
        id: "agents.dismiss",
        source: "Dismiss",
    },
    Message {
        id: "agents.failed",
        source: "{name} failed",
    },
    Message {
        id: "agents.failure.action.copy_output",
        source: "Copy output",
    },
    Message {
        id: "agents.failure.action.enable_trust",
        source: "Trust folders",
    },
    Message {
        id: "agents.failure.action.install",
        source: "Copy install command",
    },
    Message {
        id: "agents.failure.action.sign_in",
        source: "Sign in",
    },
    Message {
        id: "agents.failure.action.sign_in_slash",
        source: "How to sign in",
    },
    Message {
        id: "agents.failure.kind.auth",
        source: "Not signed in",
    },
    Message {
        id: "agents.failure.kind.command_not_found",
        source: "Not installed",
    },
    Message {
        id: "agents.failure.kind.crash",
        source: "Crashed",
    },
    Message {
        id: "agents.failure.kind.exited",
        source: "Exited with an error",
    },
    Message {
        id: "agents.failure.kind.missing_runtime",
        source: "Runtime missing",
    },
    Message {
        id: "agents.failure.kind.network",
        source: "Network problem",
    },
    Message {
        id: "agents.failure.kind.permission_denied",
        source: "Cannot run: permission denied",
    },
    Message {
        id: "agents.failure.kind.trust_prompt",
        source: "Waiting for folder trust",
    },
    Message {
        id: "agents.failure.kind.usage_limit",
        source: "Usage limit reached",
    },
    Message {
        id: "agents.hide",
        source: "Hide",
    },
    Message {
        id: "agents.install",
        source: "Install",
    },
    Message {
        id: "agents.install_note",
        source: "Install {cli} to launch it here, then Refresh.",
    },
    Message {
        id: "agents.installed",
        source: "Installed",
    },
    Message {
        id: "agents.launch",
        source: "Launch",
    },
    Message {
        id: "agents.launch_subtitle",
        source: "Launch an installed CLI agent in a terminal tab for this workspace.",
    },
    Message {
        id: "agents.loading_sessions",
        source: "Loading sessions…",
    },
    Message {
        id: "agents.model",
        source: "Model",
    },
    Message {
        id: "agents.model_chip",
        source: "{cli} model {label}",
    },
    Message {
        id: "agents.no_agents",
        source: "No agents detected. Install one below or refresh detection.",
    },
    Message {
        id: "agents.no_default_prompt",
        source: "No default prompt",
    },
    Message {
        id: "agents.no_sessions",
        source: "No Claude or Codex sessions for this workspace.",
    },
    Message {
        id: "agents.not_installed",
        source: "Not installed",
    },
    Message {
        id: "agents.open_page",
        source: "Open page",
    },
    Message {
        id: "agents.others_n",
        source: "{n} agents",
    },
    Message {
        id: "agents.refresh",
        source: "Refresh",
    },
    Message {
        id: "agents.resume",
        source: "Resume",
    },
    Message {
        id: "agents.retry",
        source: "Retry",
    },
    Message {
        id: "agents.settings",
        source: "Settings",
    },
    Message {
        id: "agents.tokens_n",
        source: "{n} tokens",
    },
    Message {
        id: "agents.untitled",
        source: "Untitled session",
    },
    Message {
        id: "agents.update",
        source: "Update",
    },
    Message {
        id: "agents.update_to",
        source: "{detail} · update to {latest}",
    },
    Message {
        id: "agents.version_path",
        source: "v{version} · {path}",
    },
    Message {
        id: "appmenu.application",
        source: "Application menu",
    },
    Message {
        id: "appmenu.close",
        source: "Close menu",
    },
    Message {
        id: "appmenu.menu",
        source: "{title} menu",
    },
    Message {
        id: "appmenu.submenu",
        source: "{title} submenu",
    },
    Message {
        id: "artifacts.action.all",
        source: "All",
    },
    Message {
        id: "artifacts.action.created",
        source: "Created",
    },
    Message {
        id: "artifacts.action.edited",
        source: "Edited",
    },
    Message {
        id: "artifacts.action.written",
        source: "Written",
    },
    Message {
        id: "artifacts.all_sessions",
        source: "All sessions",
    },
    Message {
        id: "artifacts.binary",
        source: "Binary file",
    },
    Message {
        id: "artifacts.binary_unavailable",
        source: "{size} — text preview is unavailable",
    },
    Message {
        id: "artifacts.check_aria",
        source: "Select {path}",
    },
    Message {
        id: "artifacts.column.action",
        source: "Action",
    },
    Message {
        id: "artifacts.column.name",
        source: "Name",
    },
    Message {
        id: "artifacts.column.session",
        source: "Session",
    },
    Message {
        id: "artifacts.copy_content",
        source: "Copy content",
    },
    Message {
        id: "artifacts.copy_path",
        source: "Copy path",
    },
    Message {
        id: "artifacts.empty_hint",
        source: "Files the agent writes or edits with its edit tools appear here per session.",
    },
    Message {
        id: "artifacts.empty_title",
        source: "No artifacts yet",
    },
    Message {
        id: "artifacts.file_count",
        source: "{n, plural, one {# file} other {# files}}",
    },
    Message {
        id: "artifacts.filter_session",
        source: "Session: {name}",
    },
    Message {
        id: "artifacts.more_not_shown",
        source: "{n, plural, one {# more artifact not shown} other {# more artifacts not shown}}",
    },
    Message {
        id: "artifacts.no_selected",
        source: "No artifact selected",
    },
    Message {
        id: "artifacts.preview_bounded",
        source: "The preview is bounded; open the file for the rest.",
    },
    Message {
        id: "artifacts.preview_meta",
        source: "{size} · {lines} lines",
    },
    Message {
        id: "artifacts.preview_partial",
        source: "Showing part of {size} ({lines} lines). Copy content copies the loaded preview.",
    },
    Message {
        id: "artifacts.refresh",
        source: "Refresh",
    },
    Message {
        id: "artifacts.reveal",
        source: "Reveal",
    },
    Message {
        id: "artifacts.reveal_hint",
        source: "Reveal opens the file in the inspector when it exists.",
    },
    Message {
        id: "artifacts.search_clear",
        source: "Clear",
    },
    Message {
        id: "artifacts.search_placeholder",
        source: "Search artifacts by path, session or tool",
    },
    Message {
        id: "artifacts.select_hint",
        source: "Select a file to preview it.",
    },
    Message {
        id: "artifacts.selection_all",
        source: "Select all",
    },
    Message {
        id: "artifacts.selection_clear",
        source: "Clear",
    },
    Message {
        id: "artifacts.selection_count",
        source: "{n} selected",
    },
    Message {
        id: "artifacts.session",
        source: "Session",
    },
    Message {
        id: "artifacts.share",
        source: "Share",
    },
    Message {
        id: "artifacts.title",
        source: "Artifacts",
    },
    Message {
        id: "automations.count_summary",
        source: "{total} automations · {active} active",
    },
    Message {
        id: "automations.delete.cancel",
        source: "Cancel",
    },
    Message {
        id: "automations.delete.confirm",
        source: "Delete",
    },
    Message {
        id: "automations.delete.detail",
        source: "{name} will stop running and its schedule will be removed.",
    },
    Message {
        id: "automations.delete.title",
        source: "Delete automation?",
    },
    Message {
        id: "automations.disable",
        source: "Disable",
    },
    Message {
        id: "automations.editor.cancel",
        source: "Cancel",
    },
    Message {
        id: "automations.editor.catchup",
        source: "Missed runs",
    },
    Message {
        id: "automations.editor.catchup.all",
        source: "All",
    },
    Message {
        id: "automations.editor.catchup.all_hint",
        source: "Run every missed slot, oldest first, up to 24 runs.",
    },
    Message {
        id: "automations.editor.catchup.once",
        source: "Once",
    },
    Message {
        id: "automations.editor.catchup.once_hint",
        source: "Run one catch-up for slots missed in the last 7 days.",
    },
    Message {
        id: "automations.editor.catchup.skip",
        source: "Skip",
    },
    Message {
        id: "automations.editor.catchup.skip_hint",
        source: "Run a missed slot only while it is at most 5 minutes late.",
    },
    Message {
        id: "automations.editor.close",
        source: "Close editor",
    },
    Message {
        id: "automations.editor.cron",
        source: "Cron expression",
    },
    Message {
        id: "automations.editor.cron_placeholder",
        source: "minute hour day month weekday",
    },
    Message {
        id: "automations.editor.footer_note",
        source: "Once saved, this automation runs automatically until paused.",
    },
    Message {
        id: "automations.editor.fresh_worktree",
        source: "Fresh worktree per run",
    },
    Message {
        id: "automations.editor.fresh_worktree_hint",
        source: "Each run branches a clean sibling worktree and leaves the original workspace untouched.",
    },
    Message {
        id: "automations.editor.fresh_worktree_option",
        source: "Create a new git worktree for every run",
    },
    Message {
        id: "automations.editor.minute",
        source: "Minute",
    },
    Message {
        id: "automations.editor.mode.existing",
        source: "Existing",
    },
    Message {
        id: "automations.editor.mode.new_run",
        source: "New run",
    },
    Message {
        id: "automations.editor.name",
        source: "Name",
    },
    Message {
        id: "automations.editor.name_placeholder",
        source: "Nightly dependency audit",
    },
    Message {
        id: "automations.editor.precheck",
        source: "Precheck command",
    },
    Message {
        id: "automations.editor.precheck_hint",
        source: "Optional shell command run before each prompt; a failed precheck skips the run.",
    },
    Message {
        id: "automations.editor.precheck_placeholder",
        source: "test -x ./scripts/check.sh",
    },
    Message {
        id: "automations.editor.prompt",
        source: "Prompt",
    },
    Message {
        id: "automations.editor.prompt_placeholder",
        source: "Describe what the agent should do on each run…",
    },
    Message {
        id: "automations.editor.save",
        source: "Save Changes",
    },
    Message {
        id: "automations.editor.schedule",
        source: "Schedule",
    },
    Message {
        id: "automations.editor.time",
        source: "Time",
    },
    Message {
        id: "automations.editor.time.minus",
        source: "Earlier",
    },
    Message {
        id: "automations.editor.time.plus",
        source: "Later",
    },
    Message {
        id: "automations.editor.time_placeholder",
        source: "09:00",
    },
    Message {
        id: "automations.editor.timezone",
        source: "Time zone",
    },
    Message {
        id: "automations.editor.timezone.next",
        source: "Next time zone",
    },
    Message {
        id: "automations.editor.timezone.prev",
        source: "Previous time zone",
    },
    Message {
        id: "automations.editor.timezone_aria",
        source: "Time zone {zone}",
    },
    Message {
        id: "automations.editor.title_edit",
        source: "Edit automation",
    },
    Message {
        id: "automations.editor.title_new",
        source: "New automation",
    },
    Message {
        id: "automations.editor.weekday",
        source: "Day",
    },
    Message {
        id: "automations.editor.weekday.next",
        source: "Next day",
    },
    Message {
        id: "automations.editor.weekday.prev",
        source: "Previous day",
    },
    Message {
        id: "automations.editor.workspace",
        source: "Workspace",
    },
    Message {
        id: "automations.editor.workspace_mode",
        source: "Workspace mode",
    },
    Message {
        id: "automations.editor.workspace_placeholder",
        source: "/path/to/repository",
    },
    Message {
        id: "automations.empty_detail",
        source: "Create one to run a prompt on a schedule, in this workspace or a fresh worktree.",
    },
    Message {
        id: "automations.empty_title",
        source: "No automations yet",
    },
    Message {
        id: "automations.enable",
        source: "Enable",
    },
    Message {
        id: "automations.group.active",
        source: "Active",
    },
    Message {
        id: "automations.group.paused",
        source: "Paused",
    },
    Message {
        id: "automations.group_count",
        source: "{label} · {n}",
    },
    Message {
        id: "automations.never_run",
        source: "Never",
    },
    Message {
        id: "automations.new",
        source: "New Automation",
    },
    Message {
        id: "automations.preset.custom",
        source: "Custom cron",
    },
    Message {
        id: "automations.preset.daily",
        source: "Daily",
    },
    Message {
        id: "automations.preset.hourly",
        source: "Hourly",
    },
    Message {
        id: "automations.preset.weekdays",
        source: "Weekdays",
    },
    Message {
        id: "automations.preset.weekly",
        source: "Weekly",
    },
    Message {
        id: "automations.refresh",
        source: "Refresh automations",
    },
    Message {
        id: "automations.row.delete_aria",
        source: "Delete {name}",
    },
    Message {
        id: "automations.row.edit_aria",
        source: "Edit {name}",
    },
    Message {
        id: "automations.row.toggle_aria",
        source: "{action} {name}",
    },
    Message {
        id: "automations.run.open",
        source: "Open",
    },
    Message {
        id: "automations.run.status.failed",
        source: "Failed",
    },
    Message {
        id: "automations.run.status.other",
        source: "Recorded",
    },
    Message {
        id: "automations.run.status.ready",
        source: "Ready",
    },
    Message {
        id: "automations.run.status.skipped_archived",
        source: "Skipped · archived",
    },
    Message {
        id: "automations.run.status.skipped_precheck",
        source: "Skipped · precheck",
    },
    Message {
        id: "automations.run.status.skipped_sleeping",
        source: "Skipped · sleeping",
    },
    Message {
        id: "automations.run_now",
        source: "Run now",
    },
    Message {
        id: "automations.runs.count",
        source: "{n} recorded runs",
    },
    Message {
        id: "automations.runs.empty_detail",
        source: "Runs appear here with their status after an automation fires.",
    },
    Message {
        id: "automations.runs.empty_title",
        source: "No runs yet",
    },
    Message {
        id: "automations.schedule.daily",
        source: "Daily at {time}",
    },
    Message {
        id: "automations.schedule.hourly",
        source: "Hourly at minute {minute}",
    },
    Message {
        id: "automations.schedule.weekdays",
        source: "Weekdays at {time}",
    },
    Message {
        id: "automations.schedule.weekly",
        source: "Day {dow} at {time}",
    },
    Message {
        id: "automations.schedule.with_catchup",
        source: "{schedule} · catch-up {catchup}",
    },
    Message {
        id: "automations.schedule.with_zone",
        source: "{schedule} · {zone}",
    },
    Message {
        id: "automations.schedule.with_zone_catchup",
        source: "{schedule} · {zone} · catch-up {catchup}",
    },
    Message {
        id: "automations.state.off",
        source: "Off",
    },
    Message {
        id: "automations.state.on",
        source: "On",
    },
    Message {
        id: "automations.tab.automations",
        source: "Automations",
    },
    Message {
        id: "automations.tab.runs",
        source: "Runs",
    },
    Message {
        id: "automations.title",
        source: "Automations",
    },
    Message {
        id: "automations.weekday.friday",
        source: "Friday",
    },
    Message {
        id: "automations.weekday.monday",
        source: "Monday",
    },
    Message {
        id: "automations.weekday.saturday",
        source: "Saturday",
    },
    Message {
        id: "automations.weekday.sunday",
        source: "Sunday",
    },
    Message {
        id: "automations.weekday.thursday",
        source: "Thursday",
    },
    Message {
        id: "automations.weekday.tuesday",
        source: "Tuesday",
    },
    Message {
        id: "automations.weekday.wednesday",
        source: "Wednesday",
    },
    Message {
        id: "board.archived",
        source: "archived",
    },
    Message {
        id: "board.close",
        source: "Close",
    },
    Message {
        id: "board.close_board",
        source: "Close workspace board",
    },
    Message {
        id: "board.current",
        source: "current",
    },
    Message {
        id: "board.description",
        source: "{n} workspaces · agent, branch, PR and CI, last activity · Enter opens, Tab switches to rows",
    },
    Message {
        id: "board.detached",
        source: "detached HEAD",
    },
    Message {
        id: "board.main",
        source: "main",
    },
    Message {
        id: "board.no_pr",
        source: "no PR",
    },
    Message {
        id: "board.no_workspaces",
        source: "No workspaces to show",
    },
    Message {
        id: "board.none_yet",
        source: "No workspaces yet · open a git repository to start",
    },
    Message {
        id: "board.open",
        source: "Open",
    },
    Message {
        id: "board.prompt",
        source: "Prompt",
    },
    Message {
        id: "board.prompt_aria",
        source: "Prompt for the selected workspace",
    },
    Message {
        id: "board.prompt_placeholder",
        source: "Ask the selected workspace to do something",
    },
    Message {
        id: "board.restore",
        source: "Restore",
    },
    Message {
        id: "board.run_prompt",
        source: "Run prompt",
    },
    Message {
        id: "board.scanning",
        source: "Scanning workspaces…",
    },
    Message {
        id: "board.sleep",
        source: "Sleep",
    },
    Message {
        id: "board.sleeping",
        source: "sleeping",
    },
    Message {
        id: "board.title",
        source: "Workspace board",
    },
    Message {
        id: "board.wake",
        source: "Wake",
    },
    Message {
        id: "bots.a_git_worktree",
        source: "A git worktree",
    },
    Message {
        id: "bots.a_paused_bot_ignores_messages_and_skips_its_sche",
        source: "A paused bot ignores messages and skips its schedules.",
    },
    Message {
        id: "bots.a_project_folder",
        source: "A project folder",
    },
    Message {
        id: "bots.a_scheduled_scan_of_the_workspace_the_report_is",
        source: "A scheduled scan of the workspace. The report is saved in the home folder and logged in the home chat.",
    },
    Message {
        id: "bots.absolute_path_press_enter_to_save",
        source: "Absolute path. Press Enter to save.",
    },
    Message {
        id: "bots.access.asked",
        source: "{who} asked on {service}",
    },
    Message {
        id: "bots.access.detail",
        source: "Chat {chat}, {n} message(s). Not allowed yet.",
    },
    Message {
        id: "bots.add_a_fact",
        source: "Add a fact",
    },
    Message {
        id: "bots.add_a_fact_below_or_let_the_bot_add_its_own",
        source: "Add a fact below, or let the bot add its own.",
    },
    Message {
        id: "bots.add_a_webhook",
        source: "Add a webhook",
    },
    Message {
        id: "bots.add_an_item",
        source: "Add an item",
    },
    Message {
        id: "bots.add_one_below_or_let_the_bot_add_its_own",
        source: "Add one below or let the bot add its own.",
    },
    Message {
        id: "bots.add_room",
        source: "Add room",
    },
    Message {
        id: "bots.add_this_bot_to_a_room",
        source: "Add this bot to a room",
    },
    Message {
        id: "bots.added_after_the_soul_on_every_run_press_enter_to",
        source: "Added after the soul on every run. Press Enter to save.",
    },
    Message {
        id: "bots.all_bots_and_the_global_switches",
        source: "All bots and the global switches.",
    },
    Message {
        id: "bots.allowed_chats",
        source: "Allowed chats",
    },
    Message {
        id: "bots.allowed_people",
        source: "Allowed people",
    },
    Message {
        id: "bots.always_answer_in_korean",
        source: "Always answer in Korean",
    },
    Message {
        id: "bots.app_id",
        source: "App id",
    },
    Message {
        id: "bots.app_level_token_xapp",
        source: "App-level token (xapp-)",
    },
    Message {
        id: "bots.app_secret",
        source: "App secret",
    },
    Message {
        id: "bots.ask_before_switching_a_bot_s_agent",
        source: "Ask before switching a bot's agent",
    },
    Message {
        id: "bots.at_least_8_characters_stored_apart_from_the_bot",
        source: "At least 8 characters. Stored apart from the bot's files.",
    },
    Message {
        id: "bots.automatic_cleanup",
        source: "Automatic cleanup",
    },
    Message {
        id: "bots.avatar",
        source: "Avatar",
    },
    Message {
        id: "bots.avatar.help",
        source: "Upload an image up to 2 MB (PNG, JPEG, GIF or WebP). Empty uses the letter tile.",
    },
    Message {
        id: "bots.avatar.path",
        source: "Path to a PNG, JPEG, GIF or WebP image",
    },
    Message {
        id: "bots.avatar.remove",
        source: "Remove avatar",
    },
    Message {
        id: "bots.avatar.set",
        source: "Set avatar",
    },
    Message {
        id: "bots.back_to_bots",
        source: "Back to bots",
    },
    Message {
        id: "bots.blank_bot",
        source: "Blank bot",
    },
    Message {
        id: "bots.bot",
        source: "Bot",
    },
    Message {
        id: "bots.bot_name",
        source: "Bot name",
    },
    Message {
        id: "bots.bot_templates",
        source: "Bot templates",
    },
    Message {
        id: "bots.bot_token",
        source: "Bot token",
    },
    Message {
        id: "bots.bot_token_xoxb",
        source: "Bot token (xoxb-)",
    },
    Message {
        id: "bots.bots",
        source: "Bots",
    },
    Message {
        id: "bots.bots_run_here_while_lumen_is_open",
        source: "Bots run here while Lumen is open.",
    },
    Message {
        id: "bots.build",
        source: "build",
    },
    Message {
        id: "bots.by_lumen",
        source: "by Lumen",
    },
    Message {
        id: "bots.chat_id",
        source: "Chat id",
    },
    Message {
        id: "bots.chat_or_channel_ids_separated_by_commas_everyone",
        source: "Chat or channel ids, separated by commas. Everyone in them may ask.",
    },
    Message {
        id: "bots.chat_services_the_bot_listens_on_tokens_are_stor",
        source: "Chat services the bot listens on. Tokens are stored apart from the bot's files.",
    },
    Message {
        id: "bots.chats_where_this_bot_answers_with_other_bots_in",
        source: "Chats where this bot answers with other bots. In a room it answers only messages that mention it or reply to it.",
    },
    Message {
        id: "bots.checks_the_repositories_every_few_minutes",
        source: "Checks the repositories every few minutes.",
    },
    Message {
        id: "bots.cleanup",
        source: "Cleanup",
    },
    Message {
        id: "bots.comes_with",
        source: "Comes with",
    },
    Message {
        id: "bots.comma_separated_names_from_the_bot_s_mcp_json_em",
        source: "Comma-separated names from the bot's mcp.json. Empty uses every configured server.",
    },
    Message {
        id: "bots.comma_separated_tool_names_empty_allows_whatever",
        source: "Comma-separated tool names. Empty allows whatever the agent allows. Press Enter to save.",
    },
    Message {
        id: "bots.configuration_token_xoxe",
        source: "Configuration token (xoxe-)",
    },
    Message {
        id: "bots.configured_mcp_servers",
        source: "Configured MCP servers",
    },
    Message {
        id: "bots.connected",
        source: "Connected",
    },
    Message {
        id: "bots.connecting",
        source: "Connecting…",
    },
    Message {
        id: "bots.connectors",
        source: "Connectors",
    },
    Message {
        id: "bots.continue_chat",
        source: "Continue chat",
    },
    Message {
        id: "bots.create_slack_app",
        source: "Create Slack app",
    },
    Message {
        id: "bots.create_slack_app_help",
        source: "Paste a configuration token (xoxe-) above, then create the app from the bot's manifest. Open the install link, then paste the bot token and app token.",
    },
    Message {
        id: "bots.declined",
        source: "Declined",
    },
    Message {
        id: "bots.delete_after_the_bot_s_work_lands_or_after_7_idl",
        source: "Delete after the bot's work lands or after 7 idle days. Keep workspaces with uncommitted changes and retain unmerged branches.",
    },
    Message {
        id: "bots.delete_bot",
        source: "Delete bot",
    },
    Message {
        id: "bots.delete_bot_2",
        source: "Delete bot…",
    },
    Message {
        id: "bots.delete_finished_bot_workspaces",
        source: "Delete finished bot workspaces",
    },
    Message {
        id: "bots.delete_this_bot",
        source: "Delete this bot",
    },
    Message {
        id: "bots.docs_repo",
        source: "docs, repo",
    },
    Message {
        id: "bots.dropped",
        source: "Dropped",
    },
    Message {
        id: "bots.enable_bots",
        source: "Enable bots",
    },
    Message {
        id: "bots.error",
        source: "Error",
    },
    Message {
        id: "bots.first_chat",
        source: "First chat",
    },
    Message {
        id: "bots.five_field_cron_such_as_0_9_1_5",
        source: "Five-field cron, such as 0 9 * * 1-5.",
    },
    Message {
        id: "bots.five_field_cron_such_as_0_9_1_5_for_weekdays_at_9",
        source: "Five-field cron, such as 0 9 * * 1-5 for weekdays at 9.",
    },
    Message {
        id: "bots.follow_the_app_default",
        source: "Follow the app default",
    },
    Message {
        id: "bots.forget",
        source: "Forget",
    },
    Message {
        id: "bots.from_a_link",
        source: "From a link",
    },
    Message {
        id: "bots.full",
        source: "full",
    },
    Message {
        id: "bots.group_rooms",
        source: "Group rooms",
    },
    Message {
        id: "bots.home_chat",
        source: "Home chat",
    },
    Message {
        id: "bots.home_folder",
        source: "Home folder",
    },
    Message {
        id: "bots.imessage_address_hint",
        source: "Your own iMessage address: a phone number with country code, or an email. Only your conversation with yourself is read.",
    },
    Message {
        id: "bots.imessage_permissions_hint",
        source: "Saving restarts this connector. Lumen needs Full Disk Access to read Messages and Automation permission to send.",
    },
    Message {
        id: "bots.in_its_chat",
        source: "in its chat",
    },
    Message {
        id: "bots.in_progress",
        source: "In progress",
    },
    Message {
        id: "bots.item",
        source: "Item",
    },
    Message {
        id: "bots.item_status.done",
        source: "Done",
    },
    Message {
        id: "bots.item_status.dropped",
        source: "Dropped",
    },
    Message {
        id: "bots.item_status.in_progress",
        source: "In progress",
    },
    Message {
        id: "bots.item_status.open",
        source: "Open",
    },
    Message {
        id: "bots.item_status.waiting",
        source: "Waiting",
    },
    Message {
        id: "bots.items",
        source: "Items",
    },
    Message {
        id: "bots.its_home_folder",
        source: "Its home folder",
    },
    Message {
        id: "bots.keep_bot_workspaces_from_piling_up",
        source: "Keep bot workspaces from piling up.",
    },
    Message {
        id: "bots.lark_app_hint",
        source: "From Credentials & Basic Info in the developer console. Turn on the bot and the event \"Receive messages\" with the long connection.",
    },
    Message {
        id: "bots.limit_which_tools_and_mcp_servers_the_bot_may_us",
        source: "Limit which tools and MCP servers the bot may use.",
    },
    Message {
        id: "bots.listening",
        source: "Listening",
    },
    Message {
        id: "bots.look_around",
        source: "Look around",
    },
    Message {
        id: "bots.look_around_on_a_schedule",
        source: "Look around on a schedule",
    },
    Message {
        id: "bots.look_around_run",
        source: "Look-around run",
    },
    Message {
        id: "bots.look_for",
        source: "Look for",
    },
    Message {
        id: "bots.look_now",
        source: "Look now",
    },
    Message {
        id: "bots.lumen_org_lumen",
        source: "lumen-org/lumen",
    },
    Message {
        id: "bots.memory.history_row",
        source: "{op} by {source}",
    },
    Message {
        id: "bots.memory_md_in_the_bot_s_folder",
        source: "MEMORY.md in the bot's folder.",
    },
    Message {
        id: "bots.memory_tidy",
        source: "Memory tidy",
    },
    Message {
        id: "bots.messages_replies_and_runs_show_up_here",
        source: "Messages, replies and runs show up here.",
    },
    Message {
        id: "bots.name_home_folder_and_whether_it_listens",
        source: "Name, home folder and whether it listens.",
    },
    Message {
        id: "bots.needs_setup",
        source: "Needs setup",
    },
    Message {
        id: "bots.new_bot",
        source: "New bot",
    },
    Message {
        id: "bots.no_items_yet",
        source: "No items yet",
    },
    Message {
        id: "bots.no_templates_match",
        source: "No templates match.",
    },
    Message {
        id: "bots.not_connected",
        source: "Not connected",
    },
    Message {
        id: "bots.not_running",
        source: "Not running",
    },
    Message {
        id: "bots.not_set_up",
        source: "Not set up",
    },
    Message {
        id: "bots.nothing_remembered_yet",
        source: "Nothing remembered yet",
    },
    Message {
        id: "bots.nothing_yet",
        source: "Nothing yet",
    },
    Message {
        id: "bots.notify_me_when_this_bot_needs_me",
        source: "Notify me when this bot needs me.",
    },
    Message {
        id: "bots.one_short_fact_press_enter_to_save",
        source: "One short fact. Press Enter to save.",
    },
    Message {
        id: "bots.open_chat",
        source: "Open chat",
    },
    Message {
        id: "bots.open_memory_file",
        source: "Open memory file",
    },
    Message {
        id: "bots.open_or_continue_this_bot_s_chat_as_a_lumen_chat",
        source: "Open or continue this bot's chat as a Lumen chat session.",
    },
    Message {
        id: "bots.open_soul_file",
        source: "Open soul file",
    },
    Message {
        id: "bots.ops",
        source: "Ops",
    },
    Message {
        id: "bots.owner_name_separated_by_commas_press_enter_to_sa",
        source: "owner/name, separated by commas. Press Enter to save.",
    },
    Message {
        id: "bots.paste_it_here_it_is_stored_apart_from_the_bot_s",
        source: "Paste it here. It is stored apart from the bot's files.",
    },
    Message {
        id: "bots.pick_the_service_the_room_is_on",
        source: "Pick the service the room is on.",
    },
    Message {
        id: "bots.plan",
        source: "plan",
    },
    Message {
        id: "bots.plan_only_reads_build_edits_files_full_runs_ever",
        source: "Plan only reads. Build edits files. Full runs everything without asking.",
    },
    Message {
        id: "bots.polls_repositories_and_runs_the_bot_when_a_pull",
        source: "Polls repositories and runs the bot when a pull request opens, changes, merges or closes.",
    },
    Message {
        id: "bots.prefers_short_answers",
        source: "Prefers short answers",
    },
    Message {
        id: "bots.press_enter_to_add_it_as_open",
        source: "Press Enter to add it as Open.",
    },
    Message {
        id: "bots.press_enter_to_save_a_taken_name_gets_a_number",
        source: "Press Enter to save. A taken name gets a number.",
    },
    Message {
        id: "bots.project_folder",
        source: "Project folder",
    },
    Message {
        id: "bots.prompts_the_bot_runs_by_itself_the_answer_goes_t",
        source: "Prompts the bot runs by itself. The answer goes to its first allowed chat.",
    },
    Message {
        id: "bots.pull_request",
        source: "Pull request",
    },
    Message {
        id: "bots.pull_request_watch",
        source: "Pull request watch",
    },
    Message {
        id: "bots.queue_follow_ups_while_a_bot_works",
        source: "Queue follow-ups while a bot works",
    },
    Message {
        id: "bots.rate_limited",
        source: "Rate limited",
    },
    Message {
        id: "bots.read_file_run_tests",
        source: "read_file, run_tests",
    },
    Message {
        id: "bots.reads_the_workspace_and_notes_what_changed_or_ne",
        source: "Reads the workspace and notes what changed or needs attention.",
    },
    Message {
        id: "bots.remove_duplicates",
        source: "Remove duplicates",
    },
    Message {
        id: "bots.removes_the_bot_its_home_folder_memory_and_saved",
        source: "Removes the bot, its home folder, memory and saved tokens.",
    },
    Message {
        id: "bots.replied",
        source: "Replied",
    },
    Message {
        id: "bots.report",
        source: "Report",
    },
    Message {
        id: "bots.review_pr_412",
        source: "Review PR #412",
    },
    Message {
        id: "bots.room.detail",
        source: "{service}, chat {chat}",
    },
    Message {
        id: "bots.room_name",
        source: "Room name",
    },
    Message {
        id: "bots.run_a_look_around_scan_right_away",
        source: "Run a look-around scan right away.",
    },
    Message {
        id: "bots.save_and_connect",
        source: "Save and connect",
    },
    Message {
        id: "bots.saved_apart_from_the_bot_s_files_leave_empty_for",
        source: "Saved apart from the bot's files. Leave empty for public repositories.",
    },
    Message {
        id: "bots.saved_type_to_replace_it",
        source: "Saved. Type to replace it.",
    },
    Message {
        id: "bots.saving_restarts_this_connector",
        source: "Saving restarts this connector.",
    },
    Message {
        id: "bots.scheduled_run",
        source: "Scheduled run",
    },
    Message {
        id: "bots.schedules",
        source: "Schedules",
    },
    Message {
        id: "bots.search_templates",
        source: "Search templates",
    },
    Message {
        id: "bots.set_up",
        source: "Set up",
    },
    Message {
        id: "bots.show_bots_and_let_them_receive_messages_and_run",
        source: "Show local and remote bots and let local bots receive messages and run automations. Turning this off hides bots but keeps files, memory and chats.",
    },
    Message {
        id: "bots.shown_on_this_page",
        source: "Shown on this page.",
    },
    Message {
        id: "bots.signed_deliveries_from_github_or_linear_start_th",
        source: "Signed deliveries from GitHub or Linear start the bot. Point the provider at the companion server's webhook address.",
    },
    Message {
        id: "bots.signing_secret",
        source: "Signing secret",
    },
    Message {
        id: "bots.soul",
        source: "Soul",
    },
    Message {
        id: "bots.stale_branches_and_open_reviews",
        source: "Stale branches and open reviews",
    },
    Message {
        id: "bots.standing_instructions",
        source: "Standing instructions",
    },
    Message {
        id: "bots.start_from_a_template_or_a_blank_bot",
        source: "Start from a template or a blank bot.",
    },
    Message {
        id: "bots.started",
        source: "Started",
    },
    Message {
        id: "bots.starts_off",
        source: "Starts off",
    },
    Message {
        id: "bots.status.connected",
        source: "Connected as {name}",
    },
    Message {
        id: "bots.status.retrying",
        source: "Reconnecting: {reason}",
    },
    Message {
        id: "bots.still_the_starter_text_the_bot_rewrites_it_in_it",
        source: "Still the starter text. The bot rewrites it in its first chat.",
    },
    Message {
        id: "bots.summarise_yesterday_s_pull_requests",
        source: "Summarise yesterday's pull requests",
    },
    Message {
        id: "bots.switching_agents_in_a_chat_also_changes_the_bot",
        source: "Switching agents in a chat also changes the bot's default agent.",
    },
    Message {
        id: "bots.telegram_pairing_code",
        source: "Telegram pairing code",
    },
    Message {
        id: "bots.templates",
        source: "Templates…",
    },
    Message {
        id: "bots.the_folder_the_agent_runs_in",
        source: "The folder the agent runs in.",
    },
    Message {
        id: "bots.the_group_or_channel_id_chat_rooms_answer_only_m",
        source: "The group or channel id. Chat rooms answer only mentions.",
    },
    Message {
        id: "bots.the_last_things_this_bot_did",
        source: "The last things this bot did.",
    },
    Message {
        id: "bots.the_model_that_answers_this_bot",
        source: "The model that answers this bot.",
    },
    Message {
        id: "bots.this_cannot_be_undone",
        source: "This cannot be undone.",
    },
    Message {
        id: "bots.tidying_memory_with_the_model",
        source: "Tidying memory with the model…",
    },
    Message {
        id: "bots.token",
        source: "Token",
    },
    Message {
        id: "bots.tools",
        source: "Tools",
    },
    Message {
        id: "bots.tools_and_mcp_servers",
        source: "Tools and MCP servers",
    },
    Message {
        id: "bots.use_template",
        source: "Use template…",
    },
    Message {
        id: "bots.user_ids_separated_by_commas_nobody_else_gets_an",
        source: "User ids, separated by commas. Nobody else gets an answer.",
    },
    Message {
        id: "bots.uses_the_signing_secret_above",
        source: "Uses the signing secret above.",
    },
    Message {
        id: "bots.wait_until_the_bot_finishes_when_off_it_reads_fo",
        source: "Wait until the bot finishes. When off, it reads follow-ups at its next step.",
    },
    Message {
        id: "bots.waiting",
        source: "Waiting",
    },
    Message {
        id: "bots.watch_pull_requests",
        source: "Watch pull requests",
    },
    Message {
        id: "bots.webhook",
        source: "Webhook",
    },
    Message {
        id: "bots.webhook.row",
        source: "{service} webhook",
    },
    Message {
        id: "bots.webhooks",
        source: "Webhooks",
    },
    Message {
        id: "bots.what_it_does_first",
        source: "What it does first",
    },
    Message {
        id: "bots.what_the_bot_knows_added_to_every_run",
        source: "What the bot knows. Added to every run.",
    },
    Message {
        id: "bots.what_the_bot_should_do_press_enter_to_add_it_tur",
        source: "What the bot should do. Press Enter to add it, turned off.",
    },
    Message {
        id: "bots.what_the_scan_should_focus_on_press_enter_to_sav",
        source: "What the scan should focus on. Press Enter to save.",
    },
    Message {
        id: "bots.when",
        source: "When",
    },
    Message {
        id: "bots.which_agent_answers_how_much_it_may_do_and_where",
        source: "Which agent answers, how much it may do and where it works.",
    },
    Message {
        id: "bots.who_the_bot_is_in_its_own_file_edit_it_like_any",
        source: "Who the bot is, in its own file. Edit it like any other file.",
    },
    Message {
        id: "bots.work_the_bot_tracks_press_the_status_to_move_an",
        source: "Work the bot tracks. Drag an item to another column, or press its status button to move it to the next one.",
    },
    Message {
        id: "bots.works_in",
        source: "Works in",
    },
    Message {
        id: "bots.your_ai_teammate_with_a_name_memory_and_automati",
        source: "Your AI teammate with a name, memory and automations.",
    },
    Message {
        id: "browser.back",
        source: "Back",
    },
    Message {
        id: "browser.bookmark.add",
        source: "Bookmark this page",
    },
    Message {
        id: "browser.bookmark.remove",
        source: "Remove bookmark",
    },
    Message {
        id: "browser.bookmarks.empty",
        source: "No bookmarks yet. Press the star next to the address bar to save a page.",
    },
    Message {
        id: "browser.browser_page",
        source: "Browser page",
    },
    Message {
        id: "browser.clear",
        source: "Clear",
    },
    Message {
        id: "browser.clear_cache",
        source: "Clear cache",
    },
    Message {
        id: "browser.clear_cookies",
        source: "Clear cookies",
    },
    Message {
        id: "browser.clear_storage",
        source: "Clear storage",
    },
    Message {
        id: "browser.close_find",
        source: "Close find",
    },
    Message {
        id: "browser.close_panel",
        source: "Close browser panel",
    },
    Message {
        id: "browser.composition",
        source: "Composition: {text}",
    },
    Message {
        id: "browser.console_count",
        source: "Console · {n}",
    },
    Message {
        id: "browser.copy_png",
        source: "Copy PNG",
    },
    Message {
        id: "browser.desktop",
        source: "Desktop",
    },
    Message {
        id: "browser.device",
        source: "Device: {id}",
    },
    Message {
        id: "browser.dismiss",
        source: "Dismiss",
    },
    Message {
        id: "browser.downloads.empty",
        source: "No downloads in this session",
    },
    Message {
        id: "browser.drawer.close",
        source: "Close panel",
    },
    Message {
        id: "browser.emulate",
        source: "Emulate {label}",
    },
    Message {
        id: "browser.enter_url",
        source: "Enter URL",
    },
    Message {
        id: "browser.err",
        source: "ERR",
    },
    Message {
        id: "browser.find_in_page",
        source: "Find in page",
    },
    Message {
        id: "browser.forward",
        source: "Forward",
    },
    Message {
        id: "browser.go",
        source: "Go",
    },
    Message {
        id: "browser.history.empty",
        source: "No pages match this view",
    },
    Message {
        id: "browser.history.search",
        source: "Search history",
    },
    Message {
        id: "browser.load_hint",
        source: "Use the address bar or /browser open <url> to load a page",
    },
    Message {
        id: "browser.loading",
        source: "Loading…",
    },
    Message {
        id: "browser.loading_pct",
        source: "Loading… {percent}%",
    },
    Message {
        id: "browser.logs_aria",
        source: "Browser console and network log",
    },
    Message {
        id: "browser.match_case",
        source: "Match case",
    },
    Message {
        id: "browser.menu.bookmarks",
        source: "Bookmarks",
    },
    Message {
        id: "browser.menu.devtools",
        source: "Console & network",
    },
    Message {
        id: "browser.menu.downloads",
        source: "Downloads",
    },
    Message {
        id: "browser.menu.external",
        source: "Open in default browser",
    },
    Message {
        id: "browser.menu.find",
        source: "Find on page",
    },
    Message {
        id: "browser.menu.history",
        source: "History",
    },
    Message {
        id: "browser.menu.reload",
        source: "Reload",
    },
    Message {
        id: "browser.menu.settings",
        source: "Browser settings…",
    },
    Message {
        id: "browser.menu.title",
        source: "Browser menu",
    },
    Message {
        id: "browser.menu.zoom",
        source: "Zoom",
    },
    Message {
        id: "browser.menu.zoom_reset",
        source: "Reset zoom",
    },
    Message {
        id: "browser.network_count",
        source: "Network · {n}",
    },
    Message {
        id: "browser.new_tab",
        source: "New tab",
    },
    Message {
        id: "browser.newtab.empty",
        source: "Pages you bookmark and visit will show up here.",
    },
    Message {
        id: "browser.newtab.hint",
        source: "Type a URL in the address bar, or pick a saved page below.",
    },
    Message {
        id: "browser.newtab.recent",
        source: "Recent",
    },
    Message {
        id: "browser.next",
        source: "Next",
    },
    Message {
        id: "browser.no_console",
        source: "No console events captured yet",
    },
    Message {
        id: "browser.no_network",
        source: "No network requests captured yet",
    },
    Message {
        id: "browser.no_open_pages",
        source: "No open pages",
    },
    Message {
        id: "browser.open_pages",
        source: "Open pages",
    },
    Message {
        id: "browser.page_unavailable",
        source: "Page unavailable",
    },
    Message {
        id: "browser.pages_count",
        source: "Pages · {n}",
    },
    Message {
        id: "browser.panel_title",
        source: "Browser · {page}",
    },
    Message {
        id: "browser.prev",
        source: "Prev",
    },
    Message {
        id: "browser.refresh",
        source: "Refresh",
    },
    Message {
        id: "browser.refresh_logs",
        source: "Refresh logs",
    },
    Message {
        id: "browser.refresh_pages",
        source: "Refresh pages",
    },
    Message {
        id: "browser.row.open",
        source: "Open {name}",
    },
    Message {
        id: "browser.screenshot",
        source: "Screenshot",
    },
    Message {
        id: "browser.switch_page",
        source: "Switch to page {title}",
    },
    Message {
        id: "chat.agent_card.back",
        source: "Back",
    },
    Message {
        id: "chat.agent_card.dismiss",
        source: "Dismiss",
    },
    Message {
        id: "chat.agent_card.more_lines",
        source: "… {n} more lines",
    },
    Message {
        id: "chat.agent_card.next",
        source: "Next",
    },
    Message {
        id: "chat.agent_card.next_question",
        source: "Next question",
    },
    Message {
        id: "chat.agent_card.pager",
        source: "{n} of {total}",
    },
    Message {
        id: "chat.agent_card.pick_option_hint",
        source: "Pick an option",
    },
    Message {
        id: "chat.agent_card.plan_hint",
        source: "Or type what to change in the composer, then choose Keep planning",
    },
    Message {
        id: "chat.agent_card.previous_question",
        source: "Previous question",
    },
    Message {
        id: "chat.agent_card.question_title",
        source: "Question {n} of {total}",
    },
    Message {
        id: "chat.agent_card.recommended",
        source: "Recommended",
    },
    Message {
        id: "chat.agent_card.sending",
        source: "Sending…",
    },
    Message {
        id: "chat.agent_card.skip",
        source: "Skip",
    },
    Message {
        id: "chat.agent_card.skip_and_submit",
        source: "Skip and submit",
    },
    Message {
        id: "chat.agent_card.submit",
        source: "Submit answers",
    },
    Message {
        id: "chat.agent_card.type_answer",
        source: "Type your answer",
    },
    Message {
        id: "chat.agent_card.type_answer_hint",
        source: "Pick an option, or type your own answer in the composer",
    },
    Message {
        id: "chat.agent_card.typed_answer",
        source: "Your answer: {text}",
    },
    Message {
        id: "chat.approval.allow",
        source: "Allow",
    },
    Message {
        id: "chat.approval.allow_file",
        source: "Allow file",
    },
    Message {
        id: "chat.approval.allow_tool",
        source: "Allow {tool}?",
    },
    Message {
        id: "chat.approval.approve_plan",
        source: "Approve plan",
    },
    Message {
        id: "chat.approval.approve_selected",
        source: "Approve selected",
    },
    Message {
        id: "chat.approval.cancel",
        source: "Cancel",
    },
    Message {
        id: "chat.approval.cancel_note",
        source: "Cancel note",
    },
    Message {
        id: "chat.approval.changed",
        source: "changed",
    },
    Message {
        id: "chat.approval.decline",
        source: "Decline",
    },
    Message {
        id: "chat.approval.decline_words",
        source: "Or tell {agent} what to do instead…",
    },
    Message {
        id: "chat.approval.decline_words_plan",
        source: "Or tell {agent} what to change…",
    },
    Message {
        id: "chat.approval.deleted",
        source: "deleted",
    },
    Message {
        id: "chat.approval.deny",
        source: "Deny",
    },
    Message {
        id: "chat.approval.deny_and_send",
        source: "Deny and send",
    },
    Message {
        id: "chat.approval.deny_file",
        source: "Deny file",
    },
    Message {
        id: "chat.approval.esc_key",
        source: "Esc",
    },
    Message {
        id: "chat.approval.inline",
        source: "Inline",
    },
    Message {
        id: "chat.approval.inline_diff",
        source: "inline diff",
    },
    Message {
        id: "chat.approval.keep_planning",
        source: "Keep planning",
    },
    Message {
        id: "chat.approval.kind_stats",
        source: "{kind} {path} +{added} -{removed}",
    },
    Message {
        id: "chat.approval.lines_hidden",
        source: "… more lines hidden",
    },
    Message {
        id: "chat.approval.more_files",
        source: "{count, plural, one {… # more file} other {… # more files}}",
    },
    Message {
        id: "chat.approval.more_lines",
        source: "{count, plural, one {… # more line} other {… # more lines}}",
    },
    Message {
        id: "chat.approval.more_waiting",
        source: "{n} more waiting",
    },
    Message {
        id: "chat.approval.needs_access",
        source: "Needs access to",
    },
    Message {
        id: "chat.approval.needs_answer",
        source: "{tool} needs an answer",
    },
    Message {
        id: "chat.approval.new_file",
        source: "new file",
    },
    Message {
        id: "chat.approval.open_sign_in",
        source: "Open sign-in page",
    },
    Message {
        id: "chat.approval.preview_truncated",
        source: "Preview truncated · approve or deny the whole patch",
    },
    Message {
        id: "chat.approval.reason",
        source: "Reason",
    },
    Message {
        id: "chat.approval.review_plan",
        source: "Review proposed plan",
    },
    Message {
        id: "chat.approval.send_keep_planning",
        source: "Send and keep planning",
    },
    Message {
        id: "chat.approval.sign_in_requested",
        source: "Sign-in requested",
    },
    Message {
        id: "chat.approval.skip",
        source: "Skip",
    },
    Message {
        id: "chat.approval.split",
        source: "Split",
    },
    Message {
        id: "chat.approval.split_diff",
        source: "split diff",
    },
    Message {
        id: "chat.approval.terminal_choice",
        source: "{tool} is waiting for a choice in the terminal",
    },
    Message {
        id: "chat.approval.tool_prefix",
        source: "Tool: ",
    },
    Message {
        id: "chat.assistant_message",
        source: "Assistant message",
    },
    Message {
        id: "chat.background_summary",
        source: "{active} running · {total} total",
    },
    Message {
        id: "chat.background_tasks",
        source: "Background tasks",
    },
    Message {
        id: "chat.cancel_restore",
        source: "Cancel",
    },
    Message {
        id: "chat.code.copy",
        source: "Copy code",
    },
    Message {
        id: "chat.code.disable_wrap",
        source: "Disable line wrap",
    },
    Message {
        id: "chat.code.plain_text",
        source: "Plain text",
    },
    Message {
        id: "chat.code.wrap",
        source: "Wrap lines",
    },
    Message {
        id: "chat.composer.aria",
        source: "Message composer",
    },
    Message {
        id: "chat.composer.attach",
        source: "Attach file",
    },
    Message {
        id: "chat.composer.attached_images",
        source: "Attached images",
    },
    Message {
        id: "chat.composer.commit_not_branch",
        source: "Commit {label} (not a branch)",
    },
    Message {
        id: "chat.composer.context_usage",
        source: "Context usage: {used} of {total} tokens, {percent}% of window ({kind})",
    },
    Message {
        id: "chat.composer.copy",
        source: "Copy {value}",
    },
    Message {
        id: "chat.composer.dictate",
        source: "Dictate (Ctrl+Shift+M)",
    },
    Message {
        id: "chat.composer.dictating",
        source: "Recording {time}",
    },
    Message {
        id: "chat.composer.dictation_cancel",
        source: "Cancel dictation",
    },
    Message {
        id: "chat.composer.dictation_stop",
        source: "Stop recording",
    },
    Message {
        id: "chat.composer.draft",
        source: "Draft · Enter queues",
    },
    Message {
        id: "chat.composer.draft_not_saved",
        source: "This draft couldn't be saved yet. Lumen keeps trying.",
    },
    Message {
        id: "chat.composer.effort",
        source: "Reasoning effort: {effort}",
    },
    Message {
        id: "chat.composer.exit_goal",
        source: "Exit goal mode",
    },
    Message {
        id: "chat.composer.exit_plan",
        source: "Exit plan mode",
    },
    Message {
        id: "chat.composer.goal",
        source: "Goal",
    },
    Message {
        id: "chat.composer.image_aria",
        source: "Image {name} ({size})",
    },
    Message {
        id: "chat.composer.image_kb",
        source: "{size} KB",
    },
    Message {
        id: "chat.composer.image_mb",
        source: "{size} MB",
    },
    Message {
        id: "chat.composer.mode",
        source: "Harness mode: {mode}",
    },
    Message {
        id: "chat.composer.model",
        source: "Model: {model}",
    },
    Message {
        id: "chat.composer.open_image",
        source: "Preview {name}",
    },
    Message {
        id: "chat.composer.placeholder",
        source: "Ask anything, @ to mention files, / for commands",
    },
    Message {
        id: "chat.composer.plan",
        source: "Plan",
    },
    Message {
        id: "chat.composer.queue",
        source: "Queue message",
    },
    Message {
        id: "chat.composer.queue_hint",
        source: "Enter queues · ⌘Enter steers",
    },
    Message {
        id: "chat.composer.queued_n",
        source: "{queued} queued · {preview}",
    },
    Message {
        id: "chat.composer.queued_one",
        source: "1 queued · {preview}",
    },
    Message {
        id: "chat.composer.remove_image",
        source: "Remove image {name}",
    },
    Message {
        id: "chat.composer.send",
        source: "Send",
    },
    Message {
        id: "chat.composer.stop_agent",
        source: "Stop the agent",
    },
    Message {
        id: "chat.composer.transcribing",
        source: "Transcribing {time}",
    },
    Message {
        id: "chat.confirm_restore",
        source: "Confirm restore",
    },
    Message {
        id: "chat.copy_message",
        source: "Copy message",
    },
    Message {
        id: "chat.edit_resend",
        source: "Edit and resend",
    },
    Message {
        id: "chat.empty.heading",
        source: "Start a chat with Lumen",
    },
    Message {
        id: "chat.empty.hint",
        source: "Ask Lumen to inspect code, explain output, or make a change.",
    },
    Message {
        id: "chat.find_close",
        source: "Close search",
    },
    Message {
        id: "chat.find_in",
        source: "Find in chat",
    },
    Message {
        id: "chat.find_next",
        source: "Next match",
    },
    Message {
        id: "chat.find_prev",
        source: "Previous match",
    },
    Message {
        id: "chat.find_title",
        source: "Chat find",
    },
    Message {
        id: "chat.fork",
        source: "Fork from this response",
    },
    Message {
        id: "chat.goal.check_one",
        source: "1 check",
    },
    Message {
        id: "chat.goal.checks",
        source: "{n} checks",
    },
    Message {
        id: "chat.goal.clear",
        source: "Clear goal",
    },
    Message {
        id: "chat.goal.collapse",
        source: "Hide full goal",
    },
    Message {
        id: "chat.goal.expand",
        source: "Show full goal",
    },
    Message {
        id: "chat.goal.last_check",
        source: "Last goal check",
    },
    Message {
        id: "chat.goal.met",
        source: "Goal met",
    },
    Message {
        id: "chat.goal.pause",
        source: "Pause goal",
    },
    Message {
        id: "chat.goal.paused",
        source: "Paused goal",
    },
    Message {
        id: "chat.goal.pursuing",
        source: "Pursuing goal",
    },
    Message {
        id: "chat.goal.resume",
        source: "Resume goal",
    },
    Message {
        id: "chat.goal.set",
        source: "Goal set",
    },
    Message {
        id: "chat.inline.open_file",
        source: "Open file {path}",
    },
    Message {
        id: "chat.inline.open_link",
        source: "Open link {target}",
    },
    Message {
        id: "chat.jump_latest",
        source: "Jump to latest",
    },
    Message {
        id: "chat.jump_latest_unread",
        source: "Jump to latest ({n} unread)",
    },
    Message {
        id: "chat.lightbox.close",
        source: "Close image",
    },
    Message {
        id: "chat.lightbox.next",
        source: "Next image",
    },
    Message {
        id: "chat.lightbox.position",
        source: "{n} of {total}",
    },
    Message {
        id: "chat.lightbox.prev",
        source: "Previous image",
    },
    Message {
        id: "chat.lightbox.title",
        source: "Image preview",
    },
    Message {
        id: "chat.lightbox.unreadable",
        source: "This image can no longer be read.",
    },
    Message {
        id: "chat.mention.aria",
        source: "File suggestions, {n} matches. Use Up and Down to select, Tab or Enter to insert, Escape to dismiss.",
    },
    Message {
        id: "chat.mention.loading",
        source: "Indexing workspace files…",
    },
    Message {
        id: "chat.queue.count",
        source: "{n} queued",
    },
    Message {
        id: "chat.queue.down",
        source: "Move down",
    },
    Message {
        id: "chat.queue.edit",
        source: "Edit queued message",
    },
    Message {
        id: "chat.queue.fold",
        source: "Show or hide queued messages",
    },
    Message {
        id: "chat.queue.header",
        source: "Queued · {n}",
    },
    Message {
        id: "chat.queue.list",
        source: "Queued messages",
    },
    Message {
        id: "chat.queue.more",
        source: "+{n} more",
    },
    Message {
        id: "chat.queue.more_lines",
        source: "+{n} lines",
    },
    Message {
        id: "chat.queue.remove",
        source: "Remove from queue",
    },
    Message {
        id: "chat.queue.row_aria",
        source: "Queued message {n} of {total}: {text}",
    },
    Message {
        id: "chat.queue.send_now",
        source: "Send now (stops the current reply)",
    },
    Message {
        id: "chat.queue.steer",
        source: "Steer",
    },
    Message {
        id: "chat.queue.title",
        source: "Queued",
    },
    Message {
        id: "chat.queue.up",
        source: "Move up",
    },
    Message {
        id: "chat.reasoning",
        source: "Reasoning",
    },
    Message {
        id: "chat.reply",
        source: "Reply",
    },
    Message {
        id: "chat.restore_confirm",
        source: "Restore these files to this turn?",
    },
    Message {
        id: "chat.restore_files",
        source: "Restore files",
    },
    Message {
        id: "chat.retry",
        source: "Retry",
    },
    Message {
        id: "chat.retry_failed",
        source: "Retry the failed turn",
    },
    Message {
        id: "chat.retry_response",
        source: "Retry from this response",
    },
    Message {
        id: "chat.rewind_here",
        source: "Rewind to here",
    },
    Message {
        id: "chat.scroll_to_top",
        source: "Scroll this message to top",
    },
    Message {
        id: "chat.thought",
        source: "Thought",
    },
    Message {
        id: "chat.thought_for",
        source: "Thought for {duration}",
    },
    Message {
        id: "chat.tool.card_aria",
        source: "Tool output, {status}",
    },
    Message {
        id: "chat.tool.copy_command",
        source: "Copy command",
    },
    Message {
        id: "chat.tool.copy_output",
        source: "Copy output",
    },
    Message {
        id: "chat.tool.earlier",
        source: "{n} earlier lines",
    },
    Message {
        id: "chat.tool.exit_code",
        source: "Exit {code}",
    },
    Message {
        id: "chat.tool.exit_ok",
        source: "Exit 0",
    },
    Message {
        id: "chat.tool.more",
        source: "{n} more lines",
    },
    Message {
        id: "chat.tool.output",
        source: "Output",
    },
    Message {
        id: "chat.tools.agent.past",
        source: "{n, plural, one {Ran # agent} other {Ran # agents}}",
    },
    Message {
        id: "chat.tools.agent.present",
        source: "{n, plural, one {Running # agent} other {Running # agents}}",
    },
    Message {
        id: "chat.tools.command.past",
        source: "{n, plural, one {Ran # command} other {Ran # commands}}",
    },
    Message {
        id: "chat.tools.command.present",
        source: "{n, plural, one {Running # command} other {Running # commands}}",
    },
    Message {
        id: "chat.tools.connector.and",
        source: "{first} and {second}",
    },
    Message {
        id: "chat.tools.connector.and_list",
        source: "{leading}, and {last}",
    },
    Message {
        id: "chat.tools.edit.past",
        source: "{n, plural, one {Edited # file} other {Edited # files}}",
    },
    Message {
        id: "chat.tools.edit.present",
        source: "{n, plural, one {Editing # file} other {Editing # files}}",
    },
    Message {
        id: "chat.tools.list.past",
        source: "{n, plural, one {Listed # directory} other {Listed # directories}}",
    },
    Message {
        id: "chat.tools.list.present",
        source: "{n, plural, one {Listing # directory} other {Listing # directories}}",
    },
    Message {
        id: "chat.tools.mcp.past",
        source: "{n, plural, one {Used # integration} other {Used # integrations}}",
    },
    Message {
        id: "chat.tools.mcp.present",
        source: "{n, plural, one {Using # integration} other {Using # integrations}}",
    },
    Message {
        id: "chat.tools.other.past",
        source: "{n, plural, one {Used # tool} other {Used # tools}}",
    },
    Message {
        id: "chat.tools.other.present",
        source: "{n, plural, one {Using # tool} other {Using # tools}}",
    },
    Message {
        id: "chat.tools.read.past",
        source: "{n, plural, one {Read # file} other {Read # files}}",
    },
    Message {
        id: "chat.tools.read.present",
        source: "{n, plural, one {Reading # file} other {Reading # files}}",
    },
    Message {
        id: "chat.tools.search.past",
        source: "{n, plural, one {Searched # time} other {Searched # times}}",
    },
    Message {
        id: "chat.tools.search.present",
        source: "{n, plural, one {Searching # time} other {Searching # times}}",
    },
    Message {
        id: "chat.tools.todo.many.past",
        source: "Updated the plan {n} times",
    },
    Message {
        id: "chat.tools.todo.many.present",
        source: "Updating the plan {n} times",
    },
    Message {
        id: "chat.tools.todo.one.past",
        source: "Updated the plan",
    },
    Message {
        id: "chat.tools.todo.one.present",
        source: "Updating the plan",
    },
    Message {
        id: "chat.tools.verb.command.completed",
        source: "Ran",
    },
    Message {
        id: "chat.tools.verb.command.failed",
        source: "Ran",
    },
    Message {
        id: "chat.tools.verb.command.running",
        source: "Running",
    },
    Message {
        id: "chat.tools.verb.edit.completed",
        source: "Edited",
    },
    Message {
        id: "chat.tools.verb.edit.failed",
        source: "Tried to edit",
    },
    Message {
        id: "chat.tools.verb.edit.running",
        source: "Editing",
    },
    Message {
        id: "chat.tools.verb.fetch.completed",
        source: "Fetched",
    },
    Message {
        id: "chat.tools.verb.fetch.failed",
        source: "Tried to fetch",
    },
    Message {
        id: "chat.tools.verb.fetch.running",
        source: "Fetching",
    },
    Message {
        id: "chat.tools.verb.list.completed",
        source: "Listed",
    },
    Message {
        id: "chat.tools.verb.list.failed",
        source: "Tried to list",
    },
    Message {
        id: "chat.tools.verb.list.running",
        source: "Listing",
    },
    Message {
        id: "chat.tools.verb.read.completed",
        source: "Read",
    },
    Message {
        id: "chat.tools.verb.read.failed",
        source: "Tried to read",
    },
    Message {
        id: "chat.tools.verb.read.running",
        source: "Reading",
    },
    Message {
        id: "chat.tools.verb.search.completed",
        source: "Searched",
    },
    Message {
        id: "chat.tools.verb.search.failed",
        source: "Tried to search",
    },
    Message {
        id: "chat.tools.verb.search.running",
        source: "Searching",
    },
    Message {
        id: "chat.tools.verb.subagent.completed",
        source: "Subagent",
    },
    Message {
        id: "chat.tools.verb.subagent.failed",
        source: "Subagent",
    },
    Message {
        id: "chat.tools.verb.subagent.running",
        source: "Subagent",
    },
    Message {
        id: "chat.tools.verb.web.completed",
        source: "Searched the web",
    },
    Message {
        id: "chat.tools.verb.web.failed",
        source: "Tried to search the web",
    },
    Message {
        id: "chat.tools.verb.web.running",
        source: "Searching the web",
    },
    Message {
        id: "chat.tools.web.past",
        source: "{n, plural, one {Searched the web # time} other {Searched the web # times}}",
    },
    Message {
        id: "chat.tools.web.present",
        source: "{n, plural, one {Searching the web # time} other {Searching the web # times}}",
    },
    Message {
        id: "chat.transcript",
        source: "Chat transcript",
    },
    Message {
        id: "chat.turn_diff.changed_files",
        source: "{files, plural, one {# changed file} other {# changed files}}",
    },
    Message {
        id: "chat.turn_diff.created",
        source: "Created",
    },
    Message {
        id: "chat.turn_diff.deleted",
        source: "Deleted",
    },
    Message {
        id: "chat.turn_diff.deleted_verb",
        source: "Deleted",
    },
    Message {
        id: "chat.turn_diff.edited",
        source: "Edited",
    },
    Message {
        id: "chat.turn_diff.hide",
        source: "Hide",
    },
    Message {
        id: "chat.turn_diff.more_lines",
        source: "… {n, plural, one {1 more line} other {# more lines}}",
    },
    Message {
        id: "chat.turn_diff.open",
        source: "Open",
    },
    Message {
        id: "chat.turn_diff.review",
        source: "Review",
    },
    Message {
        id: "chat.turn_diff.show_diff",
        source: "Show diff: {path}",
    },
    Message {
        id: "chat.turn_diff.show_more",
        source: "Show {n} more",
    },
    Message {
        id: "chat.turn_diff.unavailable",
        source: "No text diff is stored for this file.",
    },
    Message {
        id: "chat.usage_limit.auto_off",
        source: "Don't continue automatically",
    },
    Message {
        id: "chat.usage_limit.auto_on",
        source: "Continue automatically when the limit lifts",
    },
    Message {
        id: "chat.usage_limit.back_at",
        source: "Back at {time}",
    },
    Message {
        id: "chat.usage_limit.back_on",
        source: "Back on {date} at {time}",
    },
    Message {
        id: "chat.usage_limit.banner",
        source: "{title}. {status}",
    },
    Message {
        id: "chat.usage_limit.continue",
        source: "Continue",
    },
    Message {
        id: "chat.usage_limit.continue_prompt",
        source: "Continue",
    },
    Message {
        id: "chat.usage_limit.copy_error",
        source: "Copy error",
    },
    Message {
        id: "chat.usage_limit.dismiss",
        source: "Dismiss",
    },
    Message {
        id: "chat.usage_limit.more",
        source: "More",
    },
    Message {
        id: "chat.usage_limit.ready",
        source: "Ready to continue",
    },
    Message {
        id: "chat.usage_limit.title_rate",
        source: "{agent} rate limit hit",
    },
    Message {
        id: "chat.usage_limit.title_usage",
        source: "{agent} limit hit",
    },
    Message {
        id: "chat.usage_limit.used",
        source: "{percent}% of the window used",
    },
    Message {
        id: "chat.user_message",
        source: "User message",
    },
    Message {
        id: "chat.worker.aria",
        source: "Subagent {title}",
    },
    Message {
        id: "chat.worker.close",
        source: "Close subagent details",
    },
    Message {
        id: "chat.worker.dismiss",
        source: "Dismiss subagent details",
    },
    Message {
        id: "chat.worker.meta",
        source: "{state} · {duration} · {tokens} tok",
    },
    Message {
        id: "chat.worker.meta_no_state",
        source: "{duration} · {tokens} tok",
    },
    Message {
        id: "chat.worker.state.completed",
        source: "Completed",
    },
    Message {
        id: "chat.worker.state.failed",
        source: "Failed",
    },
    Message {
        id: "chat.worker.state.stopped",
        source: "Stopped",
    },
    Message {
        id: "chat.worker.state.working",
        source: "Working",
    },
    Message {
        id: "chat.worker.stop",
        source: "Stop",
    },
    Message {
        id: "chat.worker.stop_subagent",
        source: "Stop subagent",
    },
    Message {
        id: "chat.working",
        source: "Working…",
    },
    Message {
        id: "cleanup.and_more",
        source: "and {n} more",
    },
    Message {
        id: "cleanup.back",
        source: "Back",
    },
    Message {
        id: "cleanup.close",
        source: "Close",
    },
    Message {
        id: "cleanup.description",
        source: "Remove worktrees you no longer need. Each row shows what git knows about it.",
    },
    Message {
        id: "cleanup.discarding",
        source: "{n, plural, one {# has uncommitted changes that will be lost} other {# have uncommitted changes that will be lost}}",
    },
    Message {
        id: "cleanup.done_desc",
        source: "Here is what happened.",
    },
    Message {
        id: "cleanup.done_title",
        source: "Cleanup finished",
    },
    Message {
        id: "cleanup.filter.all",
        source: "All",
    },
    Message {
        id: "cleanup.filter.changed",
        source: "Has changes",
    },
    Message {
        id: "cleanup.filter.clean",
        source: "No changes",
    },
    Message {
        id: "cleanup.filter.idle",
        source: "Idle",
    },
    Message {
        id: "cleanup.filter.idle_days",
        source: "Idle {n}d+",
    },
    Message {
        id: "cleanup.filter.merged",
        source: "Merged",
    },
    Message {
        id: "cleanup.looking",
        source: "Looking for removable workspaces…",
    },
    Message {
        id: "cleanup.n_shown",
        source: "{n} shown",
    },
    Message {
        id: "cleanup.newest_first",
        source: "Newest first",
    },
    Message {
        id: "cleanup.none",
        source: "No other workspaces to clean up",
    },
    Message {
        id: "cleanup.oldest_first",
        source: "Oldest first",
    },
    Message {
        id: "cleanup.refresh",
        source: "Refresh",
    },
    Message {
        id: "cleanup.removable_list",
        source: "Removable workspaces",
    },
    Message {
        id: "cleanup.remove",
        source: "Delete",
    },
    Message {
        id: "cleanup.remove_confirm_desc",
        source: "The folders are deleted from disk. This cannot be undone.",
    },
    Message {
        id: "cleanup.remove_confirm_title",
        source: "{n, plural, one {Remove # workspace?} other {Remove # workspaces?}}",
    },
    Message {
        id: "cleanup.remove_n",
        source: "Delete {n}",
    },
    Message {
        id: "cleanup.removing_desc",
        source: "Git is removing the selected worktrees.",
    },
    Message {
        id: "cleanup.removing_title",
        source: "Removing workspaces",
    },
    Message {
        id: "cleanup.safe_summary",
        source: "{safe} safe to remove",
    },
    Message {
        id: "cleanup.scanned_ago",
        source: "Scanned {n}s ago",
    },
    Message {
        id: "cleanup.scanning",
        source: "Scanning worktrees…",
    },
    Message {
        id: "cleanup.scanning_short",
        source: "Scanning…",
    },
    Message {
        id: "cleanup.search",
        source: "Search workspaces",
    },
    Message {
        id: "cleanup.select_all",
        source: "Select all",
    },
    Message {
        id: "cleanup.select_safe",
        source: "Select safe",
    },
    Message {
        id: "cleanup.selected_summary",
        source: "{selected} selected",
    },
    Message {
        id: "cleanup.title",
        source: "Review workspaces",
    },
    Message {
        id: "cleanup.workspaces_to_remove",
        source: "Workspaces to remove",
    },
    Message {
        id: "common.cancel",
        source: "Cancel",
    },
    Message {
        id: "common.close_dialog",
        source: "Close dialog",
    },
    Message {
        id: "context.kind.estimated",
        source: "estimated",
    },
    Message {
        id: "context.kind.exact",
        source: "exact",
    },
    Message {
        id: "context_menu.dismiss",
        source: "Dismiss menu",
    },
    Message {
        id: "context_menu.menu",
        source: "Menu",
    },
    Message {
        id: "context_menu.submenu",
        source: "{title} submenu",
    },
    Message {
        id: "crash.dismiss",
        source: "Dismiss",
    },
    Message {
        id: "crash.location",
        source: "Location",
    },
    Message {
        id: "crash.message",
        source: "Message",
    },
    Message {
        id: "crash.no_message",
        source: "No error message",
    },
    Message {
        id: "crash.open_folder",
        source: "Open folder",
    },
    Message {
        id: "crash.subtitle",
        source: "A local crash record was saved. Nothing was sent over the network.",
    },
    Message {
        id: "crash.title",
        source: "Lumen closed unexpectedly",
    },
    Message {
        id: "crash.unknown_location",
        source: "Unknown location",
    },
    Message {
        id: "crash.version",
        source: "Version",
    },
    Message {
        id: "dashboard.activity_moved",
        source: "{activity} · {moved}",
    },
    Message {
        id: "dashboard.card_aria",
        source: "{name}, {status}",
    },
    Message {
        id: "dashboard.empty_detail",
        source: "Open a workspace to see its agents grouped by state.",
    },
    Message {
        id: "dashboard.empty_title",
        source: "No workspaces to show",
    },
    Message {
        id: "dashboard.lane.done",
        source: "Done",
    },
    Message {
        id: "dashboard.lane.idle",
        source: "Idle",
    },
    Message {
        id: "dashboard.lane.needs_you",
        source: "Needs you",
    },
    Message {
        id: "dashboard.lane.working",
        source: "Working",
    },
    Message {
        id: "dashboard.lane_aria",
        source: "{lane}, {n} cards",
    },
    Message {
        id: "dashboard.lane_empty",
        source: "Nothing here",
    },
    Message {
        id: "dashboard.move_left_aria",
        source: "Move {name} to the previous bucket",
    },
    Message {
        id: "dashboard.move_right_aria",
        source: "Move {name} to the next bucket",
    },
    Message {
        id: "dashboard.moved",
        source: "Moved",
    },
    Message {
        id: "dashboard.open_aria",
        source: "Open {name}",
    },
    Message {
        id: "dashboard.reset",
        source: "Reset",
    },
    Message {
        id: "dashboard.reset_aria",
        source: "Reset the bucket for {name}",
    },
    Message {
        id: "dashboard.state.archived",
        source: "Archived",
    },
    Message {
        id: "dashboard.state.sleeping",
        source: "Sleeping",
    },
    Message {
        id: "dashboard.summary",
        source: "{total} workspaces · {needs} need you · {working} working",
    },
    Message {
        id: "dashboard.title",
        source: "Dashboard",
    },
    Message {
        id: "feature.step.agents.lede",
        source: "Run several agents at once, track their progress, and let automation drive Lumen when it helps.",
    },
    Message {
        id: "feature.step.agents.point1",
        source: "Launch an installed CLI agent from the agent picker.",
    },
    Message {
        id: "feature.step.agents.point2",
        source: "Approve tool calls in place or from the approval toast.",
    },
    Message {
        id: "feature.step.agents.point3",
        source: "Review checkpoints and restore files when a turn goes wrong.",
    },
    Message {
        id: "feature.step.agents.title",
        source: "Agents",
    },
    Message {
        id: "feature.step.review.lede",
        source: "Review what changed, leave focused feedback, and send it back to the agent.",
    },
    Message {
        id: "feature.step.review.point1",
        source: "Stage, unstage and discard with a confirmation before anything is removed.",
    },
    Message {
        id: "feature.step.review.point2",
        source: "Switch between split and inline diff layouts.",
    },
    Message {
        id: "feature.step.review.point3",
        source: "Ask the agent to draft the commit message.",
    },
    Message {
        id: "feature.step.review.title",
        source: "Code Review",
    },
    Message {
        id: "feature.step.tasks.lede",
        source: "Start work directly from GitHub or Linear.",
    },
    Message {
        id: "feature.step.tasks.point1",
        source: "Open the Tasks page from the sidebar or the command palette.",
    },
    Message {
        id: "feature.step.tasks.point2",
        source: "Review changed files and checks beside the conversation.",
    },
    Message {
        id: "feature.step.tasks.point3",
        source: "Jump to a request or issue from the palettes with the filter chips.",
    },
    Message {
        id: "feature.step.tasks.title",
        source: "Tasks",
    },
    Message {
        id: "feature.step.workbench.lede",
        source: "Bring your terminal setup into Lumen, then split panes to keep servers, tests, logs, and agents running side by side.",
    },
    Message {
        id: "feature.step.workbench.point1",
        source: "Open the editor with live diagnostics and go-to-symbol.",
    },
    Message {
        id: "feature.step.workbench.point2",
        source: "Search the whole workspace and replace across files.",
    },
    Message {
        id: "feature.step.workbench.point3",
        source: "Keep listening ports and quick commands in the header.",
    },
    Message {
        id: "feature.step.workbench.title",
        source: "Workbench",
    },
    Message {
        id: "feature.step.workspaces.lede",
        source: "Lumen splits each task into an isolated workspace so agents can run in parallel.",
    },
    Message {
        id: "feature.step.workspaces.point1",
        source: "Switch workspaces from the sidebar or jump straight to one with the jump palette.",
    },
    Message {
        id: "feature.step.workspaces.point2",
        source: "Sleep, archive or remove workspaces without touching your files.",
    },
    Message {
        id: "feature.step.workspaces.point3",
        source: "Rename the display title and keep the branch name unchanged.",
    },
    Message {
        id: "feature.step.workspaces.title",
        source: "Workspaces",
    },
    Message {
        id: "forge.check.cancelled",
        source: "Cancelled",
    },
    Message {
        id: "forge.check.failed",
        source: "Failed",
    },
    Message {
        id: "forge.check.passed",
        source: "Passed",
    },
    Message {
        id: "forge.check.queued",
        source: "Queued",
    },
    Message {
        id: "forge.check.running",
        source: "Running",
    },
    Message {
        id: "forge.check.skipped",
        source: "Skipped",
    },
    Message {
        id: "forge.checks.checks",
        source: "Checks",
    },
    Message {
        id: "forge.checks.close",
        source: "Close checks",
    },
    Message {
        id: "forge.checks.item_aria",
        source: "{name}: {status} {conclusion}",
    },
    Message {
        id: "forge.checks.loading",
        source: "Loading checks…",
    },
    Message {
        id: "forge.checks.none",
        source: "No checks reported.",
    },
    Message {
        id: "forge.checks.refresh",
        source: "Refresh checks",
    },
    Message {
        id: "forge.checks.title",
        source: "Checks · {selector}",
    },
    Message {
        id: "forge.checks.unavailable",
        source: "Checks unavailable",
    },
    Message {
        id: "forge.comment_meta",
        source: "{author} · {created_at}",
    },
    Message {
        id: "forge.comment_unknown",
        source: "unknown",
    },
    Message {
        id: "forge.loading",
        source: "Loading…",
    },
    Message {
        id: "forge.pr.able_to_merge",
        source: "Able to merge",
    },
    Message {
        id: "forge.pr.auto_merge.armed",
        source: "Auto-merge on ({method})",
    },
    Message {
        id: "forge.pr.auto_merge.enable",
        source: "Auto-merge",
    },
    Message {
        id: "forge.pr.auto_merge.tip_armed",
        source: "Turn auto-merge off",
    },
    Message {
        id: "forge.pr.auto_merge.tip_behind",
        source: "Update the branch with its base first",
    },
    Message {
        id: "forge.pr.auto_merge.tip_checks_failing",
        source: "Fix the failing checks first",
    },
    Message {
        id: "forge.pr.auto_merge.tip_conflicts",
        source: "Resolve the merge conflicts first",
    },
    Message {
        id: "forge.pr.auto_merge.tip_draft",
        source: "Mark the pull request ready for review first",
    },
    Message {
        id: "forge.pr.auto_merge.tip_enable",
        source: "Merge automatically once the blockers clear",
    },
    Message {
        id: "forge.pr.auto_merge_working",
        source: "Updating auto-merge…",
    },
    Message {
        id: "forge.pr.back",
        source: "Back to Tasks",
    },
    Message {
        id: "forge.pr.checks_heading",
        source: "Checks ({n})",
    },
    Message {
        id: "forge.pr.checks_panel",
        source: "Checks panel",
    },
    Message {
        id: "forge.pr.comments_heading",
        source: "Comments ({n})",
    },
    Message {
        id: "forge.pr.confirm_merge",
        source: "Confirm merge #{n}",
    },
    Message {
        id: "forge.pr.description",
        source: "Description",
    },
    Message {
        id: "forge.pr.draft.cancel",
        source: "Cancel",
    },
    Message {
        id: "forge.pr.draft.file_hint",
        source: "Write a comment on this file — Enter to send, Esc to cancel",
    },
    Message {
        id: "forge.pr.draft.reply_hint",
        source: "Write a reply — Enter to send, Esc to cancel",
    },
    Message {
        id: "forge.pr.draft.send",
        source: "Send",
    },
    Message {
        id: "forge.pr.files.added",
        source: "Added",
    },
    Message {
        id: "forge.pr.files.collapse",
        source: "Hide the diff of {path}",
    },
    Message {
        id: "forge.pr.files.comment",
        source: "Comment on {path}",
    },
    Message {
        id: "forge.pr.files.copied",
        source: "Copied",
    },
    Message {
        id: "forge.pr.files.expand",
        source: "Show the diff of {path}",
    },
    Message {
        id: "forge.pr.files.failed",
        source: "Could not read the changed files",
    },
    Message {
        id: "forge.pr.files.loading",
        source: "Reading the changed files…",
    },
    Message {
        id: "forge.pr.files.mark_viewed",
        source: "Mark {path} as viewed",
    },
    Message {
        id: "forge.pr.files.modified",
        source: "Modified",
    },
    Message {
        id: "forge.pr.files.no_patch",
        source: "No text diff for this file",
    },
    Message {
        id: "forge.pr.files.none",
        source: "No files changed",
    },
    Message {
        id: "forge.pr.files.removed",
        source: "Removed",
    },
    Message {
        id: "forge.pr.files.renamed",
        source: "Renamed",
    },
    Message {
        id: "forge.pr.files.split",
        source: "Split",
    },
    Message {
        id: "forge.pr.files.summary",
        source: "{viewed} of {total} files viewed",
    },
    Message {
        id: "forge.pr.files.tree_collapse",
        source: "Collapse file tree",
    },
    Message {
        id: "forge.pr.files.tree_show",
        source: "Show file tree",
    },
    Message {
        id: "forge.pr.files.unified",
        source: "Unified",
    },
    Message {
        id: "forge.pr.files.unmark_viewed",
        source: "Mark {path} as not viewed",
    },
    Message {
        id: "forge.pr.files.viewed",
        source: "Viewed",
    },
    Message {
        id: "forge.pr.files.viewed_short",
        source: "{viewed}/{count} viewed",
    },
    Message {
        id: "forge.pr.issue_title",
        source: "Issue #{number}",
    },
    Message {
        id: "forge.pr.loading",
        source: "Loading pull request…",
    },
    Message {
        id: "forge.pr.merge",
        source: "Merge",
    },
    Message {
        id: "forge.pr.merge.status.behind",
        source: "Behind the base branch",
    },
    Message {
        id: "forge.pr.merge.status.blocked",
        source: "Merging is blocked",
    },
    Message {
        id: "forge.pr.merge.status.changes_requested",
        source: "Changes requested",
    },
    Message {
        id: "forge.pr.merge.status.checking",
        source: "Checking mergeability…",
    },
    Message {
        id: "forge.pr.merge.status.checks_failing",
        source: "Checks are failing",
    },
    Message {
        id: "forge.pr.merge.status.checks_running",
        source: "Checks are running",
    },
    Message {
        id: "forge.pr.merge.status.closed",
        source: "Closed",
    },
    Message {
        id: "forge.pr.merge.status.conflicts",
        source: "Has merge conflicts",
    },
    Message {
        id: "forge.pr.merge.status.draft",
        source: "Draft",
    },
    Message {
        id: "forge.pr.merge.status.merged",
        source: "Merged",
    },
    Message {
        id: "forge.pr.merge.status.optional_failing",
        source: "Able to merge, optional checks failed",
    },
    Message {
        id: "forge.pr.merge.status.ready",
        source: "Able to merge",
    },
    Message {
        id: "forge.pr.merge.status.review_required",
        source: "Review required",
    },
    Message {
        id: "forge.pr.merge.status.unstable",
        source: "Optional checks are failing",
    },
    Message {
        id: "forge.pr.merge.tip.behind",
        source: "Update the branch with its base before merging",
    },
    Message {
        id: "forge.pr.merge.tip.blocked",
        source: "The base branch rules block this merge",
    },
    Message {
        id: "forge.pr.merge.tip.changes_requested",
        source: "A reviewer requested changes",
    },
    Message {
        id: "forge.pr.merge.tip.checking",
        source: "The host is still computing mergeability",
    },
    Message {
        id: "forge.pr.merge.tip.checks_failing",
        source: "Required checks are failing",
    },
    Message {
        id: "forge.pr.merge.tip.checks_running",
        source: "Wait for the required checks to finish, or turn on auto-merge",
    },
    Message {
        id: "forge.pr.merge.tip.closed",
        source: "Closed pull requests cannot be merged",
    },
    Message {
        id: "forge.pr.merge.tip.conflicts",
        source: "Resolve the merge conflicts before merging",
    },
    Message {
        id: "forge.pr.merge.tip.draft",
        source: "Draft pull requests cannot be merged; mark it ready for review first",
    },
    Message {
        id: "forge.pr.merge.tip.merged",
        source: "Already merged",
    },
    Message {
        id: "forge.pr.merge.tip.optional_failing",
        source: "Optional checks failed; merging is still allowed",
    },
    Message {
        id: "forge.pr.merge.tip.ready",
        source: "Merge this pull request",
    },
    Message {
        id: "forge.pr.merge.tip.review_required",
        source: "An approving review is required",
    },
    Message {
        id: "forge.pr.merge.tip.unstable",
        source: "Optional checks are failing; merging is still allowed",
    },
    Message {
        id: "forge.pr.merge_rebase",
        source: "Rebase and merge",
    },
    Message {
        id: "forge.pr.merge_squash",
        source: "Squash and merge",
    },
    Message {
        id: "forge.pr.meta",
        source: "{head} → {base} · {state} · {author} · mergeable:{mergeable} · checks:{checks}",
    },
    Message {
        id: "forge.pr.method",
        source: "Method: {flag}",
    },
    Message {
        id: "forge.pr.no_comments",
        source: "No comments yet. Use /forge comment <text> to post one.",
    },
    Message {
        id: "forge.pr.open_hint",
        source: "Open a pull request with /forge pr-view <number>",
    },
    Message {
        id: "forge.pr.posting",
        source: "Posting…",
    },
    Message {
        id: "forge.pr.reactions",
        source: "{n} reactions",
    },
    Message {
        id: "forge.pr.repo_fallback",
        source: "Repository",
    },
    Message {
        id: "forge.pr.reviewers.APPROVED",
        source: "Approved",
    },
    Message {
        id: "forge.pr.reviewers.CHANGES_REQUESTED",
        source: "Changes requested",
    },
    Message {
        id: "forge.pr.reviewers.COMMENTED",
        source: "Commented",
    },
    Message {
        id: "forge.pr.reviewers.DISMISSED",
        source: "Dismissed",
    },
    Message {
        id: "forge.pr.reviewers.REQUESTED",
        source: "Requested",
    },
    Message {
        id: "forge.pr.reviewers.heading",
        source: "Reviewers",
    },
    Message {
        id: "forge.pr.reviewers.none",
        source: "No reviewers requested",
    },
    Message {
        id: "forge.pr.tab_checks",
        source: "Checks",
    },
    Message {
        id: "forge.pr.tab_conversation",
        source: "Conversation",
    },
    Message {
        id: "forge.pr.tab_files",
        source: "Files",
    },
    Message {
        id: "forge.pr.threads.failed",
        source: "Could not read review threads",
    },
    Message {
        id: "forge.pr.threads.heading",
        source: "Review threads ({n})",
    },
    Message {
        id: "forge.pr.threads.hide",
        source: "Hide thread on {path}",
    },
    Message {
        id: "forge.pr.threads.line",
        source: "Line {n}",
    },
    Message {
        id: "forge.pr.threads.loading",
        source: "Reading review threads…",
    },
    Message {
        id: "forge.pr.threads.none",
        source: "No review threads",
    },
    Message {
        id: "forge.pr.threads.outdated",
        source: "Outdated",
    },
    Message {
        id: "forge.pr.threads.replies",
        source: "{n} replies",
    },
    Message {
        id: "forge.pr.threads.reply",
        source: "Reply",
    },
    Message {
        id: "forge.pr.threads.resolve",
        source: "Resolve",
    },
    Message {
        id: "forge.pr.threads.resolved",
        source: "Resolved",
    },
    Message {
        id: "forge.pr.threads.show",
        source: "Show resolved thread on {path}",
    },
    Message {
        id: "forge.pr.threads.unresolve",
        source: "Unresolve",
    },
    Message {
        id: "forge.pr.threads.unresolved",
        source: "Unresolved",
    },
    Message {
        id: "forge.pr.unknown_author",
        source: "unknown author",
    },
    Message {
        id: "forge.pr.working",
        source: "Working…",
    },
    Message {
        id: "forge.projects.add",
        source: "Add",
    },
    Message {
        id: "forge.projects.choose",
        source: "Choose a project",
    },
    Message {
        id: "forge.projects.choose_hint",
        source: "Choose a project to get started.",
    },
    Message {
        id: "forge.projects.choose_sub",
        source: "Use the project picker above or paste a project URL.",
    },
    Message {
        id: "forge.projects.clear_field",
        source: "Clear field",
    },
    Message {
        id: "forge.projects.clear_filter",
        source: "Clear filter",
    },
    Message {
        id: "forge.projects.close_editor",
        source: "Close editor",
    },
    Message {
        id: "forge.projects.count",
        source: "{count} items",
    },
    Message {
        id: "forge.projects.filter_aria",
        source: "Filter project items",
    },
    Message {
        id: "forge.projects.filter_placeholder",
        source: "Filter items…",
    },
    Message {
        id: "forge.projects.loading",
        source: "Loading project…",
    },
    Message {
        id: "forge.projects.move",
        source: "Move",
    },
    Message {
        id: "forge.projects.no_fields",
        source: "This view has no fields to show.",
    },
    Message {
        id: "forge.projects.no_items",
        source: "No items",
    },
    Message {
        id: "forge.projects.no_rows",
        source: "No items match the filter.",
    },
    Message {
        id: "forge.projects.open_github",
        source: "Open in GitHub",
    },
    Message {
        id: "forge.projects.open_item",
        source: "Open item in browser",
    },
    Message {
        id: "forge.projects.paste_placeholder",
        source: "Add by URL or owner/number",
    },
    Message {
        id: "forge.projects.picker_close",
        source: "Close project picker",
    },
    Message {
        id: "forge.projects.picker_none",
        source: "No projects found.",
    },
    Message {
        id: "forge.projects.picker_search",
        source: "Search projects",
    },
    Message {
        id: "forge.projects.refresh",
        source: "Refresh project",
    },
    Message {
        id: "forge.projects.retry",
        source: "Retry",
    },
    Message {
        id: "forge.projects.roadmap_no_dates",
        source: "No date or iteration fields with values to draw.",
    },
    Message {
        id: "forge.tasks.checks.failing",
        source: "{count} failing",
    },
    Message {
        id: "forge.tasks.checks.none",
        source: "No checks",
    },
    Message {
        id: "forge.tasks.checks.open",
        source: "Open PR checks",
    },
    Message {
        id: "forge.tasks.checks.passing",
        source: "{passed} of {total} passing",
    },
    Message {
        id: "forge.tasks.checks.pending",
        source: "{count} pending",
    },
    Message {
        id: "forge.tasks.col.assignee",
        source: "Assignee",
    },
    Message {
        id: "forge.tasks.col.assignees",
        source: "Assignees",
    },
    Message {
        id: "forge.tasks.col.checks",
        source: "Checks",
    },
    Message {
        id: "forge.tasks.col.id",
        source: "ID",
    },
    Message {
        id: "forge.tasks.col.merge",
        source: "Merge",
    },
    Message {
        id: "forge.tasks.col.reviewers",
        source: "Reviewers",
    },
    Message {
        id: "forge.tasks.col.source",
        source: "Source",
    },
    Message {
        id: "forge.tasks.col.state",
        source: "State",
    },
    Message {
        id: "forge.tasks.col.status",
        source: "Status",
    },
    Message {
        id: "forge.tasks.col.title",
        source: "Title / context",
    },
    Message {
        id: "forge.tasks.col.updated",
        source: "Updated",
    },
    Message {
        id: "forge.tasks.copy_link",
        source: "Copy link",
    },
    Message {
        id: "forge.tasks.draft",
        source: "Draft",
    },
    Message {
        id: "forge.tasks.filter.any",
        source: "Any",
    },
    Message {
        id: "forge.tasks.filter.assignee",
        source: "Assignee",
    },
    Message {
        id: "forge.tasks.filter.author",
        source: "Author",
    },
    Message {
        id: "forge.tasks.filter.closed",
        source: "Closed",
    },
    Message {
        id: "forge.tasks.filter.draft",
        source: "Draft",
    },
    Message {
        id: "forge.tasks.filter.drafts",
        source: "Drafts",
    },
    Message {
        id: "forge.tasks.filter.label",
        source: "Label",
    },
    Message {
        id: "forge.tasks.filter.merged",
        source: "Merged",
    },
    Message {
        id: "forge.tasks.filter.none",
        source: "None in the loaded rows",
    },
    Message {
        id: "forge.tasks.filter.open",
        source: "Open",
    },
    Message {
        id: "forge.tasks.filter.ready",
        source: "Ready",
    },
    Message {
        id: "forge.tasks.filter.reviewer",
        source: "Reviewer",
    },
    Message {
        id: "forge.tasks.filter.state",
        source: "State",
    },
    Message {
        id: "forge.tasks.filter_source",
        source: "Source: {value}",
    },
    Message {
        id: "forge.tasks.filter_state",
        source: "State: {value}",
    },
    Message {
        id: "forge.tasks.filter_type",
        source: "Type: {value}",
    },
    Message {
        id: "forge.tasks.filters",
        source: "Filters",
    },
    Message {
        id: "forge.tasks.filters_aria",
        source: "Filter tasks",
    },
    Message {
        id: "forge.tasks.kind.issue",
        source: "Issue",
    },
    Message {
        id: "forge.tasks.kind.pr",
        source: "PR",
    },
    Message {
        id: "forge.tasks.loading",
        source: "Loading tasks…",
    },
    Message {
        id: "forge.tasks.merge.blocked",
        source: "Blocked",
    },
    Message {
        id: "forge.tasks.merge.checking",
        source: "Checking",
    },
    Message {
        id: "forge.tasks.merge.closed",
        source: "Closed",
    },
    Message {
        id: "forge.tasks.merge.conflicts",
        source: "Conflicts",
    },
    Message {
        id: "forge.tasks.merge.draft",
        source: "Draft",
    },
    Message {
        id: "forge.tasks.merge.merged",
        source: "Merged",
    },
    Message {
        id: "forge.tasks.merge.ready",
        source: "Ready",
    },
    Message {
        id: "forge.tasks.more_actions",
        source: "More actions",
    },
    Message {
        id: "forge.tasks.new",
        source: "New",
    },
    Message {
        id: "forge.tasks.new_issue_hint",
        source: "Describe the new issue as /forge create-issue <title>",
    },
    Message {
        id: "forge.tasks.no_description",
        source: "(no description)",
    },
    Message {
        id: "forge.tasks.no_reviewers",
        source: "No reviewers",
    },
    Message {
        id: "forge.tasks.none",
        source: "No tasks match these filters",
    },
    Message {
        id: "forge.tasks.open_browser",
        source: "Open in browser",
    },
    Message {
        id: "forge.tasks.open_external",
        source: "Open in browser",
    },
    Message {
        id: "forge.tasks.pagination_aria",
        source: "Pagination",
    },
    Message {
        id: "forge.tasks.pagination_next",
        source: "Next",
    },
    Message {
        id: "forge.tasks.pagination_page",
        source: "Page {page}",
    },
    Message {
        id: "forge.tasks.pagination_prev",
        source: "Previous",
    },
    Message {
        id: "forge.tasks.project_aria",
        source: "Project: {value}",
    },
    Message {
        id: "forge.tasks.projects_failed",
        source: "{failed} of {count} projects failed to load",
    },
    Message {
        id: "forge.tasks.projects_failed_one",
        source: "{failed} of {count} project failed to load",
    },
    Message {
        id: "forge.tasks.provider.github",
        source: "GitHub",
    },
    Message {
        id: "forge.tasks.provider.gitlab",
        source: "GitLab",
    },
    Message {
        id: "forge.tasks.provider.jira",
        source: "Jira",
    },
    Message {
        id: "forge.tasks.provider.linear",
        source: "Linear",
    },
    Message {
        id: "forge.tasks.refresh",
        source: "Refresh",
    },
    Message {
        id: "forge.tasks.row_aria",
        source: "{kind}: {title}",
    },
    Message {
        id: "forge.tasks.scope.all",
        source: "All projects",
    },
    Message {
        id: "forge.tasks.scope.count",
        source: "{count} projects",
    },
    Message {
        id: "forge.tasks.scope.none",
        source: "No projects",
    },
    Message {
        id: "forge.tasks.scope.one",
        source: "1 project",
    },
    Message {
        id: "forge.tasks.scope_aria",
        source: "Repository scope: {value}",
    },
    Message {
        id: "forge.tasks.search_aria",
        source: "Search tasks",
    },
    Message {
        id: "forge.tasks.search_clear",
        source: "Clear search",
    },
    Message {
        id: "forge.tasks.search_placeholder",
        source: "Search or filter, e.g. is:pr author:name",
    },
    Message {
        id: "forge.tasks.source_aria",
        source: "Source: {value}",
    },
    Message {
        id: "forge.tasks.start",
        source: "Start",
    },
    Message {
        id: "forge.tasks.start_aria",
        source: "Start workspace from {kind}: {title}",
    },
    Message {
        id: "forge.tasks.status.closed",
        source: "Closed",
    },
    Message {
        id: "forge.tasks.status.done",
        source: "Done",
    },
    Message {
        id: "forge.tasks.status.open",
        source: "Open",
    },
    Message {
        id: "forge.tasks.tab.all",
        source: "All",
    },
    Message {
        id: "forge.tasks.tab.issues",
        source: "Issues",
    },
    Message {
        id: "forge.tasks.tab.projects",
        source: "Projects",
    },
    Message {
        id: "forge.tasks.tab.prs",
        source: "PRs",
    },
    Message {
        id: "forge.tasks.title",
        source: "Tasks",
    },
    Message {
        id: "forge.tasks.unassigned",
        source: "Unassigned",
    },
    Message {
        id: "forge.tasks.unavailable",
        source: "{source} source unavailable: {detail}",
    },
    Message {
        id: "forge.tasks.unknown_author",
        source: "unknown author",
    },
    Message {
        id: "forge.tasks.use_hint",
        source: "Use /forge or /linear /jira, then Refresh to reload.",
    },
    Message {
        id: "git.branch.cancel",
        source: "Cancel",
    },
    Message {
        id: "git.branch.create",
        source: "Create",
    },
    Message {
        id: "git.branch.delete",
        source: "Delete branch",
    },
    Message {
        id: "git.branch.delete_body",
        source: "The branch is removed. Its commits stay in the reflog for a while.",
    },
    Message {
        id: "git.branch.delete_btn",
        source: "Delete",
    },
    Message {
        id: "git.branch.delete_title",
        source: "Delete branch {name}?",
    },
    Message {
        id: "git.branch.empty",
        source: "No branches",
    },
    Message {
        id: "git.branch.failed",
        source: "Could not read the branches",
    },
    Message {
        id: "git.branch.filter",
        source: "Filter branches",
    },
    Message {
        id: "git.branch.force_body",
        source: "It has commits that are not merged anywhere else. Deleting it can lose that work.",
    },
    Message {
        id: "git.branch.force_btn",
        source: "Force delete",
    },
    Message {
        id: "git.branch.force_title",
        source: "Force delete {name}?",
    },
    Message {
        id: "git.branch.loading",
        source: "Reading branches…",
    },
    Message {
        id: "git.branch.local",
        source: "Local",
    },
    Message {
        id: "git.branch.new",
        source: "New",
    },
    Message {
        id: "git.branch.placeholder_create",
        source: "New branch name",
    },
    Message {
        id: "git.branch.placeholder_rename",
        source: "New name",
    },
    Message {
        id: "git.branch.remote",
        source: "Remote",
    },
    Message {
        id: "git.branch.rename",
        source: "Rename branch",
    },
    Message {
        id: "git.branch.rename_do",
        source: "Rename",
    },
    Message {
        id: "git.branch.switch",
        source: "Switch to this branch",
    },
    Message {
        id: "git.bulk.clear",
        source: "Clear selection",
    },
    Message {
        id: "git.bulk.discard",
        source: "Discard selected changes",
    },
    Message {
        id: "git.bulk.discard_body",
        source: "Tracked files are restored and untracked files are deleted. This cannot be undone.",
    },
    Message {
        id: "git.bulk.discard_title",
        source: "Discard the selected files?",
    },
    Message {
        id: "git.bulk.select",
        source: "Select file",
    },
    Message {
        id: "git.bulk.selected",
        source: "{n} selected",
    },
    Message {
        id: "git.bulk.stage",
        source: "Stage selected files",
    },
    Message {
        id: "git.bulk.unstage",
        source: "Unstage selected files",
    },
    Message {
        id: "git.commit.by",
        source: "{author} · {when}",
    },
    Message {
        id: "git.commit.copied",
        source: "Copied the commit hash",
    },
    Message {
        id: "git.commit.copy",
        source: "Copy commit hash",
    },
    Message {
        id: "git.commit.files",
        source: "Changed files ({n})",
    },
    Message {
        id: "git.commit.merge",
        source: "Merge commit: changes are shown against the first parent",
    },
    Message {
        id: "git.commit.no_files",
        source: "No files changed",
    },
    Message {
        id: "git.depth.branch_created",
        source: "Created and switched to the new branch",
    },
    Message {
        id: "git.depth.branch_deleted",
        source: "Deleted the branch",
    },
    Message {
        id: "git.depth.branch_renamed",
        source: "Renamed the branch",
    },
    Message {
        id: "git.depth.cannot_delete_current",
        source: "Switch to another branch before deleting this one",
    },
    Message {
        id: "git.depth.commit_undone",
        source: "Undid the last commit; its changes are staged",
    },
    Message {
        id: "git.depth.discarded_n",
        source: "Discarded {n} selected files",
    },
    Message {
        id: "git.depth.name_empty",
        source: "Enter a branch name",
    },
    Message {
        id: "git.depth.name_invalid",
        source: "This is not a valid branch name",
    },
    Message {
        id: "git.depth.name_taken",
        source: "A branch with this name already exists",
    },
    Message {
        id: "git.depth.no_base",
        source: "There is no comparison base to rebase onto",
    },
    Message {
        id: "git.depth.no_skip",
        source: "A merge cannot be skipped; continue or abort it",
    },
    Message {
        id: "git.depth.nothing_to_stash",
        source: "There are no changes to stash",
    },
    Message {
        id: "git.depth.nothing_to_undo",
        source: "There is no commit to undo",
    },
    Message {
        id: "git.depth.operation_aborted",
        source: "Aborted the operation",
    },
    Message {
        id: "git.depth.operation_continued",
        source: "Continued the operation",
    },
    Message {
        id: "git.depth.rebased",
        source: "Rebased onto {base}",
    },
    Message {
        id: "git.depth.resolve_first",
        source: "Resolve the conflicts first",
    },
    Message {
        id: "git.depth.sent_to_agent",
        source: "Sent the failure to the agent",
    },
    Message {
        id: "git.depth.stash_applied",
        source: "Applied the stash",
    },
    Message {
        id: "git.depth.stash_dropped",
        source: "Dropped the stash",
    },
    Message {
        id: "git.depth.stash_popped",
        source: "Applied and dropped the stash",
    },
    Message {
        id: "git.depth.stashed",
        source: "Stashed the changes",
    },
    Message {
        id: "git.depth.switched",
        source: "Switched to {name}",
    },
    Message {
        id: "git.history.all",
        source: "All branches",
    },
    Message {
        id: "git.history.back",
        source: "Back to history",
    },
    Message {
        id: "git.history.current",
        source: "Current branch",
    },
    Message {
        id: "git.history.empty",
        source: "No commits yet",
    },
    Message {
        id: "git.history.empty_detail",
        source: "Commit your changes and they appear here with the branch graph.",
    },
    Message {
        id: "git.history.failed",
        source: "Could not read the history",
    },
    Message {
        id: "git.history.loading",
        source: "Reading commits…",
    },
    Message {
        id: "git.history.more",
        source: "Load more",
    },
    Message {
        id: "git.history.refresh",
        source: "Refresh history",
    },
    Message {
        id: "git.history.scope",
        source: "Switch between all branches and the current branch",
    },
    Message {
        id: "git.history.title",
        source: "Recent commits",
    },
    Message {
        id: "git.menu.pr",
        source: "Create pull request…",
    },
    Message {
        id: "git.menu.rebase",
        source: "Rebase onto base",
    },
    Message {
        id: "git.menu.stash",
        source: "Stash changes",
    },
    Message {
        id: "git.menu.undo",
        source: "Undo last commit",
    },
    Message {
        id: "git.op.abort",
        source: "Abort",
    },
    Message {
        id: "git.op.cherry_pick",
        source: "Cherry-pick in progress",
    },
    Message {
        id: "git.op.conflicts",
        source: "{n} files still have conflicts. Resolve them, then continue.",
    },
    Message {
        id: "git.op.continue",
        source: "Continue",
    },
    Message {
        id: "git.op.merge",
        source: "Merge in progress",
    },
    Message {
        id: "git.op.ready",
        source: "All conflicts are resolved. Continue to finish.",
    },
    Message {
        id: "git.op.rebase",
        source: "Rebase in progress",
    },
    Message {
        id: "git.op.revert",
        source: "Revert in progress",
    },
    Message {
        id: "git.op.skip",
        source: "Skip",
    },
    Message {
        id: "git.pr.cancel",
        source: "Cancel",
    },
    Message {
        id: "git.pr.close",
        source: "Close",
    },
    Message {
        id: "git.pr.copy",
        source: "Copy link",
    },
    Message {
        id: "git.pr.create",
        source: "Create",
    },
    Message {
        id: "git.pr.created",
        source: "Created the pull request",
    },
    Message {
        id: "git.pr.created_already",
        source: "The pull request is already created",
    },
    Message {
        id: "git.pr.creating",
        source: "Creating the pull request…",
    },
    Message {
        id: "git.pr.creating_short",
        source: "Creating…",
    },
    Message {
        id: "git.pr.detached",
        source: "Check out a branch before opening a pull request",
    },
    Message {
        id: "git.pr.done",
        source: "Pull request created",
    },
    Message {
        id: "git.pr.draft",
        source: "Open as draft",
    },
    Message {
        id: "git.pr.facts",
        source: "{commits} commits · {files} files",
    },
    Message {
        id: "git.pr.failed",
        source: "Could not create the pull request",
    },
    Message {
        id: "git.pr.field_body",
        source: "Description",
    },
    Message {
        id: "git.pr.field_reviewers",
        source: "Reviewers",
    },
    Message {
        id: "git.pr.field_title",
        source: "Title",
    },
    Message {
        id: "git.pr.placeholder_body",
        source: "Describe the change",
    },
    Message {
        id: "git.pr.placeholder_reviewers",
        source: "Usernames, separated by commas",
    },
    Message {
        id: "git.pr.placeholder_title",
        source: "Pull request title",
    },
    Message {
        id: "git.pr.publish_hint",
        source: "The branch is pushed first.",
    },
    Message {
        id: "git.pr.regenerate",
        source: "Regenerate",
    },
    Message {
        id: "git.pr.title",
        source: "Create pull request",
    },
    Message {
        id: "git.pr.title_empty",
        source: "Enter a title",
    },
    Message {
        id: "git.pr.url_copied",
        source: "Copied the pull request link",
    },
    Message {
        id: "git.recover.ai",
        source: "Fix with AI",
    },
    Message {
        id: "git.recover.auth",
        source: "The remote refused your credentials",
    },
    Message {
        id: "git.recover.conflict",
        source: "The pull stopped on merge conflicts",
    },
    Message {
        id: "git.recover.conflicts",
        source: "Open conflicts",
    },
    Message {
        id: "git.recover.dirty",
        source: "Local changes would be overwritten",
    },
    Message {
        id: "git.recover.diverged",
        source: "The remote has commits you do not have",
    },
    Message {
        id: "git.recover.force",
        source: "Force push (with lease)",
    },
    Message {
        id: "git.recover.network",
        source: "The remote could not be reached",
    },
    Message {
        id: "git.recover.no_upstream",
        source: "This branch is not published yet",
    },
    Message {
        id: "git.recover.other",
        source: "git {op} failed",
    },
    Message {
        id: "git.recover.publish",
        source: "Publish branch",
    },
    Message {
        id: "git.recover.pull",
        source: "Pull",
    },
    Message {
        id: "git.recover.retry",
        source: "Try again",
    },
    Message {
        id: "git.recover.stash",
        source: "Stash changes",
    },
    Message {
        id: "git.stash.apply",
        source: "Apply",
    },
    Message {
        id: "git.stash.drop",
        source: "Drop",
    },
    Message {
        id: "git.stash.drop_body",
        source: "{name} and the changes in it are deleted. This cannot be undone.",
    },
    Message {
        id: "git.stash.drop_title",
        source: "Drop this stash?",
    },
    Message {
        id: "git.stash.empty",
        source: "No stashes",
    },
    Message {
        id: "git.stash.empty_detail",
        source: "A stash saves your working changes so you can switch tasks. Type an optional message and press Stash.",
    },
    Message {
        id: "git.stash.failed",
        source: "Could not read the stashes",
    },
    Message {
        id: "git.stash.loading",
        source: "Reading stashes…",
    },
    Message {
        id: "git.stash.message",
        source: "Stash message",
    },
    Message {
        id: "git.stash.meta",
        source: "{name} · {branch} · {when}",
    },
    Message {
        id: "git.stash.placeholder",
        source: "Stash message (optional)",
    },
    Message {
        id: "git.stash.pop",
        source: "Pop",
    },
    Message {
        id: "git.stash.push",
        source: "Stash",
    },
    Message {
        id: "git.stash.unnamed",
        source: "Stashed changes",
    },
    Message {
        id: "git.undo.body",
        source: "The commit is removed from the branch. Its changes stay staged and its message returns to the commit box.",
    },
    Message {
        id: "git.undo.btn",
        source: "Undo commit",
    },
    Message {
        id: "git.undo.title",
        source: "Undo the last commit?",
    },
    Message {
        id: "git.view.branches",
        source: "Branches",
    },
    Message {
        id: "git.view.changes",
        source: "Changes",
    },
    Message {
        id: "git.view.history",
        source: "History",
    },
    Message {
        id: "git.view.stashes",
        source: "Stashes",
    },
    Message {
        id: "history.all_models",
        source: "All models",
    },
    Message {
        id: "history.all_workspaces",
        source: "All workspaces",
    },
    Message {
        id: "history.clear",
        source: "Clear",
    },
    Message {
        id: "history.date_filter",
        source: "Date: {range}",
    },
    Message {
        id: "history.delete",
        source: "Delete",
    },
    Message {
        id: "history.delete_selected",
        source: "Delete selected",
    },
    Message {
        id: "history.deselect",
        source: "Deselect",
    },
    Message {
        id: "history.empty_hint",
        source: "Change the search text or clear the filters to see more sessions.",
    },
    Message {
        id: "history.empty_session",
        source: "(empty session)",
    },
    Message {
        id: "history.empty_title",
        source: "No sessions match",
    },
    Message {
        id: "history.error_count",
        source: "{n, plural, one {# error} other {# errors}}",
    },
    Message {
        id: "history.errors_only",
        source: "Errors only",
    },
    Message {
        id: "history.export",
        source: "Export",
    },
    Message {
        id: "history.export_selected",
        source: "Export selected",
    },
    Message {
        id: "history.fork",
        source: "Fork",
    },
    Message {
        id: "history.has_errors",
        source: "Has errors",
    },
    Message {
        id: "history.list_label",
        source: "Session history",
    },
    Message {
        id: "history.model_filter",
        source: "Model: {name}",
    },
    Message {
        id: "history.open",
        source: "Open",
    },
    Message {
        id: "history.press_again",
        source: "Press again",
    },
    Message {
        id: "history.reset",
        source: "Reset",
    },
    Message {
        id: "history.row_meta",
        source: "{workspace} · {model} · {age} · {messages, plural, one {# msg} other {# msgs}} · {tokens} tok · ${cost}",
    },
    Message {
        id: "history.search_placeholder",
        source: "Search titles and messages (type to filter)",
    },
    Message {
        id: "history.select",
        source: "Select",
    },
    Message {
        id: "history.select_all",
        source: "Select all",
    },
    Message {
        id: "history.select_aria",
        source: "{action} {title}",
    },
    Message {
        id: "history.selected_n",
        source: "{n} selected",
    },
    Message {
        id: "history.untitled",
        source: "Untitled session",
    },
    Message {
        id: "history.ws_filter",
        source: "WS: {name}",
    },
    Message {
        id: "inbox.bucket.needs_you",
        source: "Needs you",
    },
    Message {
        id: "inbox.bucket.read",
        source: "Read",
    },
    Message {
        id: "inbox.bucket.unread",
        source: "Unread",
    },
    Message {
        id: "inbox.clear",
        source: "Clear",
    },
    Message {
        id: "inbox.clear_aria",
        source: "Clear: {title}",
    },
    Message {
        id: "inbox.clear_read",
        source: "Clear read",
    },
    Message {
        id: "inbox.empty_detail",
        source: "Agents waiting on you, bots with tasks for you and finished work show up here. Running agents stay on their workspace cards.",
    },
    Message {
        id: "inbox.empty_title",
        source: "You’re all caught up",
    },
    Message {
        id: "inbox.filter_aria",
        source: "Filter notifications",
    },
    Message {
        id: "inbox.filter_none",
        source: "No notifications match the {filter} filter",
    },
    Message {
        id: "inbox.list_aria",
        source: "Inbox notifications",
    },
    Message {
        id: "inbox.mark_all_read",
        source: "Mark all read",
    },
    Message {
        id: "inbox.mark_read",
        source: "Mark read",
    },
    Message {
        id: "inbox.mark_unread",
        source: "Mark unread",
    },
    Message {
        id: "inbox.no_unread",
        source: "No unread",
    },
    Message {
        id: "inbox.open_source",
        source: "Open source session: {title}",
    },
    Message {
        id: "inbox.paired.count",
        source: "{n} paired",
    },
    Message {
        id: "inbox.paired.empty",
        source: "No paired clients. Pair a phone from Settings → Mobile.",
    },
    Message {
        id: "inbox.paired.never_seen",
        source: "Never",
    },
    Message {
        id: "inbox.paired.title",
        source: "Paired clients",
    },
    Message {
        id: "inbox.show_all",
        source: "Show all",
    },
    Message {
        id: "inbox.title",
        source: "Activity",
    },
    Message {
        id: "inbox.toggle_aria",
        source: "{action}: {title}",
    },
    Message {
        id: "inbox.unread_n",
        source: "{n} unread",
    },
    Message {
        id: "inspector.conflict.back",
        source: "Back to Source Control",
    },
    Message {
        id: "inspector.conflict.base",
        source: "Base · {label}",
    },
    Message {
        id: "inspector.conflict.chip",
        source: "Conflict",
    },
    Message {
        id: "inspector.conflict.could_not_read",
        source: "Could not read the conflict",
    },
    Message {
        id: "inspector.conflict.count",
        source: "{n, plural, one {# conflict} other {# conflicts}}",
    },
    Message {
        id: "inspector.conflict.loading",
        source: "Reading conflicts…",
    },
    Message {
        id: "inspector.conflict.no_markers",
        source: "No conflict markers",
    },
    Message {
        id: "inspector.conflict.no_markers_detail",
        source: "The file has no conflict markers left. Press Stage file above to mark it resolved.",
    },
    Message {
        id: "inspector.conflict.ours",
        source: "Ours · {label}",
    },
    Message {
        id: "inspector.conflict.resolved",
        source: "Resolved",
    },
    Message {
        id: "inspector.conflict.resolved_detail",
        source: "The resolved file was staged. Go back to Source Control.",
    },
    Message {
        id: "inspector.conflict.resolved_title",
        source: "All conflicts resolved",
    },
    Message {
        id: "inspector.conflict.stage_file",
        source: "Stage file",
    },
    Message {
        id: "inspector.conflict.theirs",
        source: "Theirs · {label}",
    },
    Message {
        id: "inspector.conflict.title",
        source: "Conflict · {ours} ↔ {theirs}",
    },
    Message {
        id: "inspector.debug.add_watch",
        source: "Add a watch expression",
    },
    Message {
        id: "inspector.debug.breakpoints_empty",
        source: "No breakpoints: F9 on a line, or /debug break <line> if <expr>",
    },
    Message {
        id: "inspector.debug.caption",
        source: "Breakpoints: {count} · {adapter} · {phase}",
    },
    Message {
        id: "inspector.debug.console_input",
        source: "Debug console input",
    },
    Message {
        id: "inspector.debug.console_placeholder",
        source: "Evaluate, or /watch /break /run",
    },
    Message {
        id: "inspector.debug.continue",
        source: "Continue",
    },
    Message {
        id: "inspector.debug.ended",
        source: " (ended)",
    },
    Message {
        id: "inspector.debug.expand_var",
        source: "Expand {name}",
    },
    Message {
        id: "inspector.debug.frame",
        source: "{name} at {path}:{line}",
    },
    Message {
        id: "inspector.debug.hide_panel",
        source: "Hide the Debug panel",
    },
    Message {
        id: "inspector.debug.hint",
        source: "F5 continue · F10 over · F11 in · {shift}F11 out · {shift}F5 stop · /debug eval <expr>",
    },
    Message {
        id: "inspector.debug.loading_variables",
        source: "Loading variables",
    },
    Message {
        id: "inspector.debug.no_session",
        source: "No session",
    },
    Message {
        id: "inspector.debug.not_available",
        source: "not available",
    },
    Message {
        id: "inspector.debug.open_breakpoint",
        source: "Open breakpoint {label}",
    },
    Message {
        id: "inspector.debug.panel",
        source: "Debug",
    },
    Message {
        id: "inspector.debug.pause",
        source: "Pause",
    },
    Message {
        id: "inspector.debug.paused",
        source: " (paused)",
    },
    Message {
        id: "inspector.debug.phase.paused",
        source: "paused",
    },
    Message {
        id: "inspector.debug.phase.running",
        source: "running",
    },
    Message {
        id: "inspector.debug.phase.starting",
        source: "starting",
    },
    Message {
        id: "inspector.debug.phase.stopped",
        source: "stopped",
    },
    Message {
        id: "inspector.debug.remove_breakpoint",
        source: "Remove breakpoint {label}",
    },
    Message {
        id: "inspector.debug.restart",
        source: "Restart the session",
    },
    Message {
        id: "inspector.debug.scroll_down",
        source: "Scroll the list down",
    },
    Message {
        id: "inspector.debug.scroll_up",
        source: "Scroll the list up",
    },
    Message {
        id: "inspector.debug.select_frame",
        source: "Select frame {label}",
    },
    Message {
        id: "inspector.debug.select_thread",
        source: "Select thread {name}",
    },
    Message {
        id: "inspector.debug.show_section",
        source: "Show {label}",
    },
    Message {
        id: "inspector.debug.stack_paused",
        source: "The stack shows while the program is paused",
    },
    Message {
        id: "inspector.debug.step_in",
        source: "Step into",
    },
    Message {
        id: "inspector.debug.step_out",
        source: "Step out",
    },
    Message {
        id: "inspector.debug.step_over",
        source: "Step over",
    },
    Message {
        id: "inspector.debug.stop",
        source: "Stop debugging",
    },
    Message {
        id: "inspector.debug.stop_watching",
        source: "Stop watching {expr}",
    },
    Message {
        id: "inspector.debug.switch_session",
        source: "Switch to debug session {label}",
    },
    Message {
        id: "inspector.debug.thread_name",
        source: "thread",
    },
    Message {
        id: "inspector.debug.threads_paused",
        source: "Threads show while the program is paused",
    },
    Message {
        id: "inspector.debug.var_line",
        source: "{disclosure} {name} = {value}",
    },
    Message {
        id: "inspector.debug.vars_paused",
        source: "Variables show while the program is paused",
    },
    Message {
        id: "inspector.debug.watch_line",
        source: "{expr} = {value}",
    },
    Message {
        id: "inspector.debug.watches_empty",
        source: "No watch expressions: + adds one",
    },
    Message {
        id: "inspector.diff.add_note",
        source: "Add note",
    },
    Message {
        id: "inspector.diff.add_review_note",
        source: "Add review note",
    },
    Message {
        id: "inspector.diff.back",
        source: "Back to Source Control",
    },
    Message {
        id: "inspector.diff.binary",
        source: "Binary file",
    },
    Message {
        id: "inspector.diff.binary_detail",
        source: "git reports the file as binary: there are no lines to show.",
    },
    Message {
        id: "inspector.diff.cancel",
        source: "Cancel",
    },
    Message {
        id: "inspector.diff.change_count",
        source: "{n, plural, one {# change} other {# changes}}",
    },
    Message {
        id: "inspector.diff.could_not_read",
        source: "Could not read the diff",
    },
    Message {
        id: "inspector.diff.delete_note",
        source: "Delete note",
    },
    Message {
        id: "inspector.diff.discard",
        source: "Discard",
    },
    Message {
        id: "inspector.diff.draft_new",
        source: "Add note for the AI · line {n}",
    },
    Message {
        id: "inspector.diff.draft_old",
        source: "Add note for the AI · removed line {n}",
    },
    Message {
        id: "inspector.diff.draft_range_new",
        source: "Add note for the AI · lines {a}–{b}",
    },
    Message {
        id: "inspector.diff.draft_range_old",
        source: "Add note for the AI · removed lines {a}–{b}",
    },
    Message {
        id: "inspector.diff.edit_note",
        source: "Edit note",
    },
    Message {
        id: "inspector.diff.file_action",
        source: "{action} file",
    },
    Message {
        id: "inspector.diff.fold",
        source: "⋯ {n, plural, one {# unchanged line} other {# unchanged lines}}",
    },
    Message {
        id: "inspector.diff.full_file_off",
        source: "Show the whole file with unchanged lines folded",
    },
    Message {
        id: "inspector.diff.full_file_on",
        source: "Show only changed hunks",
    },
    Message {
        id: "inspector.diff.image_added",
        source: "New image",
    },
    Message {
        id: "inspector.diff.image_after",
        source: "After",
    },
    Message {
        id: "inspector.diff.image_before",
        source: "Before",
    },
    Message {
        id: "inspector.diff.image_deleted",
        source: "Deleted image",
    },
    Message {
        id: "inspector.diff.image_less_after",
        source: "Show less of the new image",
    },
    Message {
        id: "inspector.diff.image_modified",
        source: "Changed image",
    },
    Message {
        id: "inspector.diff.image_more_after",
        source: "Show more of the new image",
    },
    Message {
        id: "inspector.diff.image_onion",
        source: "Onion",
    },
    Message {
        id: "inspector.diff.image_opacity",
        source: "{percent}% after",
    },
    Message {
        id: "inspector.diff.image_panel",
        source: "Image comparison",
    },
    Message {
        id: "inspector.diff.image_resized",
        source: "Resized image",
    },
    Message {
        id: "inspector.diff.image_side_by_side",
        source: "Side by side",
    },
    Message {
        id: "inspector.diff.image_split",
        source: "Split at {percent}%",
    },
    Message {
        id: "inspector.diff.image_swipe",
        source: "Swipe",
    },
    Message {
        id: "inspector.diff.image_swipe_left",
        source: "Move the split left",
    },
    Message {
        id: "inspector.diff.image_swipe_right",
        source: "Move the split right",
    },
    Message {
        id: "inspector.diff.loading",
        source: "Loading diff…",
    },
    Message {
        id: "inspector.diff.next_change",
        source: "Next change (F7)",
    },
    Message {
        id: "inspector.diff.no_changes",
        source: "No changes",
    },
    Message {
        id: "inspector.diff.no_changes_to_show",
        source: "No changes to show",
    },
    Message {
        id: "inspector.diff.no_differences",
        source: "This file has no differences in this view.",
    },
    Message {
        id: "inspector.diff.note_new",
        source: "Note · line {n}",
    },
    Message {
        id: "inspector.diff.note_old",
        source: "Note · removed line {n}",
    },
    Message {
        id: "inspector.diff.note_placeholder",
        source: "Write a note",
    },
    Message {
        id: "inspector.diff.note_range_new",
        source: "Note · lines {a}–{b}",
    },
    Message {
        id: "inspector.diff.note_range_old",
        source: "Note · removed lines {a}–{b}",
    },
    Message {
        id: "inspector.diff.note_review",
        source: "Review note",
    },
    Message {
        id: "inspector.diff.note_sent",
        source: " · Sent",
    },
    Message {
        id: "inspector.diff.prev_change",
        source: "Previous change (Shift+F7)",
    },
    Message {
        id: "inspector.diff.row_added",
        source: "Added: {text}",
    },
    Message {
        id: "inspector.diff.row_blank",
        source: "Diff line",
    },
    Message {
        id: "inspector.diff.row_context",
        source: "Unchanged: {text}",
    },
    Message {
        id: "inspector.diff.row_meta",
        source: "Diff note",
    },
    Message {
        id: "inspector.diff.row_removed",
        source: "Removed: {text}",
    },
    Message {
        id: "inspector.diff.save_note",
        source: "Save",
    },
    Message {
        id: "inspector.diff.stage",
        source: "Stage",
    },
    Message {
        id: "inspector.diff.switch_inline",
        source: "Switch to inline diff",
    },
    Message {
        id: "inspector.diff.switch_split",
        source: "Switch to side-by-side diff",
    },
    Message {
        id: "inspector.diff.truncated",
        source: "Diff cut at 8 MB · hunk actions are off",
    },
    Message {
        id: "inspector.diff.unstage",
        source: "Unstage",
    },
    Message {
        id: "inspector.diff.wrap_long",
        source: "Wrap long lines",
    },
    Message {
        id: "inspector.diff.wrap_stop",
        source: "Stop wrapping long lines",
    },
    Message {
        id: "inspector.editor.all",
        source: "All",
    },
    Message {
        id: "inspector.editor.change_segment",
        source: "Change {label}",
    },
    Message {
        id: "inspector.editor.close",
        source: "Close",
    },
    Message {
        id: "inspector.editor.completions",
        source: "Completions",
    },
    Message {
        id: "inspector.editor.editor_status",
        source: "Editor status",
    },
    Message {
        id: "inspector.editor.find",
        source: "Find",
    },
    Message {
        id: "inspector.editor.find_and_replace",
        source: "Find and replace",
    },
    Message {
        id: "inspector.editor.find_in_file",
        source: "Find in file",
    },
    Message {
        id: "inspector.editor.fold_placeholder",
        source: "+-- {lines} lines: {first_line}",
    },
    Message {
        id: "inspector.editor.footer",
        source: "Ln {line}, Col {col} · {eol} · {encoding} · {indent}",
    },
    Message {
        id: "inspector.editor.go_to_line",
        source: "Go to line",
    },
    Message {
        id: "inspector.editor.go_to_problem",
        source: "Go to problem {n}",
    },
    Message {
        id: "inspector.editor.hover",
        source: "Hover",
    },
    Message {
        id: "inspector.editor.indexing",
        source: "{server}: indexing…",
    },
    Message {
        id: "inspector.editor.invalid",
        source: "invalid",
    },
    Message {
        id: "inspector.editor.line_col",
        source: "Ln {line}, Col {col}",
    },
    Message {
        id: "inspector.editor.match_case",
        source: "Match case",
    },
    Message {
        id: "inspector.editor.match_count",
        source: "{current} of {total}{plus}",
    },
    Message {
        id: "inspector.editor.new_name",
        source: "new name",
    },
    Message {
        id: "inspector.editor.next_match",
        source: "Next match",
    },
    Message {
        id: "inspector.editor.no_language_server",
        source: "no language server",
    },
    Message {
        id: "inspector.editor.no_match",
        source: "no match",
    },
    Message {
        id: "inspector.editor.no_problems",
        source: "No problems in this file",
    },
    Message {
        id: "inspector.editor.picker_encoding",
        source: "Encoding",
    },
    Message {
        id: "inspector.editor.picker_eol",
        source: "Line ending",
    },
    Message {
        id: "inspector.editor.picker_indent",
        source: "Indentation",
    },
    Message {
        id: "inspector.editor.picker_option",
        source: "{title}: {label}",
    },
    Message {
        id: "inspector.editor.placeholder_goto",
        source: "line or line:column",
    },
    Message {
        id: "inspector.editor.prev_match",
        source: "Previous match",
    },
    Message {
        id: "inspector.editor.problems",
        source: "Problems",
    },
    Message {
        id: "inspector.editor.problems_count",
        source: "Problems · {n}",
    },
    Message {
        id: "inspector.editor.regular_expression",
        source: "Regular expression",
    },
    Message {
        id: "inspector.editor.rename_symbol",
        source: "Rename symbol",
    },
    Message {
        id: "inspector.editor.rename_to",
        source: "Rename to",
    },
    Message {
        id: "inspector.editor.replace",
        source: "Replace",
    },
    Message {
        id: "inspector.editor.replace_all",
        source: "Replace all",
    },
    Message {
        id: "inspector.editor.segment_status",
        source: "{label} status",
    },
    Message {
        id: "inspector.editor.select_all_matches",
        source: "Select all matches as cursors",
    },
    Message {
        id: "inspector.editor.toggle_problems",
        source: "Toggle problems list",
    },
    Message {
        id: "inspector.editor.whole_word",
        source: "Whole word",
    },
    Message {
        id: "inspector.files.close_inspector",
        source: "Close inspector",
    },
    Message {
        id: "inspector.files.collapse_all",
        source: "Collapse All",
    },
    Message {
        id: "inspector.files.filter",
        source: "Filter files",
    },
    Message {
        id: "inspector.files.load_more",
        source: "Load more…",
    },
    Message {
        id: "inspector.files.loading",
        source: "Loading workspace…",
    },
    Message {
        id: "inspector.files.more_actions",
        source: "More Explorer Actions",
    },
    Message {
        id: "inspector.files.new_file",
        source: "New file",
    },
    Message {
        id: "inspector.files.new_file_name",
        source: "New file name",
    },
    Message {
        id: "inspector.files.new_folder",
        source: "New folder",
    },
    Message {
        id: "inspector.files.no_files",
        source: "No files in this workspace",
    },
    Message {
        id: "inspector.files.no_matching",
        source: "No matching files",
    },
    Message {
        id: "inspector.files.refresh",
        source: "Refresh Explorer",
    },
    Message {
        id: "inspector.lsp.nothing",
        source: "Nothing to show",
    },
    Message {
        id: "inspector.lsp.signature_help",
        source: "Signature help",
    },
    Message {
        id: "inspector.lsp.type_to_filter",
        source: "Type to filter",
    },
    Message {
        id: "inspector.media.artist",
        source: "Artist",
    },
    Message {
        id: "inspector.media.audio",
        source: "Audio",
    },
    Message {
        id: "inspector.media.audio_file",
        source: "Audio file",
    },
    Message {
        id: "inspector.media.card_label",
        source: "Media file {name}",
    },
    Message {
        id: "inspector.media.duration",
        source: "Duration",
    },
    Message {
        id: "inspector.media.format",
        source: "Format",
    },
    Message {
        id: "inspector.media.play",
        source: "Play",
    },
    Message {
        id: "inspector.media.play_label",
        source: "Play in the default player",
    },
    Message {
        id: "inspector.media.reading",
        source: "Reading file header…",
    },
    Message {
        id: "inspector.media.resolution",
        source: "Resolution",
    },
    Message {
        id: "inspector.media.size",
        source: "Size",
    },
    Message {
        id: "inspector.media.title",
        source: "Title",
    },
    Message {
        id: "inspector.media.unreadable",
        source: "The container header is not recognised; the default player may still open it.",
    },
    Message {
        id: "inspector.media.video_file",
        source: "Video file",
    },
    Message {
        id: "inspector.notes.empty",
        source: "No notes yet",
    },
    Message {
        id: "inspector.notes.hint",
        source: "New notes are saved in .lumen/notes",
    },
    Message {
        id: "inspector.notes.new",
        source: "New note",
    },
    Message {
        id: "inspector.notes.split_off",
        source: "Split off",
    },
    Message {
        id: "inspector.notes.split_off_aria",
        source: "Turn off live preview split",
    },
    Message {
        id: "inspector.notes.split_on",
        source: "Split on",
    },
    Message {
        id: "inspector.notes.split_on_aria",
        source: "Turn on live preview split",
    },
    Message {
        id: "inspector.pdf.encrypted",
        source: "encrypted",
    },
    Message {
        id: "inspector.pdf.fit_page",
        source: "Fit page",
    },
    Message {
        id: "inspector.pdf.fit_width",
        source: "Fit width",
    },
    Message {
        id: "inspector.pdf.meta",
        source: "{pages} pages · {size}",
    },
    Message {
        id: "inspector.pdf.next",
        source: "Next page",
    },
    Message {
        id: "inspector.pdf.no_renderer",
        source: "No PDF renderer is installed. Install poppler (pdftoppm) or MuPDF (mutool) to preview pages here.",
    },
    Message {
        id: "inspector.pdf.open_external",
        source: "Open in default viewer",
    },
    Message {
        id: "inspector.pdf.page_label",
        source: "Page {page}",
    },
    Message {
        id: "inspector.pdf.page_of",
        source: "{page} / {pages}",
    },
    Message {
        id: "inspector.pdf.pages",
        source: "{pages} pages",
    },
    Message {
        id: "inspector.pdf.previous",
        source: "Previous page",
    },
    Message {
        id: "inspector.pdf.reading",
        source: "Reading document…",
    },
    Message {
        id: "inspector.pdf.render_failed",
        source: "Cannot render this page: {error}",
    },
    Message {
        id: "inspector.pdf.rendering",
        source: "Rendering page {page}…",
    },
    Message {
        id: "inspector.pdf.thumbnails",
        source: "Thumbnails",
    },
    Message {
        id: "inspector.pdf.viewer",
        source: "PDF viewer",
    },
    Message {
        id: "inspector.pdf.zoom_in",
        source: "Zoom in",
    },
    Message {
        id: "inspector.pdf.zoom_out",
        source: "Zoom out",
    },
    Message {
        id: "inspector.search.cancel",
        source: "Cancel",
    },
    Message {
        id: "inspector.search.cancel_search",
        source: "Cancel search",
    },
    Message {
        id: "inspector.search.cancelled",
        source: "Search cancelled",
    },
    Message {
        id: "inspector.search.clear",
        source: "Clear",
    },
    Message {
        id: "inspector.search.clear_search",
        source: "Clear search",
    },
    Message {
        id: "inspector.search.failed",
        source: "Search failed · {error}",
    },
    Message {
        id: "inspector.search.idle",
        source: "Type to search the workspace",
    },
    Message {
        id: "inspector.search.match_case",
        source: "Match case",
    },
    Message {
        id: "inspector.search.match_whole_word",
        source: "Match whole word",
    },
    Message {
        id: "inspector.search.no_matches",
        source: "No matches",
    },
    Message {
        id: "inspector.search.preview",
        source: "Preview",
    },
    Message {
        id: "inspector.search.preview_arrow",
        source: "→ {preview}",
    },
    Message {
        id: "inspector.search.preview_replacements",
        source: "Preview replacements",
    },
    Message {
        id: "inspector.search.replace",
        source: "Replace",
    },
    Message {
        id: "inspector.search.replace_all",
        source: "Replace all",
    },
    Message {
        id: "inspector.search.replace_all_matches",
        source: "Replace all matches",
    },
    Message {
        id: "inspector.search.replace_in_file",
        source: "Replace in file",
    },
    Message {
        id: "inspector.search.replace_match",
        source: "Replace match",
    },
    Message {
        id: "inspector.search.searching",
        source: "Searching…",
    },
    Message {
        id: "inspector.search.toggle_replace",
        source: "Toggle replace",
    },
    Message {
        id: "inspector.search.undo",
        source: "Undo",
    },
    Message {
        id: "inspector.search.undo_replacements",
        source: "Undo replacements",
    },
    Message {
        id: "inspector.search.use_regex",
        source: "Use regular expression",
    },
    Message {
        id: "inspector.table.add_column",
        source: "+ Column",
    },
    Message {
        id: "inspector.table.add_row",
        source: "+ Row",
    },
    Message {
        id: "inspector.table.dimensions_unknown",
        source: "dimensions unknown",
    },
    Message {
        id: "inspector.table.edit_cell",
        source: "Edit cell",
    },
    Message {
        id: "inspector.table.extra_cols",
        source: " · {visible} of {total} columns",
    },
    Message {
        id: "inspector.table.failed",
        source: "Table view failed: {error}",
    },
    Message {
        id: "inspector.table.image_meta",
        source: "{format} image metadata",
    },
    Message {
        id: "inspector.table.image_title",
        source: "{format} image",
    },
    Message {
        id: "inspector.table.no_decoder",
        source: "Pixels are not decoded in this build (no image decoder is bundled for this format). Metadata is read from the file header.",
    },
    Message {
        id: "inspector.table.remove_column",
        source: "− Column",
    },
    Message {
        id: "inspector.table.remove_row",
        source: "− Row",
    },
    Message {
        id: "inspector.table.summary",
        source: "{cols, plural, one {# column} other {# columns}} · {rows, plural, one {# row} other {# rows}}{extra}{truncated}",
    },
    Message {
        id: "inspector.table.title",
        source: "Table view",
    },
    Message {
        id: "inspector.table.truncated",
        source: " · truncated",
    },
    Message {
        id: "inspector.table.truncated_hint",
        source: "Showing the first {n} rows · toggle Raw for the whole file",
    },
    Message {
        id: "inspector.tabs.breadcrumbs",
        source: "Breadcrumbs",
    },
    Message {
        id: "inspector.tabs.close_tab",
        source: "Close {title}",
    },
    Message {
        id: "inspector.tabs.empty_file",
        source: "Empty file",
    },
    Message {
        id: "inspector.tabs.focus_pane",
        source: "Focus {title} pane",
    },
    Message {
        id: "inspector.tabs.go_to_symbol",
        source: "Go to symbol",
    },
    Message {
        id: "inspector.tabs.go_to_symbol_header",
        source: "Go to symbol · {query}{count}",
    },
    Message {
        id: "inspector.tabs.line",
        source: "Line {n}",
    },
    Message {
        id: "inspector.tabs.open_buffers",
        source: "Open buffers",
    },
    Message {
        id: "inspector.tabs.pinned",
        source: "pinned",
    },
    Message {
        id: "inspector.tabs.scroll_sync_off",
        source: "Scroll sync off",
    },
    Message {
        id: "inspector.tabs.scroll_sync_on",
        source: "Scroll sync on",
    },
    Message {
        id: "inspector.tabs.show_tab",
        source: "Show {title}",
    },
    Message {
        id: "inspector.tabs.symbol_row_aria",
        source: "{label} · {detail}",
    },
    Message {
        id: "inspector.tabs.sync",
        source: "Sync",
    },
    Message {
        id: "inspector.tabs.to_symbol",
        source: "Go to {label}",
    },
    Message {
        id: "inspector.tabs.turn_scroll_sync_off",
        source: "Turn scroll sync off",
    },
    Message {
        id: "inspector.tabs.turn_scroll_sync_on",
        source: "Turn scroll sync on",
    },
    Message {
        id: "inspector.tabs.type_to_filter",
        source: "type to filter",
    },
    Message {
        id: "inspector.tabs.unsaved",
        source: " (unsaved)",
    },
    Message {
        id: "inspector.viewer.action.back",
        source: "Go back",
    },
    Message {
        id: "inspector.viewer.action.close",
        source: "Close the buffer",
    },
    Message {
        id: "inspector.viewer.action.leave",
        source: "Leave edit mode",
    },
    Message {
        id: "inspector.viewer.action.open_path",
        source: "Open {path}",
    },
    Message {
        id: "inspector.viewer.back",
        source: "Back",
    },
    Message {
        id: "inspector.viewer.back_to_files",
        source: "Back to files",
    },
    Message {
        id: "inspector.viewer.binary_hex",
        source: " · binary hex",
    },
    Message {
        id: "inspector.viewer.cancel",
        source: "Cancel",
    },
    Message {
        id: "inspector.viewer.changed_on_disk",
        source: "{file} changed on disk since you opened it.",
    },
    Message {
        id: "inspector.viewer.code",
        source: "Code",
    },
    Message {
        id: "inspector.viewer.compare",
        source: "Compare",
    },
    Message {
        id: "inspector.viewer.conflict_message",
        source: "This file changed on disk while you have unsaved edits. Overwrite replaces the newer disk content.",
    },
    Message {
        id: "inspector.viewer.copy",
        source: "Copy",
    },
    Message {
        id: "inspector.viewer.copy_file",
        source: "Copy file",
    },
    Message {
        id: "inspector.viewer.diag",
        source: " · {n} diag",
    },
    Message {
        id: "inspector.viewer.discard",
        source: "Discard",
    },
    Message {
        id: "inspector.viewer.edit",
        source: "Edit",
    },
    Message {
        id: "inspector.viewer.edit_file",
        source: "Edit file",
    },
    Message {
        id: "inspector.viewer.editing",
        source: "Editing · {note}",
    },
    Message {
        id: "inspector.viewer.empty_file",
        source: "Empty file",
    },
    Message {
        id: "inspector.viewer.enclosing",
        source: "Enclosing {kind} {name}",
    },
    Message {
        id: "inspector.viewer.file_saved",
        source: "File saved",
    },
    Message {
        id: "inspector.viewer.find_in_file",
        source: "Find in file",
    },
    Message {
        id: "inspector.viewer.fold_line",
        source: "Fold line {n}",
    },
    Message {
        id: "inspector.viewer.hits",
        source: " hits",
    },
    Message {
        id: "inspector.viewer.image_actual",
        source: "1:1",
    },
    Message {
        id: "inspector.viewer.image_checker",
        source: "Checker",
    },
    Message {
        id: "inspector.viewer.image_copy",
        source: "Copy",
    },
    Message {
        id: "inspector.viewer.image_fit",
        source: "Fit",
    },
    Message {
        id: "inspector.viewer.image_fit_meta",
        source: " · Fit {percent}% · {size}",
    },
    Message {
        id: "inspector.viewer.image_next",
        source: "Next",
    },
    Message {
        id: "inspector.viewer.image_pause",
        source: "Pause",
    },
    Message {
        id: "inspector.viewer.image_play",
        source: "Play",
    },
    Message {
        id: "inspector.viewer.image_prev",
        source: "Prev",
    },
    Message {
        id: "inspector.viewer.image_preview",
        source: "Image preview",
    },
    Message {
        id: "inspector.viewer.image_rotate",
        source: "Rotate",
    },
    Message {
        id: "inspector.viewer.image_zoom_in",
        source: "Zoom in",
    },
    Message {
        id: "inspector.viewer.image_zoom_meta",
        source: " · {percent}% · {size}",
    },
    Message {
        id: "inspector.viewer.image_zoom_out",
        source: "Zoom out",
    },
    Message {
        id: "inspector.viewer.keep_editing",
        source: "Keep editing",
    },
    Message {
        id: "inspector.viewer.keep_my_edits",
        source: "Keep My Edits",
    },
    Message {
        id: "inspector.viewer.line_n",
        source: "line {n}",
    },
    Message {
        id: "inspector.viewer.meta_lines",
        source: "{n, plural, one {# line} other {# lines}} · {size}",
    },
    Message {
        id: "inspector.viewer.minimap",
        source: "Minimap",
    },
    Message {
        id: "inspector.viewer.minimap_jump",
        source: "Scroll to {percent}% of the file",
    },
    Message {
        id: "inspector.viewer.overwrite",
        source: "Overwrite",
    },
    Message {
        id: "inspector.viewer.preview",
        source: "Preview",
    },
    Message {
        id: "inspector.viewer.preview_markdown",
        source: "Preview Markdown",
    },
    Message {
        id: "inspector.viewer.preview_truncated_hex",
        source: "Preview truncated: hex of the first bytes of {size}.",
    },
    Message {
        id: "inspector.viewer.preview_truncated_lines",
        source: "Preview truncated: first {lines} lines of {size}.",
    },
    Message {
        id: "inspector.viewer.raw",
        source: "Raw",
    },
    Message {
        id: "inspector.viewer.read_only_binary",
        source: "Read-only · binary",
    },
    Message {
        id: "inspector.viewer.read_only_generated",
        source: "Read-only · generated",
    },
    Message {
        id: "inspector.viewer.read_only_large",
        source: "Read-only · large file",
    },
    Message {
        id: "inspector.viewer.reload",
        source: "Reload",
    },
    Message {
        id: "inspector.viewer.reload_file",
        source: "Reload file",
    },
    Message {
        id: "inspector.viewer.reload_from_disk",
        source: "Reload from Disk",
    },
    Message {
        id: "inspector.viewer.restore",
        source: "Restore",
    },
    Message {
        id: "inspector.viewer.restore_width",
        source: "Restore inspector width",
    },
    Message {
        id: "inspector.viewer.save",
        source: "Save",
    },
    Message {
        id: "inspector.viewer.save_file",
        source: "Save file",
    },
    Message {
        id: "inspector.viewer.saved",
        source: "Saved",
    },
    Message {
        id: "inspector.viewer.search_line",
        source: " · /{query}/ {n}{hits}",
    },
    Message {
        id: "inspector.viewer.select_line",
        source: "Select line {n}",
    },
    Message {
        id: "inspector.viewer.show_as_table",
        source: "Show as table",
    },
    Message {
        id: "inspector.viewer.show_raw",
        source: "Show raw text",
    },
    Message {
        id: "inspector.viewer.show_source",
        source: "Show source",
    },
    Message {
        id: "inspector.viewer.source",
        source: "Source",
    },
    Message {
        id: "inspector.viewer.split_preview",
        source: "Split preview",
    },
    Message {
        id: "inspector.viewer.svg_dimensions",
        source: "{width} × {height} · SVG",
    },
    Message {
        id: "inspector.viewer.table",
        source: "Table",
    },
    Message {
        id: "inspector.viewer.toggle_breakpoint",
        source: "Toggle breakpoint on line {n}",
    },
    Message {
        id: "inspector.viewer.truncated",
        source: " · truncated",
    },
    Message {
        id: "inspector.viewer.unfold_lines",
        source: "Unfold {n} lines",
    },
    Message {
        id: "inspector.viewer.unsaved_changes",
        source: "Unsaved changes",
    },
    Message {
        id: "inspector.viewer.unsaved_changes_in",
        source: "Unsaved changes in {file}. Save before you {action}?",
    },
    Message {
        id: "inspector.viewer.widen",
        source: "Widen",
    },
    Message {
        id: "inspector.viewer.widen_inspector",
        source: "Widen inspector",
    },
    Message {
        id: "newws.add_repo",
        source: "Add a project",
    },
    Message {
        id: "newws.advanced",
        source: "Advanced",
    },
    Message {
        id: "newws.agent",
        source: "Agent",
    },
    Message {
        id: "newws.agent_blank",
        source: "Blank Terminal",
    },
    Message {
        id: "newws.agent_settings",
        source: "Agent settings",
    },
    Message {
        id: "newws.agent_start",
        source: "Start an agent",
    },
    Message {
        id: "newws.base",
        source: "Base branch",
    },
    Message {
        id: "newws.base_choose",
        source: "Base branch · ↑↓ to choose from {count}",
    },
    Message {
        id: "newws.base_choose_short",
        source: "Base branch · ↑↓ {count}",
    },
    Message {
        id: "newws.base_count",
        source: "↑↓ {count}",
    },
    Message {
        id: "newws.base_default",
        source: "Project default",
    },
    Message {
        id: "newws.branch",
        source: "Branch",
    },
    Message {
        id: "newws.branch_auto",
        source: "Auto",
    },
    Message {
        id: "newws.cancel_setup",
        source: "Cancel setup",
    },
    Message {
        id: "newws.cancelling",
        source: "Cancelling…",
    },
    Message {
        id: "newws.create",
        source: "Create",
    },
    Message {
        id: "newws.create_from",
        source: "Create From",
    },
    Message {
        id: "newws.create_more",
        source: "Create more",
    },
    Message {
        id: "newws.creating",
        source: "Creating…",
    },
    Message {
        id: "newws.creating_title",
        source: "Creating workspace",
    },
    Message {
        id: "newws.description",
        source: "Create a git worktree with its own branch.",
    },
    Message {
        id: "newws.fetch",
        source: "Fetch",
    },
    Message {
        id: "newws.link_label",
        source: "Issue or PR",
    },
    Message {
        id: "newws.link_placeholder",
        source: "#42 or issue/PR URL",
    },
    Message {
        id: "newws.looking_up",
        source: "Looking up on the forge…",
    },
    Message {
        id: "newws.more",
        source: "More options",
    },
    Message {
        id: "newws.name",
        source: "Name",
    },
    Message {
        id: "newws.name_placeholder",
        source: "feature-name",
    },
    Message {
        id: "newws.optional",
        source: "[Optional]",
    },
    Message {
        id: "newws.preview_branch",
        source: "Branch {branch} · {destination}",
    },
    Message {
        id: "newws.preview_prompt",
        source: "Enter a name to see where the worktree goes",
    },
    Message {
        id: "newws.prompt",
        source: "Prompt (optional)",
    },
    Message {
        id: "newws.prompt_placeholder",
        source: "What should the agent work on?",
    },
    Message {
        id: "newws.prompt_short",
        source: "Prompt",
    },
    Message {
        id: "newws.queue_empty",
        source: "Runs after creation, in order · no prompts queued",
    },
    Message {
        id: "newws.queue_label",
        source: "Prompt queue",
    },
    Message {
        id: "newws.queue_placeholder",
        source: "Type a prompt, press Enter to queue it",
    },
    Message {
        id: "newws.queue_summary",
        source: "{n} queued · {list}",
    },
    Message {
        id: "newws.queued_count",
        source: "{n} queued",
    },
    Message {
        id: "newws.repositories",
        source: "‹ › {count} repositories",
    },
    Message {
        id: "newws.repository",
        source: "Project",
    },
    Message {
        id: "newws.run_local",
        source: "This computer",
    },
    Message {
        id: "newws.run_on",
        source: "Run on",
    },
    Message {
        id: "newws.run_setup",
        source: "Run setup",
    },
    Message {
        id: "newws.setup_copy",
        source: "copy {files} listed from .worktreeinclude",
    },
    Message {
        id: "newws.setup_globs",
        source: "{n, plural, one {copy # include glob} other {copy # include globs}}",
    },
    Message {
        id: "newws.setup_hooks",
        source: "{hooks, plural, one {run # hook on on_worktree_created} other {run # hooks on on_worktree_created}}",
    },
    Message {
        id: "newws.setup_include",
        source: "copy {n} from .worktreeinclude",
    },
    Message {
        id: "newws.setup_none",
        source: "Nothing to set up: no .worktreeinclude entries or trusted hooks",
    },
    Message {
        id: "newws.setup_none_all",
        source: "Nothing to set up: no includes, hooks or repository setup script",
    },
    Message {
        id: "newws.setup_output",
        source: "Setup output",
    },
    Message {
        id: "newws.setup_script_trusted",
        source: "run repository setup script",
    },
    Message {
        id: "newws.setup_script_untrusted",
        source: "repository setup script (not trusted)",
    },
    Message {
        id: "newws.smart_placeholder",
        source: "Type a name, #1234, branch, GitHub, GitLab, or Jira URL",
    },
    Message {
        id: "newws.sparse",
        source: "Sparse checkout · {name}",
    },
    Message {
        id: "newws.sparse_choose",
        source: "Sparse checkout · {name} (‹ › to choose)",
    },
    Message {
        id: "newws.sparse_preset",
        source: "Sparse checkout preset",
    },
    Message {
        id: "newws.tab_branch",
        source: "Existing branch",
    },
    Message {
        id: "newws.tab_github",
        source: "GitHub issue or PR",
    },
    Message {
        id: "newws.tab_link",
        source: "Issue or PR",
    },
    Message {
        id: "newws.tab_name",
        source: "Name",
    },
    Message {
        id: "newws.tab_smart",
        source: "Name, link or branch",
    },
    Message {
        id: "newws.target_settings",
        source: "Run targets live in Remote settings",
    },
    Message {
        id: "newws.title",
        source: "New workspace",
    },
    Message {
        id: "newws.title_worktree",
        source: "Create worktree",
    },
    Message {
        id: "newws.waiting_output",
        source: "Waiting for output…",
    },
    Message {
        id: "onboarding.approval.ask.desc",
        source: "Approve each tool call",
    },
    Message {
        id: "onboarding.approval.ask.title",
        source: "Ask before tools run",
    },
    Message {
        id: "onboarding.approval.auto.desc",
        source: "The agent runs tools without asking",
    },
    Message {
        id: "onboarding.approval.auto.title",
        source: "Run tools automatically",
    },
    Message {
        id: "onboarding.approval.deny.desc",
        source: "The agent may only reply with text",
    },
    Message {
        id: "onboarding.approval.deny.title",
        source: "Block tool calls",
    },
    Message {
        id: "onboarding.approval.subtitle",
        source: "Choose how tool calls are handled. Change it later in Settings.",
    },
    Message {
        id: "onboarding.approval.title",
        source: "Choose approval mode",
    },
    Message {
        id: "onboarding.back",
        source: "Back",
    },
    Message {
        id: "onboarding.env_name",
        source: "{label}: {name}",
    },
    Message {
        id: "onboarding.finish",
        source: "Finish",
    },
    Message {
        id: "onboarding.folder.current",
        source: "{label}: {path}",
    },
    Message {
        id: "onboarding.folder.current_label",
        source: "Current folder",
    },
    Message {
        id: "onboarding.folder.path_label",
        source: "Folder path",
    },
    Message {
        id: "onboarding.folder.placeholder",
        source: "Path to a folder",
    },
    Message {
        id: "onboarding.folder.subtitle",
        source: "Pick the workspace folder. Notes save in its .lumen/notes folder.",
    },
    Message {
        id: "onboarding.folder.title",
        source: "Open a folder",
    },
    Message {
        id: "onboarding.next",
        source: "Next",
    },
    Message {
        id: "onboarding.open_folder",
        source: "Open folder",
    },
    Message {
        id: "onboarding.provider.env_hint",
        source: "Set OPENGATEWAY_API_KEY in your environment or ~/.omp/agent/.env",
    },
    Message {
        id: "onboarding.provider.environment",
        source: "Environment",
    },
    Message {
        id: "onboarding.provider.key_needed",
        source: "API key needed",
    },
    Message {
        id: "onboarding.provider.label",
        source: "Provider",
    },
    Message {
        id: "onboarding.provider.model",
        source: "Model",
    },
    Message {
        id: "onboarding.provider.open_settings",
        source: "Open provider settings",
    },
    Message {
        id: "onboarding.provider.ready",
        source: "Provider is ready",
    },
    Message {
        id: "onboarding.provider.subtitle",
        source: "Check that your model provider has what it needs before you start.",
    },
    Message {
        id: "onboarding.provider.title",
        source: "Connect a provider",
    },
    Message {
        id: "onboarding.skip",
        source: "Skip",
    },
    Message {
        id: "onboarding.step",
        source: "Step {current} of {total}",
    },
    Message {
        id: "onboarding.welcome.bullet_chat",
        source: "Chat with your coding agent in the center pane",
    },
    Message {
        id: "onboarding.welcome.bullet_edit",
        source: "Edit files and preview Markdown notes in the inspector",
    },
    Message {
        id: "onboarding.welcome.bullet_privacy",
        source: "Telemetry stays off; only the provider you choose is contacted",
    },
    Message {
        id: "onboarding.welcome.subtitle",
        source: "Chat with an agent, edit files, and keep notes beside your code.",
    },
    Message {
        id: "onboarding.welcome.title",
        source: "Welcome to Lumen",
    },
    Message {
        id: "orchestration.allow",
        source: "Allow",
    },
    Message {
        id: "orchestration.allowed_by_coordinator",
        source: "Allowed by a coordinator",
    },
    Message {
        id: "orchestration.allowed_by_user",
        source: "Allowed by you",
    },
    Message {
        id: "orchestration.attempts",
        source: "Attempts: {n}",
    },
    Message {
        id: "orchestration.configured_agent",
        source: "configured agent",
    },
    Message {
        id: "orchestration.denied_by_coordinator",
        source: "Denied by a coordinator",
    },
    Message {
        id: "orchestration.denied_by_user",
        source: "Denied by you",
    },
    Message {
        id: "orchestration.deny",
        source: "Deny",
    },
    Message {
        id: "orchestration.depends_on",
        source: "Depends on: {deps}",
    },
    Message {
        id: "orchestration.empty_hint",
        source: "Run `lumen orchestrate start --goal \"...\"` in a repository to decompose a goal and dispatch agents.",
    },
    Message {
        id: "orchestration.empty_title",
        source: "No orchestration runs yet",
    },
    Message {
        id: "orchestration.gate.review",
        source: "review",
    },
    Message {
        id: "orchestration.gate.tests",
        source: "tests",
    },
    Message {
        id: "orchestration.gate_review_line",
        source: "{task} is waiting on a review gate (lumen orchestrate gate --task {task} --approve)",
    },
    Message {
        id: "orchestration.gate_tests_line",
        source: "{task} is running its tests gate",
    },
    Message {
        id: "orchestration.gates_waiting",
        source: "Waiting on gates",
    },
    Message {
        id: "orchestration.messages",
        source: "Messages",
    },
    Message {
        id: "orchestration.no_dependencies",
        source: "No dependencies",
    },
    Message {
        id: "orchestration.no_tasks",
        source: "No tasks in this run",
    },
    Message {
        id: "orchestration.permissions",
        source: "Permission requests",
    },
    Message {
        id: "orchestration.recovered",
        source: "Recovered after restart: {tasks}",
    },
    Message {
        id: "orchestration.run.cancelled",
        source: "cancelled",
    },
    Message {
        id: "orchestration.run.completed",
        source: "completed",
    },
    Message {
        id: "orchestration.run.failed",
        source: "failed",
    },
    Message {
        id: "orchestration.run.running",
        source: "running",
    },
    Message {
        id: "orchestration.state.cancelled",
        source: "Cancelled",
    },
    Message {
        id: "orchestration.state.failed",
        source: "Failed",
    },
    Message {
        id: "orchestration.state.passed",
        source: "Passed",
    },
    Message {
        id: "orchestration.state.pending",
        source: "Pending",
    },
    Message {
        id: "orchestration.state.ready",
        source: "Ready",
    },
    Message {
        id: "orchestration.state.review",
        source: "Review",
    },
    Message {
        id: "orchestration.state.running",
        source: "Running",
    },
    Message {
        id: "orchestration.state.verifying",
        source: "Verifying",
    },
    Message {
        id: "orchestration.summary",
        source: "{run} · {state} · {passed}/{total} passed · {active} active · {failed} failed",
    },
    Message {
        id: "orchestration.task_graph",
        source: "Task graph",
    },
    Message {
        id: "orchestration.title",
        source: "Orchestration",
    },
    Message {
        id: "orchestration.unread",
        source: "unread",
    },
    Message {
        id: "overlay.action.cancel",
        source: "Cancel",
    },
    Message {
        id: "overlay.action.close",
        source: "Close",
    },
    Message {
        id: "overlay.action.delete",
        source: "Delete",
    },
    Message {
        id: "overlay.action.discard",
        source: "Discard changes",
    },
    Message {
        id: "overlay.action.remove",
        source: "Remove",
    },
    Message {
        id: "overlay.action.save",
        source: "Save",
    },
    Message {
        id: "overlay.agent_command.body",
        source: "Lumen runs this command in a terminal tab. You can read its output there and stop it with Ctrl+C. It is not run until you confirm.",
    },
    Message {
        id: "overlay.agent_command.dialog",
        source: "Run a command",
    },
    Message {
        id: "overlay.agent_command.run",
        source: "Run in terminal",
    },
    Message {
        id: "overlay.agent_command.title_install",
        source: "Install {name}?",
    },
    Message {
        id: "overlay.agent_command.title_update",
        source: "Update {name}?",
    },
    Message {
        id: "overlay.agent_command.via_shell",
        source: "It pipes or chains commands, so it runs through your login shell.",
    },
    Message {
        id: "overlay.agent_hooks.body",
        source: "Lumen writes a hook into each agent CLI's own config (Claude settings.json hooks, Codex config.toml notify, Gemini and other managed configs) and runs a loopback server on 127.0.0.1 with a per-launch token. The hook lives in Lumen's data directory, re-reads the endpoint file on every call, prints an empty JSON object so it never blocks the agent, and can be removed from Settings → Agents at any time. Original files are restored byte-for-byte on uninstall.",
    },
    Message {
        id: "overlay.agent_hooks.cancel",
        source: "Not now",
    },
    Message {
        id: "overlay.agent_hooks.confirm",
        source: "Install hooks",
    },
    Message {
        id: "overlay.agent_hooks.title",
        source: "Enable agent status hooks?",
    },
    Message {
        id: "overlay.confirm.close_pinned.body",
        source: "This tab is pinned. Are you sure you want to close it?",
    },
    Message {
        id: "overlay.confirm.close_pinned.title",
        source: "Close pinned tab?",
    },
    Message {
        id: "overlay.confirm.delete_session.body",
        source: "“{title}” and its transcript will be removed from this window. This cannot be undone.",
    },
    Message {
        id: "overlay.confirm.delete_session.title",
        source: "Delete session?",
    },
    Message {
        id: "overlay.confirm.delete_workspace.body",
        source: "Deletes this workspace from disk. Merged branches are deleted too.",
    },
    Message {
        id: "overlay.confirm.delete_workspace.title",
        source: "Delete {name}?",
    },
    Message {
        id: "overlay.confirm.delete_workspace.warning",
        source: "Changes could not be checked · Local-only files could not be fully checked",
    },
    Message {
        id: "overlay.confirm.discard.body",
        source: "{path} will reload from disk and your unsaved edits cannot be recovered.",
    },
    Message {
        id: "overlay.confirm.discard.title",
        source: "Discard unsaved changes?",
    },
    Message {
        id: "overlay.confirm.dont_ask",
        source: "Don't ask again",
    },
    Message {
        id: "overlay.confirm.rename_empty",
        source: "Enter a title.",
    },
    Message {
        id: "overlay.confirm.rename_label",
        source: "Title",
    },
    Message {
        id: "overlay.confirm.rename_placeholder",
        source: "Session title",
    },
    Message {
        id: "overlay.confirm.rename_session.body",
        source: "Choose a short title for this session.",
    },
    Message {
        id: "overlay.confirm.rename_session.title",
        source: "Rename session",
    },
    Message {
        id: "overlay.confirm.rename_workspace.body",
        source: "This display title is shown only in Lumen. The folder and branch keep their names.",
    },
    Message {
        id: "overlay.confirm.rename_workspace.title",
        source: "Rename workspace",
    },
    Message {
        id: "overlay.details.add_notes",
        source: "Add notes",
    },
    Message {
        id: "overlay.details.color",
        source: "Colour",
    },
    Message {
        id: "overlay.details.color_none",
        source: "None",
    },
    Message {
        id: "overlay.details.description",
        source: "Attach reviews and tasks, and keep notes for this workspace.",
    },
    Message {
        id: "overlay.details.display_name",
        source: "Display Name",
    },
    Message {
        id: "overlay.details.emoji",
        source: "Emoji",
    },
    Message {
        id: "overlay.details.emoji_button",
        source: "Choose emoji or colour",
    },
    Message {
        id: "overlay.details.footer",
        source: "Changes apply when you save",
    },
    Message {
        id: "overlay.details.links.add_item",
        source: "Add {label}",
    },
    Message {
        id: "overlay.details.links.add_reference",
        source: "Add reference",
    },
    Message {
        id: "overlay.details.links.clear",
        source: "Clear search",
    },
    Message {
        id: "overlay.details.links.count",
        source: "{count} linked",
    },
    Message {
        id: "overlay.details.links.duplicate",
        source: "This link is already attached.",
    },
    Message {
        id: "overlay.details.links.empty",
        source: "Keep every review and task for this workspace together.",
    },
    Message {
        id: "overlay.details.links.issue",
        source: "Issue #{number}",
    },
    Message {
        id: "overlay.details.links.mr",
        source: "MR !{number}",
    },
    Message {
        id: "overlay.details.links.no_match",
        source: "No matching references. Try a title, number, or URL.",
    },
    Message {
        id: "overlay.details.links.placeholder",
        source: "Search reviews and tasks, or paste a link",
    },
    Message {
        id: "overlay.details.links.pr",
        source: "PR #{number}",
    },
    Message {
        id: "overlay.details.links.reviews",
        source: "Reviews",
    },
    Message {
        id: "overlay.details.links.tab_github",
        source: "GitHub issues",
    },
    Message {
        id: "overlay.details.links.tab_smart",
        source: "Search everywhere",
    },
    Message {
        id: "overlay.details.links.tasks",
        source: "Issues & tasks",
    },
    Message {
        id: "overlay.details.links.title",
        source: "Linked work",
    },
    Message {
        id: "overlay.details.links.too_many",
        source: "A workspace keeps up to 40 links.",
    },
    Message {
        id: "overlay.details.links.tracker",
        source: "Tracker",
    },
    Message {
        id: "overlay.details.links.unlink",
        source: "Unlink from workspace",
    },
    Message {
        id: "overlay.details.links.unlink_item",
        source: "Unlink {label}",
    },
    Message {
        id: "overlay.details.name_helper",
        source: "Shown in the sidebar. The folder name stays the same.",
    },
    Message {
        id: "overlay.details.name_placeholder",
        source: "Custom display name...",
    },
    Message {
        id: "overlay.details.notes",
        source: "Notes",
    },
    Message {
        id: "overlay.details.notes_help",
        source: "Markdown supported. Enter or {shortcut} to save · Shift+Enter for a new line.",
    },
    Message {
        id: "overlay.details.notes_optional",
        source: "Optional · Markdown",
    },
    Message {
        id: "overlay.details.notes_placeholder",
        source: "Notes about this worktree...",
    },
    Message {
        id: "overlay.details.title",
        source: "Workspace details",
    },
    Message {
        id: "overlay.details.workspace",
        source: "Workspace",
    },
    Message {
        id: "overlay.discard.nothing_to_discard",
        source: "There are no unsaved changes to discard.",
    },
    Message {
        id: "overlay.export.characters",
        source: "{count} characters",
    },
    Message {
        id: "overlay.export.confirm",
        source: "Export Markdown",
    },
    Message {
        id: "overlay.export.messages",
        source: "{count} messages",
    },
    Message {
        id: "overlay.export.no_session",
        source: "There is no session to export.",
    },
    Message {
        id: "overlay.export.note",
        source: "Writes a Markdown transcript under Lumen’s exports folder. Your workspace stays untouched.",
    },
    Message {
        id: "overlay.export.share",
        source: "Share",
    },
    Message {
        id: "overlay.export.title",
        source: "Export session",
    },
    Message {
        id: "overlay.feature.back",
        source: "Back",
    },
    Message {
        id: "overlay.feature.close",
        source: "Close feature gallery",
    },
    Message {
        id: "overlay.feature.continue",
        source: "Continue",
    },
    Message {
        id: "overlay.feature.done",
        source: "Done",
    },
    Message {
        id: "overlay.feature.footer",
        source: "Reopen any time from Help > Explore Lumen.",
    },
    Message {
        id: "overlay.feature.preview.task1",
        source: "set up lumen.yaml",
    },
    Message {
        id: "overlay.feature.preview.task2",
        source: "fix login race condition",
    },
    Message {
        id: "overlay.feature.preview.task3",
        source: "speed up CI pipeline",
    },
    Message {
        id: "overlay.feature.rail",
        source: "Workflows",
    },
    Message {
        id: "overlay.feature.step",
        source: "{current} of {total}",
    },
    Message {
        id: "overlay.feature.title",
        source: "Get to know Lumen",
    },
    Message {
        id: "overlay.notify.backend",
        source: "{platform} · {backend}",
    },
    Message {
        id: "overlay.notify.blocked",
        source: "Desktop notifications are paused",
    },
    Message {
        id: "overlay.notify.disabled_now",
        source: "Notifications are now off.",
    },
    Message {
        id: "overlay.notify.enabled_now",
        source: "Notifications are now on.",
    },
    Message {
        id: "overlay.notify.off",
        source: "Notifications are off",
    },
    Message {
        id: "overlay.notify.off_body",
        source: "Turn notifications on to get desktop banners, inbox entries and completion toasts.",
    },
    Message {
        id: "overlay.notify.on",
        source: "Notifications are enabled",
    },
    Message {
        id: "overlay.notify.open_settings",
        source: "Open settings",
    },
    Message {
        id: "overlay.notify.send_test",
        source: "Send test",
    },
    Message {
        id: "overlay.notify.title",
        source: "Notifications",
    },
    Message {
        id: "overlay.notify.turn_off",
        source: "Turn off",
    },
    Message {
        id: "overlay.notify.turn_on",
        source: "Turn on",
    },
    Message {
        id: "overlay.notify.unsupported",
        source: "Desktop notifications are not available",
    },
    Message {
        id: "overlay.paste.body",
        source: "This paste has {chars} characters across {lines} lines. Insert it into the message or save it as a file first.",
    },
    Message {
        id: "overlay.paste.insert",
        source: "Insert text",
    },
    Message {
        id: "overlay.paste.note",
        source: "Saving writes the text to a file in Lumen’s data folder and inserts its path.",
    },
    Message {
        id: "overlay.paste.save",
        source: "Save to file",
    },
    Message {
        id: "overlay.paste.save_failed",
        source: "Could not save the paste: {err}",
    },
    Message {
        id: "overlay.paste.saved",
        source: "Saved pasted text to {path}",
    },
    Message {
        id: "overlay.paste.title",
        source: "Paste large text?",
    },
    Message {
        id: "overlay.sheet.close",
        source: "Close shortcuts",
    },
    Message {
        id: "overlay.sheet.empty",
        source: "No shortcuts match this filter.",
    },
    Message {
        id: "overlay.sheet.hint",
        source: "Esc Close  ·  Tab Category  ·  ↑↓ Scroll  ·  ⌘/ Toggle",
    },
    Message {
        id: "overlay.sheet.search",
        source: "Search shortcuts",
    },
    Message {
        id: "overlay.sheet.search_placeholder",
        source: "Filter shortcuts…",
    },
    Message {
        id: "overlay.sheet.title",
        source: "Keyboard shortcuts",
    },
    Message {
        id: "overlay.sheet.unassigned",
        source: "Not bound",
    },
    Message {
        id: "overlay.trust.body",
        source: "Files in this workspace can run commands on app events or start MCP servers. Review them before allowing them to run.",
    },
    Message {
        id: "overlay.trust.cancel",
        source: "Not now",
    },
    Message {
        id: "overlay.trust.failed",
        source: "Could not save trust: {err}",
    },
    Message {
        id: "overlay.trust.hint",
        source: "Change later from Settings",
    },
    Message {
        id: "overlay.trust.hooks",
        source: "Workspace hooks",
    },
    Message {
        id: "overlay.trust.mcp",
        source: "MCP servers",
    },
    Message {
        id: "overlay.trust.more_files",
        source: "+{count} more files",
    },
    Message {
        id: "overlay.trust.nothing_pending",
        source: "Nothing in this workspace is waiting for a trust decision.",
    },
    Message {
        id: "overlay.trust.title",
        source: "Trust this workspace?",
    },
    Message {
        id: "overlay.trust.trust",
        source: "Trust project",
    },
    Message {
        id: "overlay.trust.trusted",
        source: "Trusted this workspace’s files.",
    },
    Message {
        id: "overlay.update.available_heading",
        source: "Update Available",
    },
    Message {
        id: "overlay.update.body",
        source: "You are on {current}. Release {latest} is available from the configured feed.",
    },
    Message {
        id: "overlay.update.check_again",
        source: "Check again",
    },
    Message {
        id: "overlay.update.checking",
        source: "Checking for updates…",
    },
    Message {
        id: "overlay.update.checking_body",
        source: "The configured feed is being read in the background.",
    },
    Message {
        id: "overlay.update.could_not_open",
        source: "Could not open the release page.",
    },
    Message {
        id: "overlay.update.failed_heading",
        source: "Update check failed",
    },
    Message {
        id: "overlay.update.idle",
        source: "Update channel ready",
    },
    Message {
        id: "overlay.update.idle_body",
        source: "Run a check to read the configured release feed.",
    },
    Message {
        id: "overlay.update.no_channel",
        source: "No update channel configured",
    },
    Message {
        id: "overlay.update.no_channel_body",
        source: "Set a releases URL in Settings → About to check for new versions.",
    },
    Message {
        id: "overlay.update.opened_browser",
        source: "Opened the release page in your browser.",
    },
    Message {
        id: "overlay.update.release_notes",
        source: "Release notes",
    },
    Message {
        id: "overlay.update.title",
        source: "Updates",
    },
    Message {
        id: "overlay.update.up_to_date",
        source: "You're on the latest version.",
    },
    Message {
        id: "overlay.update.up_to_date_body",
        source: "The feed reports {latest} as the newest release.",
    },
    Message {
        id: "overlay.whatsnew.item1.body",
        source: "Press Cmd+/ to open the keyboard shortcut sheet and search or filter every binding.",
    },
    Message {
        id: "overlay.whatsnew.item1.title",
        source: "Shortcuts at a glance",
    },
    Message {
        id: "overlay.whatsnew.item2.body",
        source: "Explore workspaces, tasks, agents, the workbench and review in one built-in tour from the palette.",
    },
    Message {
        id: "overlay.whatsnew.item2.title",
        source: "A feature gallery",
    },
    Message {
        id: "overlay.whatsnew.item3.body",
        source: "Workspace hooks and MCP servers wait for one trust decision with the files shown before anything runs.",
    },
    Message {
        id: "overlay.whatsnew.item3.title",
        source: "Trust with a clear preview",
    },
    Message {
        id: "overlay.whatsnew.item4.body",
        source: "Very long pastes open a review card so you can insert them or save them as a file.",
    },
    Message {
        id: "overlay.whatsnew.item4.title",
        source: "Large pastes stay tidy",
    },
    Message {
        id: "overlay.whatsnew.subtitle",
        source: "Version {version} highlights",
    },
    Message {
        id: "overlay.whatsnew.title",
        source: "What’s new in Lumen",
    },
    Message {
        id: "overlay.whatsnew.tour",
        source: "Show product tour",
    },
    Message {
        id: "overlays.back_to_chat",
        source: "Back to chat",
    },
    Message {
        id: "overlays.back_to_files",
        source: "Back to files",
    },
    Message {
        id: "overlays.change_effort",
        source: "Change reasoning effort",
    },
    Message {
        id: "overlays.change_mode",
        source: "Change harness mode",
    },
    Message {
        id: "overlays.change_model",
        source: "Change model",
    },
    Message {
        id: "overlays.cleanup_workspaces",
        source: "Clean up workspaces",
    },
    Message {
        id: "overlays.close_find",
        source: "Close find",
    },
    Message {
        id: "overlays.close_inspector",
        source: "Close inspector",
    },
    Message {
        id: "overlays.close_split",
        source: "Close split",
    },
    Message {
        id: "overlays.close_split_pane",
        source: "Close split pane",
    },
    Message {
        id: "overlays.close_subagent",
        source: "Close subagent details",
    },
    Message {
        id: "overlays.close_tab",
        source: "Close tab",
    },
    Message {
        id: "overlays.copy_code",
        source: "Copy code",
    },
    Message {
        id: "overlays.copy_file",
        source: "Copy file",
    },
    Message {
        id: "overlays.copy_message",
        source: "Copy message",
    },
    Message {
        id: "overlays.copy_terminal",
        source: "Copy terminal output",
    },
    Message {
        id: "overlays.dismiss_subagent",
        source: "Dismiss subagent details",
    },
    Message {
        id: "overlays.drag_resize",
        source: "Drag to resize",
    },
    Message {
        id: "overlays.drag_resize_split",
        source: "Drag to resize split",
    },
    Message {
        id: "overlays.edit_file",
        source: "Edit file",
    },
    Message {
        id: "overlays.edit_resend",
        source: "Edit and resend",
    },
    Message {
        id: "overlays.file_saved",
        source: "File saved",
    },
    Message {
        id: "overlays.find_in_chat",
        source: "Find in chat",
    },
    Message {
        id: "overlays.find_in_file_key",
        source: "Find in file ({shortcut})",
    },
    Message {
        id: "overlays.fork_response",
        source: "Fork from this response",
    },
    Message {
        id: "overlays.inbox",
        source: "Inbox",
    },
    Message {
        id: "overlays.jump_latest",
        source: "Jump to latest",
    },
    Message {
        id: "overlays.launch_agent",
        source: "Launch agent",
    },
    Message {
        id: "overlays.listening_ports",
        source: "Listening ports in your workspaces",
    },
    Message {
        id: "overlays.more_tabs",
        source: "More tabs",
    },
    Message {
        id: "overlays.new_session_key",
        source: "New session ({shortcut})",
    },
    Message {
        id: "overlays.new_tab",
        source: "New tab",
    },
    Message {
        id: "overlays.new_workspace",
        source: "New workspace",
    },
    Message {
        id: "overlays.next_match",
        source: "Next match",
    },
    Message {
        id: "overlays.preview_markdown",
        source: "Preview Markdown",
    },
    Message {
        id: "overlays.previous_match",
        source: "Previous match",
    },
    Message {
        id: "overlays.quick_commands",
        source: "Quick commands",
    },
    Message {
        id: "overlays.refresh_explorer",
        source: "Refresh Explorer",
    },
    Message {
        id: "overlays.reload_file",
        source: "Reload file",
    },
    Message {
        id: "overlays.reply",
        source: "Reply",
    },
    Message {
        id: "overlays.restart_terminal",
        source: "Restart terminal",
    },
    Message {
        id: "overlays.retry_response",
        source: "Retry from this response",
    },
    Message {
        id: "overlays.rewind",
        source: "Rewind to here",
    },
    Message {
        id: "overlays.save_file",
        source: "Save file",
    },
    Message {
        id: "overlays.search_sessions",
        source: "Search sessions",
    },
    Message {
        id: "overlays.send",
        source: "Send",
    },
    Message {
        id: "overlays.sessions",
        source: "Sessions",
    },
    Message {
        id: "overlays.settings",
        source: "Settings",
    },
    Message {
        id: "overlays.show_files",
        source: "Show workspace files",
    },
    Message {
        id: "overlays.show_pet",
        source: "Show or hide the pet",
    },
    Message {
        id: "overlays.show_source",
        source: "Show source",
    },
    Message {
        id: "overlays.split_terminal",
        source: "Split with terminal",
    },
    Message {
        id: "overlays.stop_agent",
        source: "Stop the agent",
    },
    Message {
        id: "overlays.stop_subagent",
        source: "Stop subagent",
    },
    Message {
        id: "overlays.switch_tab",
        source: "Switch Tab",
    },
    Message {
        id: "overlays.switch_tabs",
        source: "Switch tabs",
    },
    Message {
        id: "overlays.terminal",
        source: "Terminal",
    },
    Message {
        id: "overlays.toggle_inspector_key",
        source: "Toggle inspector ({shortcut})",
    },
    Message {
        id: "overlays.toggle_inspector_width",
        source: "Toggle inspector width",
    },
    Message {
        id: "overlays.toggle_sidebar_key",
        source: "Toggle sidebar ({shortcut})",
    },
    Message {
        id: "overlays.toggle_split",
        source: "Toggle split orientation",
    },
    Message {
        id: "overlays.tooltip_in_folder",
        source: "In {folder}: {path}",
    },
    Message {
        id: "overlays.tooltip_session_detail",
        source: "{messages} messages · click to open",
    },
    Message {
        id: "overlays.unwrap_lines",
        source: "Disable line wrap",
    },
    Message {
        id: "overlays.usage",
        source: "Tokens and spend in this app so far",
    },
    Message {
        id: "overlays.wrap_lines",
        source: "Wrap lines",
    },
    Message {
        id: "pages.close",
        source: "Close {page}",
    },
    Message {
        id: "pages.esc_closes",
        source: "Esc closes",
    },
    Message {
        id: "picker.account.label",
        source: "Account: {name}",
    },
    Message {
        id: "picker.account.label_count",
        source: "Account: {name} ({count})",
    },
    Message {
        id: "picker.account.switch_aria",
        source: "Switch account profile, active {name}",
    },
    Message {
        id: "picker.agents",
        source: "Agents",
    },
    Message {
        id: "picker.close",
        source: "Close picker",
    },
    Message {
        id: "picker.context.more",
        source: "… {n} more rows",
    },
    Message {
        id: "picker.context.row_aria",
        source: "{label}: {value}",
    },
    Message {
        id: "picker.empty.commands",
        source: "No commands match this search.",
    },
    Message {
        id: "picker.empty.files",
        source: "No matching files.",
    },
    Message {
        id: "picker.empty.jump",
        source: "Nothing matches this search.",
    },
    Message {
        id: "picker.empty.loading",
        source: "Loading files...",
    },
    Message {
        id: "picker.empty.models",
        source: "No models match your search.",
    },
    Message {
        id: "picker.filter.all",
        source: "All",
    },
    Message {
        id: "picker.filter.issues",
        source: "Issues",
    },
    Message {
        id: "picker.filter.prs",
        source: "PRs",
    },
    Message {
        id: "picker.filter.sessions",
        source: "Sessions",
    },
    Message {
        id: "picker.filter.tabs",
        source: "Tabs",
    },
    Message {
        id: "picker.filter.workspaces",
        source: "Workspaces",
    },
    Message {
        id: "picker.hint.full",
        source: "↑↓ select · Enter {verb} · Esc close",
    },
    Message {
        id: "picker.hint.mid",
        source: "↑↓ Enter {verb} · Esc",
    },
    Message {
        id: "picker.hint.min",
        source: "Enter {verb} · Esc",
    },
    Message {
        id: "picker.hint.no_matches",
        source: "No matches · Esc",
    },
    Message {
        id: "picker.hint.no_matches_close",
        source: "No matches · Esc close",
    },
    Message {
        id: "picker.hint.position_full",
        source: "{position}/{total} · ↑↓ select · Enter {verb} · Esc close",
    },
    Message {
        id: "picker.hint.position_mid",
        source: "{position}/{total} · ↑↓ Enter {verb} · Esc",
    },
    Message {
        id: "picker.hint.position_min",
        source: "{position}/{total} · Enter {verb} · Esc",
    },
    Message {
        id: "picker.jump.current",
        source: "Current",
    },
    Message {
        id: "picker.key.bots",
        source: "Bots",
    },
    Message {
        id: "picker.key.close",
        source: "Close",
    },
    Message {
        id: "picker.key.filter",
        source: "Filter",
    },
    Message {
        id: "picker.key.move",
        source: "Move",
    },
    Message {
        id: "picker.key.open",
        source: "Open",
    },
    Message {
        id: "picker.listbox.no_results",
        source: "{title}, no results",
    },
    Message {
        id: "picker.listbox.results",
        source: "{title}, {n, plural, one {1 result} other {# results}}",
    },
    Message {
        id: "picker.mode.build",
        source: "Build",
    },
    Message {
        id: "picker.mode.build_desc",
        source: "Asks before edits and commands",
    },
    Message {
        id: "picker.mode.full",
        source: "Full access",
    },
    Message {
        id: "picker.mode.full_desc",
        source: "No prompts, whole disk",
    },
    Message {
        id: "picker.mode.plan",
        source: "Plan",
    },
    Message {
        id: "picker.mode.plan_desc",
        source: "Read-only, plans before editing",
    },
    Message {
        id: "picker.model.agent",
        source: " · agent",
    },
    Message {
        id: "picker.placeholder.commands",
        source: "Search commands…",
    },
    Message {
        id: "picker.placeholder.jump",
        source: "Jump to...",
    },
    Message {
        id: "picker.placeholder.models",
        source: "Search models…",
    },
    Message {
        id: "picker.placeholder.quick",
        source: "Go to file (or #symbol)...",
    },
    Message {
        id: "picker.section.issues",
        source: "Issues",
    },
    Message {
        id: "picker.section.prs",
        source: "Pull requests",
    },
    Message {
        id: "picker.section.recent_workspaces",
        source: "Recent workspaces",
    },
    Message {
        id: "picker.section.sessions",
        source: "Recent Chats & Terminals",
    },
    Message {
        id: "picker.section.tabs",
        source: "Tabs",
    },
    Message {
        id: "picker.section.workspaces",
        source: "Workspaces",
    },
    Message {
        id: "picker.title.commands",
        source: "Commands",
    },
    Message {
        id: "picker.title.context",
        source: "Context",
    },
    Message {
        id: "picker.title.efforts",
        source: "Reasoning effort",
    },
    Message {
        id: "picker.title.jump",
        source: "Jump",
    },
    Message {
        id: "picker.title.models",
        source: "Models",
    },
    Message {
        id: "picker.title.modes",
        source: "Harness mode",
    },
    Message {
        id: "picker.title.quick",
        source: "Go to file",
    },
    Message {
        id: "picker.verb.choose",
        source: "choose",
    },
    Message {
        id: "picker.verb.open",
        source: "open",
    },
    Message {
        id: "picker.verb.run",
        source: "run",
    },
    Message {
        id: "platform.channel.beta",
        source: "Beta",
    },
    Message {
        id: "platform.channel.stable",
        source: "Stable",
    },
    Message {
        id: "platform.consent.body",
        source: "Lumen can count which features are used. It is off unless you turn it on. Events are kept in a local log you can read and delete, and nothing leaves this computer unless you also set an endpoint. Never recorded: file names, prompts, terminal output or paths.",
    },
    Message {
        id: "platform.consent.no",
        source: "No thanks",
    },
    Message {
        id: "platform.consent.preview",
        source: "See what is recorded",
    },
    Message {
        id: "platform.consent.title",
        source: "Help improve Lumen?",
    },
    Message {
        id: "platform.consent.yes",
        source: "Turn on",
    },
    Message {
        id: "platform.crash.copy",
        source: "Copy report",
    },
    Message {
        id: "platform.crash.delete",
        source: "Delete",
    },
    Message {
        id: "platform.crash.deleted",
        source: "Crash report deleted",
    },
    Message {
        id: "platform.crash.endpoint_invalid",
        source: "Crash report endpoint rejected: {reason}",
    },
    Message {
        id: "platform.crash.endpoint_saved",
        source: "Crash report endpoint saved",
    },
    Message {
        id: "platform.crash.issue",
        source: "Report on GitHub",
    },
    Message {
        id: "platform.crash.issue_failed",
        source: "Could not open the browser",
    },
    Message {
        id: "platform.crash.issue_opened",
        source: "Opened a prefilled issue in the browser",
    },
    Message {
        id: "platform.crash.none",
        source: "No crash reports recorded.",
    },
    Message {
        id: "platform.crash.preview",
        source: "Report contents (exactly what is copied or sent)",
    },
    Message {
        id: "platform.crash.send",
        source: "Send report",
    },
    Message {
        id: "platform.crash.send_failed",
        source: "Could not send the report: {reason}",
    },
    Message {
        id: "platform.crash.sent",
        source: "Crash report sent",
    },
    Message {
        id: "platform.delay.0",
        source: "Now",
    },
    Message {
        id: "platform.delay.1",
        source: "1 day",
    },
    Message {
        id: "platform.delay.14",
        source: "14 days",
    },
    Message {
        id: "platform.delay.3",
        source: "3 days",
    },
    Message {
        id: "platform.delay.30",
        source: "30 days",
    },
    Message {
        id: "platform.delay.7",
        source: "7 days",
    },
    Message {
        id: "platform.ipc.rotated",
        source: "Control token replaced",
    },
    Message {
        id: "platform.ipc.unavailable",
        source: "The control endpoint is not running",
    },
    Message {
        id: "platform.mode.download",
        source: "Download",
    },
    Message {
        id: "platform.mode.notify",
        source: "Notify",
    },
    Message {
        id: "platform.mode.off",
        source: "Off",
    },
    Message {
        id: "platform.settings.channel",
        source: "Release channel",
    },
    Message {
        id: "platform.settings.channel_desc",
        source: "Stable gets final releases; Beta also gets pre-releases.",
    },
    Message {
        id: "platform.settings.control",
        source: "Local control",
    },
    Message {
        id: "platform.settings.control_desc",
        source: "The lumen CLI and MCP server talk to this app over a private local endpoint with capability tokens.",
    },
    Message {
        id: "platform.settings.control_endpoint",
        source: "Control endpoint",
    },
    Message {
        id: "platform.settings.control_off",
        source: "Not running in this window",
    },
    Message {
        id: "platform.settings.crash_endpoint_none",
        source: "Reports stay on this computer; no upload endpoint is configured.",
    },
    Message {
        id: "platform.settings.crash_endpoint_set",
        source: "An upload endpoint is configured; reports are sent only when you click Send.",
    },
    Message {
        id: "platform.settings.crash_reports",
        source: "Crash reports",
    },
    Message {
        id: "platform.settings.delay",
        source: "Adoption delay",
    },
    Message {
        id: "platform.settings.delay_desc",
        source: "Background checks offer a release only after it has been out this long.",
    },
    Message {
        id: "platform.settings.endpoint_placeholder",
        source: "https://collector.invalid/in",
    },
    Message {
        id: "platform.settings.feed",
        source: "Release feed",
    },
    Message {
        id: "platform.settings.log",
        source: "Telemetry log",
    },
    Message {
        id: "platform.settings.mode",
        source: "Automatic updates",
    },
    Message {
        id: "platform.settings.mode_desc",
        source: "Off makes no request until you check. Notify checks daily; Download also fetches in the background. Installing always needs your click.",
    },
    Message {
        id: "platform.settings.rollback",
        source: "Previous version",
    },
    Message {
        id: "platform.settings.rollback_desc",
        source: "Lumen {version} is kept from before the last update.",
    },
    Message {
        id: "platform.settings.rotate",
        source: "Rotate token",
    },
    Message {
        id: "platform.settings.telemetry_endpoint",
        source: "Telemetry endpoint",
    },
    Message {
        id: "platform.settings.telemetry_endpoint_desc",
        source: "Optional https URL that receives event batches; leave empty to keep them on this computer.",
    },
    Message {
        id: "platform.settings.telemetry_promise",
        source: "Telemetry is off until you turn it on, never records file names, prompts or paths, and sends nothing without an endpoint you configure.",
    },
    Message {
        id: "platform.settings.trust",
        source: "Update signatures",
    },
    Message {
        id: "platform.settings.trust_builtin",
        source: "Built-in release key, or checksum only when none is published",
    },
    Message {
        id: "platform.settings.trust_custom",
        source: "Releases must carry a valid signature from your configured key",
    },
    Message {
        id: "platform.settings.view_log",
        source: "View log",
    },
    Message {
        id: "platform.telemetry.deleted",
        source: "Telemetry log deleted",
    },
    Message {
        id: "platform.telemetry.endpoint_cleared",
        source: "Telemetry endpoint cleared",
    },
    Message {
        id: "platform.telemetry.endpoint_invalid",
        source: "Telemetry endpoint rejected: {reason}",
    },
    Message {
        id: "platform.telemetry.endpoint_set",
        source: "Telemetry endpoint saved",
    },
    Message {
        id: "platform.telemetry.failed",
        source: "Telemetry: {reason}",
    },
    Message {
        id: "platform.telemetry.off",
        source: "Telemetry off; local data deleted",
    },
    Message {
        id: "platform.telemetry.off_ci",
        source: "CI environment",
    },
    Message {
        id: "platform.telemetry.off_dnt",
        source: "DO_NOT_TRACK is set",
    },
    Message {
        id: "platform.telemetry.off_env",
        source: "LUMEN_TELEMETRY_DISABLED is set",
    },
    Message {
        id: "platform.telemetry.off_not_asked",
        source: "not turned on",
    },
    Message {
        id: "platform.telemetry.off_user",
        source: "you turned it off",
    },
    Message {
        id: "platform.telemetry.on",
        source: "Telemetry on: events stay in the local log",
    },
    Message {
        id: "platform.telemetry.sent",
        source: "Telemetry sent",
    },
    Message {
        id: "platform.update.applied",
        source: "Updated to Lumen {version}",
    },
    Message {
        id: "platform.update.apply_failed",
        source: "The update did not install: {reason}",
    },
    Message {
        id: "platform.update.assurance_checksum",
        source: "Checksum only (this release is not signed)",
    },
    Message {
        id: "platform.update.assurance_none",
        source: "No checksum published: Lumen will not download it",
    },
    Message {
        id: "platform.update.assurance_signed",
        source: "Signed release, signature verified",
    },
    Message {
        id: "platform.update.busy_agents",
        source: "Finish or stop the running agents before installing the update",
    },
    Message {
        id: "platform.update.cancel",
        source: "Cancel download",
    },
    Message {
        id: "platform.update.cancelled",
        source: "Download cancelled; it resumes next time",
    },
    Message {
        id: "platform.update.channel_set",
        source: "Update channel: {channel}",
    },
    Message {
        id: "platform.update.delay_set",
        source: "Adoption delay: {days} days",
    },
    Message {
        id: "platform.update.download",
        source: "Download",
    },
    Message {
        id: "platform.update.download_lost",
        source: "The download stopped unexpectedly",
    },
    Message {
        id: "platform.update.downloading",
        source: "Downloading Lumen {version}…",
    },
    Message {
        id: "platform.update.failed",
        source: "Update failed: {reason}",
    },
    Message {
        id: "platform.update.install",
        source: "Install and relaunch",
    },
    Message {
        id: "platform.update.key_invalid",
        source: "The update signing key is not valid: {reason}",
    },
    Message {
        id: "platform.update.key_saved",
        source: "Update signing key saved",
    },
    Message {
        id: "platform.update.managed",
        source: "A package manager installed Lumen; update it with that tool",
    },
    Message {
        id: "platform.update.mode_set",
        source: "Automatic updates: {mode}",
    },
    Message {
        id: "platform.update.no_download",
        source: "This release has nothing Lumen can install on this system; use the release page",
    },
    Message {
        id: "platform.update.not_installed",
        source: "This build is not an installed app, so it cannot replace itself",
    },
    Message {
        id: "platform.update.notes",
        source: "What's new",
    },
    Message {
        id: "platform.update.os_too_old",
        source: "This release needs OS version {required} or newer",
    },
    Message {
        id: "platform.update.pill_attention",
        source: "Lumen failed",
    },
    Message {
        id: "platform.update.pill_available",
        source: "Lumen update",
    },
    Message {
        id: "platform.update.pill_downloading",
        source: "Downloading {percent}%",
    },
    Message {
        id: "platform.update.pill_ready",
        source: "Lumen ready",
    },
    Message {
        id: "platform.update.ready",
        source: "Lumen {version} is ready: install it to restart",
    },
    Message {
        id: "platform.update.retry",
        source: "Try Again",
    },
    Message {
        id: "platform.update.rollback",
        source: "Roll back to {version}",
    },
    Message {
        id: "platform.update.rollback_button",
        source: "Roll back",
    },
    Message {
        id: "platform.update.rollback_none",
        source: "No previous version is stored",
    },
    Message {
        id: "platform.update.stage_downloading",
        source: "Downloading… {percent}%",
    },
    Message {
        id: "platform.update.stage_installing",
        source: "Installing: Lumen closes and reopens",
    },
    Message {
        id: "platform.update.stage_ready",
        source: "Downloaded and verified. Install to restart Lumen.",
    },
    Message {
        id: "platform.viewer.delete",
        source: "Delete data",
    },
    Message {
        id: "platform.viewer.empty",
        source: "No events logged.",
    },
    Message {
        id: "platform.viewer.not_sent",
        source: "Nothing is sent: no endpoint is configured.",
    },
    Message {
        id: "platform.viewer.preview_title",
        source: "Next upload (exact body)",
    },
    Message {
        id: "platform.viewer.recent",
        source: "Recent events",
    },
    Message {
        id: "platform.viewer.sent_to",
        source: "Sent to: {endpoint}",
    },
    Message {
        id: "platform.viewer.state_off",
        source: "Off ({reason}) · nothing is recorded",
    },
    Message {
        id: "platform.viewer.state_on",
        source: "On · {logged} logged · {queued} queued",
    },
    Message {
        id: "platform.viewer.title",
        source: "Telemetry log",
    },
    Message {
        id: "plugins.cap.agent_launch.desc",
        source: "Start and resume agents in your workspace",
    },
    Message {
        id: "plugins.cap.agent_launch.title",
        source: "Launch agents",
    },
    Message {
        id: "plugins.cap.agent_read.desc",
        source: "List your agents and be told when an agent's status changes",
    },
    Message {
        id: "plugins.cap.agent_read.title",
        source: "Read agents",
    },
    Message {
        id: "plugins.cap.appearance_write.desc",
        source: "Publish and select application, editor and terminal colors",
    },
    Message {
        id: "plugins.cap.appearance_write.title",
        source: "Change appearance",
    },
    Message {
        id: "plugins.cap.automation_read.desc",
        source: "Read your automations: names, prompts, agents and schedules",
    },
    Message {
        id: "plugins.cap.automation_read.title",
        source: "Read automations",
    },
    Message {
        id: "plugins.cap.automation_write.desc",
        source: "Create, change and delete automations that start agents on a schedule",
    },
    Message {
        id: "plugins.cap.automation_write.title",
        source: "Change automations",
    },
    Message {
        id: "plugins.cap.fs_read.desc",
        source: "Read files in the folders listed below",
    },
    Message {
        id: "plugins.cap.fs_read.title",
        source: "Read files",
    },
    Message {
        id: "plugins.cap.fs_write.desc",
        source: "Create, change and delete files in the folders listed below",
    },
    Message {
        id: "plugins.cap.fs_write.title",
        source: "Write files",
    },
    Message {
        id: "plugins.cap.history_read.desc",
        source: "Read the list of your past agent sessions (titles, agent, times and counts; never the conversation)",
    },
    Message {
        id: "plugins.cap.history_read.title",
        source: "Read session history",
    },
    Message {
        id: "plugins.cap.net_fetch.desc",
        source: "Make web requests to the hosts listed below (never to private or local addresses)",
    },
    Message {
        id: "plugins.cap.net_fetch.title",
        source: "Network access",
    },
    Message {
        id: "plugins.cap.notifications_show.desc",
        source: "Show desktop notifications labeled with the plugin name",
    },
    Message {
        id: "plugins.cap.notifications_show.title",
        source: "Notifications",
    },
    Message {
        id: "plugins.cap.process_spawn.desc",
        source: "Run the programs listed below on your computer, without a shell",
    },
    Message {
        id: "plugins.cap.process_spawn.title",
        source: "Run programs",
    },
    Message {
        id: "plugins.cap.secrets_own.desc",
        source: "Store and read secrets in the plugin's own private file",
    },
    Message {
        id: "plugins.cap.secrets_own.title",
        source: "Own secrets",
    },
    Message {
        id: "plugins.cap.settings_own.desc",
        source: "Read and change the plugin's own settings",
    },
    Message {
        id: "plugins.cap.settings_own.title",
        source: "Own settings",
    },
    Message {
        id: "plugins.cap.storage_own.desc",
        source: "Store data in the plugin's own storage folder",
    },
    Message {
        id: "plugins.cap.storage_own.title",
        source: "Own storage",
    },
    Message {
        id: "plugins.cap.terminal_read.desc",
        source: "Read the output of your terminals",
    },
    Message {
        id: "plugins.cap.terminal_read.title",
        source: "Read terminals",
    },
    Message {
        id: "plugins.cap.terminal_send.desc",
        source: "Open terminals and type and run commands in them",
    },
    Message {
        id: "plugins.cap.terminal_send.title",
        source: "Send to terminals",
    },
    Message {
        id: "plugins.cap.workspace_read.desc",
        source: "Read the open workspace (folder name, branch, terminals) and be told when it changes",
    },
    Message {
        id: "plugins.cap.workspace_read.title",
        source: "Read workspace",
    },
    Message {
        id: "plugins.cap.workspace_write.desc",
        source: "Open files, focus terminals and run Lumen commands in your workspace",
    },
    Message {
        id: "plugins.cap.workspace_write.title",
        source: "Control workspace",
    },
    Message {
        id: "plugins.catalog.added",
        source: "Added catalog {name}",
    },
    Message {
        id: "plugins.catalog.installed",
        source: "Installed {id}; review its permissions to turn it on",
    },
    Message {
        id: "plugins.catalog.installing",
        source: "Installing {id} from {catalog}",
    },
    Message {
        id: "plugins.catalog.line",
        source: "{name} ({trust}): {count} plugins{detail}",
    },
    Message {
        id: "plugins.catalog.none",
        source: "No catalogs. Add one: /plugins catalog add <name> <https address or file> [public key]",
    },
    Message {
        id: "plugins.catalog.not_loaded",
        source: "Catalog {name} is not loaded",
    },
    Message {
        id: "plugins.catalog.not_loaded_state",
        source: "not loaded",
    },
    Message {
        id: "plugins.catalog.removed",
        source: "Catalog removed",
    },
    Message {
        id: "plugins.catalog.unlisted",
        source: "No loaded catalog lists \"{id}\"; try /plugins catalog refresh",
    },
    Message {
        id: "plugins.catalog.usage_add",
        source: "usage: /plugins catalog add <name> <https address or file> [public key]",
    },
    Message {
        id: "plugins.catalog.usage_install",
        source: "usage: /plugins catalog install <id>",
    },
    Message {
        id: "plugins.catalog.usage_remove",
        source: "usage: /plugins catalog remove <name>",
    },
    Message {
        id: "plugins.consent.adds",
        source: "Adds: {list}",
    },
    Message {
        id: "plugins.consent.allow",
        source: "Allow",
    },
    Message {
        id: "plugins.consent.no_permissions",
        source: "Permissions: none",
    },
    Message {
        id: "plugins.consent.permissions",
        source: "Permissions:",
    },
    Message {
        id: "plugins.consent.title",
        source: "Allow {name}?",
    },
    Message {
        id: "plugins.consent.title_changed",
        source: "{name} changed: allow again?",
    },
    Message {
        id: "plugins.detail.activity",
        source: "Recent activity",
    },
    Message {
        id: "plugins.detail.activity_desc",
        source: "Every permission decision is written to the audit log.",
    },
    Message {
        id: "plugins.detail.adds",
        source: "Adds",
    },
    Message {
        id: "plugins.detail.allowed",
        source: "Allowed",
    },
    Message {
        id: "plugins.detail.check_updates",
        source: "Check for updates",
    },
    Message {
        id: "plugins.detail.empty_value",
        source: "Not set",
    },
    Message {
        id: "plugins.detail.execution",
        source: "Execution",
    },
    Message {
        id: "plugins.detail.no_activity",
        source: "No activity yet",
    },
    Message {
        id: "plugins.detail.no_permissions",
        source: "None: this plugin asks for no permissions",
    },
    Message {
        id: "plugins.detail.not_allowed",
        source: "Not allowed yet",
    },
    Message {
        id: "plugins.detail.off",
        source: "Off",
    },
    Message {
        id: "plugins.detail.on",
        source: "On",
    },
    Message {
        id: "plugins.detail.open",
        source: "Open {title}",
    },
    Message {
        id: "plugins.detail.open_panels",
        source: "Panels and pages",
    },
    Message {
        id: "plugins.detail.permissions",
        source: "Permissions",
    },
    Message {
        id: "plugins.detail.permissions_desc",
        source: "What the plugin may ask Lumen to do. They are allowed together.",
    },
    Message {
        id: "plugins.detail.process",
        source: "Process",
    },
    Message {
        id: "plugins.detail.process_failed",
        source: "Stopped: {error}",
    },
    Message {
        id: "plugins.detail.process_idle",
        source: "Not started yet",
    },
    Message {
        id: "plugins.detail.process_running",
        source: "Running",
    },
    Message {
        id: "plugins.detail.remove",
        source: "Remove",
    },
    Message {
        id: "plugins.detail.remove_desc",
        source: "Deletes the plugin, its stored data and its permissions.",
    },
    Message {
        id: "plugins.detail.review",
        source: "Review permissions",
    },
    Message {
        id: "plugins.detail.settings",
        source: "Settings",
    },
    Message {
        id: "plugins.detail.settings_desc",
        source: "Values this plugin reads.",
    },
    Message {
        id: "plugins.detail.source",
        source: "Source",
    },
    Message {
        id: "plugins.detail.source_line",
        source: "{kind}: {origin}",
    },
    Message {
        id: "plugins.detail.source_local",
        source: "Not installed by Lumen: a folder in the workspace or the plugins folder",
    },
    Message {
        id: "plugins.detail.update",
        source: "Update",
    },
    Message {
        id: "plugins.detail.updates",
        source: "Updates",
    },
    Message {
        id: "plugins.detail.updates_desc",
        source: "Compare with where the plugin was installed from. An update needs your consent again.",
    },
    Message {
        id: "plugins.detail.withdraw",
        source: "Withdraw consent",
    },
    Message {
        id: "plugins.dock.empty",
        source: "No plugin panels are open.",
    },
    Message {
        id: "plugins.gallery.desc",
        source: "Plugins from the catalogs you added. Installing never grants permissions: you review them first.",
    },
    Message {
        id: "plugins.gallery.empty_hint",
        source: "Add one with /plugins catalog add <name> <https address or file> [public key].",
    },
    Message {
        id: "plugins.gallery.empty_title",
        source: "No catalogs yet",
    },
    Message {
        id: "plugins.gallery.install",
        source: "Install",
    },
    Message {
        id: "plugins.gallery.installed",
        source: "Installed",
    },
    Message {
        id: "plugins.gallery.installing",
        source: "Installing…",
    },
    Message {
        id: "plugins.gallery.loading",
        source: "Loading catalogs…",
    },
    Message {
        id: "plugins.gallery.meta",
        source: "{author} · {catalog} ({trust}) · {permissions}",
    },
    Message {
        id: "plugins.gallery.needs",
        source: "needs {list}",
    },
    Message {
        id: "plugins.gallery.no_match",
        source: "No catalog plugin matches the search.",
    },
    Message {
        id: "plugins.gallery.no_permissions",
        source: "no permissions",
    },
    Message {
        id: "plugins.gallery.provenance",
        source: "Installed from {catalog}",
    },
    Message {
        id: "plugins.gallery.refresh",
        source: "Refresh catalogs",
    },
    Message {
        id: "plugins.gallery.source",
        source: "{name} · {trust} · {count} plugins",
    },
    Message {
        id: "plugins.gallery.source_count",
        source: "Catalogs ({n})",
    },
    Message {
        id: "plugins.gallery.source_error",
        source: "{name} · could not load: {error}",
    },
    Message {
        id: "plugins.gallery.source_pending",
        source: "{name} · not loaded yet",
    },
    Message {
        id: "plugins.gallery.title",
        source: "Plugin catalogs",
    },
    Message {
        id: "plugins.gallery.update",
        source: "Update",
    },
    Message {
        id: "plugins.install.button",
        source: "Install",
    },
    Message {
        id: "plugins.install.desc",
        source: "Paste a git URL (https or ssh), a folder or a .zip / .lumenplugin file. Nothing runs until you review its permissions.",
    },
    Message {
        id: "plugins.install.placeholder",
        source: "Git URL, folder or archive",
    },
    Message {
        id: "plugins.install.title",
        source: "Install a plugin",
    },
    Message {
        id: "plugins.msg.call_lost",
        source: "{label}: the call was lost",
    },
    Message {
        id: "plugins.msg.done",
        source: "{label}: done",
    },
    Message {
        id: "plugins.msg.form_error",
        source: "Form: {err}",
    },
    Message {
        id: "plugins.msg.needs_consent",
        source: "Plugin {id} needs your consent before it can run",
    },
    Message {
        id: "plugins.msg.no_command",
        source: "Plugin {id} has no command {command}",
    },
    Message {
        id: "plugins.msg.no_surface",
        source: "No panel or page {id} (use plugin:id)",
    },
    Message {
        id: "plugins.msg.running",
        source: "Running {plugin} {command}",
    },
    Message {
        id: "plugins.msg.saved",
        source: "Saved {plugin} {key}",
    },
    Message {
        id: "plugins.msg.unavailable",
        source: "Plugin {id} is not available",
    },
    Message {
        id: "plugins.page.close",
        source: "Close",
    },
    Message {
        id: "plugins.page.empty",
        source: "Nothing to show",
    },
    Message {
        id: "plugins.page.status_tooltip",
        source: "{plugin}: {tooltip}",
    },
    Message {
        id: "plugins.page.submit",
        source: "Submit",
    },
    Message {
        id: "plugins.page.waiting",
        source: "Waiting for {plugin} to draw this panel",
    },
    Message {
        id: "plugins.point.agents",
        source: "Agents: {n}",
    },
    Message {
        id: "plugins.point.commands",
        source: "Commands: {n}",
    },
    Message {
        id: "plugins.point.contextmenus",
        source: "Context menu items: {n}",
    },
    Message {
        id: "plugins.point.events",
        source: "Events: {n}",
    },
    Message {
        id: "plugins.point.hooks",
        source: "Hooks: {n}",
    },
    Message {
        id: "plugins.point.keybindings",
        source: "Shortcuts: {n}",
    },
    Message {
        id: "plugins.point.languagepacks",
        source: "Language packs: {n}",
    },
    Message {
        id: "plugins.point.mcpservers",
        source: "MCP servers: {n}",
    },
    Message {
        id: "plugins.point.pages",
        source: "Pages: {n}",
    },
    Message {
        id: "plugins.point.panels",
        source: "Panels: {n}",
    },
    Message {
        id: "plugins.point.quickcommands",
        source: "Quick commands: {n}",
    },
    Message {
        id: "plugins.point.settings",
        source: "Settings: {n}",
    },
    Message {
        id: "plugins.point.skills",
        source: "Skills: {n}",
    },
    Message {
        id: "plugins.point.statusbaritems",
        source: "Status items: {n}",
    },
    Message {
        id: "plugins.point.terminalprofiles",
        source: "Terminal profiles: {n}",
    },
    Message {
        id: "plugins.point.terminalthemes",
        source: "Terminal themes: {n}",
    },
    Message {
        id: "plugins.point.themes",
        source: "Themes: {n}",
    },
    Message {
        id: "plugins.profile.command",
        source: "Command: runs a program on your computer and talks to Lumen through the host API.",
    },
    Message {
        id: "plugins.profile.data",
        source: "Data only: themes and translations. Nothing runs.",
    },
    Message {
        id: "plugins.profile.declarative",
        source: "Declarative: commands, shortcuts, panels and settings described as data. Nothing runs by itself.",
    },
    Message {
        id: "plugins.profile.mcp",
        source: "MCP: declares tool servers that agents may start.",
    },
    Message {
        id: "plugins.row.changed",
        source: "Changed",
    },
    Message {
        id: "plugins.row.details",
        source: "Details",
    },
    Message {
        id: "plugins.row.hide",
        source: "Hide",
    },
    Message {
        id: "plugins.row.needs_consent",
        source: "Needs consent",
    },
    Message {
        id: "plugins.warn.keybindings",
        source: "Binds {n} keyboard shortcut(s).",
    },
    Message {
        id: "plugins.warn.mcp",
        source: "Declares {n} MCP server(s) that agents may start.",
    },
    Message {
        id: "plugins.warn.programs",
        source: "Adds terminal profiles or agents that start programs when you pick them.",
    },
    Message {
        id: "plugins.warn.runs_partial",
        source: "This plugin runs a program on your computer. {mechanism} blocks its direct network access, but the program can still read and write any file you can. The permissions above limit what it can ask Lumen to do.",
    },
    Message {
        id: "plugins.warn.runs_program",
        source: "This plugin runs a program on your computer with your user's permissions and is not sandboxed on this system. The permissions above limit what it can ask Lumen to do, not what the program itself can do.",
    },
    Message {
        id: "plugins.warn.runs_sandboxed",
        source: "This plugin runs a program on your computer inside a sandbox ({mechanism}): no direct network access, and files only in the folders you grant. Web, program and workspace access go through Lumen and stay limited to the permissions above.",
    },
    Message {
        id: "plugins.warn.skills",
        source: "Adds skills: instructions that agents follow.",
    },
    Message {
        id: "quick.action_agent",
        source: "Agent prompt",
    },
    Message {
        id: "quick.action_command",
        source: "Terminal command",
    },
    Message {
        id: "quick.add",
        source: "Add command",
    },
    Message {
        id: "quick.agent_default",
        source: "Default agent",
    },
    Message {
        id: "quick.agent_value",
        source: "Agent: {agent}",
    },
    Message {
        id: "quick.badge_agent",
        source: "Agent",
    },
    Message {
        id: "quick.badge_agent_new_tab",
        source: "Agent · New tab",
    },
    Message {
        id: "quick.badge_new_tab",
        source: "New tab",
    },
    Message {
        id: "quick.command",
        source: "Command",
    },
    Message {
        id: "quick.command_placeholder",
        source: "cargo test",
    },
    Message {
        id: "quick.description",
        source: "Saved commands you can type into the terminal in one click.",
    },
    Message {
        id: "quick.empty",
        source: "No quick commands yet",
    },
    Message {
        id: "quick.empty_menu",
        source: "No quick commands in this workspace",
    },
    Message {
        id: "quick.enter",
        source: "Press Enter after typing",
    },
    Message {
        id: "quick.label",
        source: "Label",
    },
    Message {
        id: "quick.label_placeholder",
        source: "Run tests",
    },
    Message {
        id: "quick.remove_aria",
        source: "Remove {label}",
    },
    Message {
        id: "quick.run_current",
        source: "Run in current terminal",
    },
    Message {
        id: "quick.run_new_tab",
        source: "Run in new tab",
    },
    Message {
        id: "quick.saved_list",
        source: "Saved commands",
    },
    Message {
        id: "quick.scope_global",
        source: "Global",
    },
    Message {
        id: "quick.scope_value",
        source: "Scope: {scope}",
    },
    Message {
        id: "quick.scope_workspace",
        source: "Workspace",
    },
    Message {
        id: "quick.section_global",
        source: "GLOBAL",
    },
    Message {
        id: "quick.section_workspace",
        source: "WORKSPACE",
    },
    Message {
        id: "quick.title",
        source: "Quick commands",
    },
    Message {
        id: "scm.action.add_note",
        source: "Add review note",
    },
    Message {
        id: "scm.action.both",
        source: "Accept both",
    },
    Message {
        id: "scm.action.delete",
        source: "Delete untracked file",
    },
    Message {
        id: "scm.action.delete_all",
        source: "Delete all untracked files",
    },
    Message {
        id: "scm.action.discard",
        source: "Discard changes",
    },
    Message {
        id: "scm.action.discard_all",
        source: "Discard all",
    },
    Message {
        id: "scm.action.discard_folder",
        source: "Discard folder",
    },
    Message {
        id: "scm.action.discard_hunk",
        source: "Discard this hunk",
    },
    Message {
        id: "scm.action.note_delete",
        source: "Delete note",
    },
    Message {
        id: "scm.action.ours",
        source: "Accept ours",
    },
    Message {
        id: "scm.action.stage",
        source: "Stage",
    },
    Message {
        id: "scm.action.stage_all",
        source: "Stage all",
    },
    Message {
        id: "scm.action.stage_folder",
        source: "Stage folder",
    },
    Message {
        id: "scm.action.stage_hunk",
        source: "Stage this hunk",
    },
    Message {
        id: "scm.action.theirs",
        source: "Accept theirs",
    },
    Message {
        id: "scm.action.unstage",
        source: "Unstage",
    },
    Message {
        id: "scm.action.unstage_all",
        source: "Unstage all",
    },
    Message {
        id: "scm.action.unstage_folder",
        source: "Unstage folder",
    },
    Message {
        id: "scm.action.unstage_hunk",
        source: "Unstage this hunk",
    },
    Message {
        id: "scm.ahead",
        source: "{n, plural, one {# commit ahead of} other {# commits ahead of}}",
    },
    Message {
        id: "scm.ai_commit",
        source: "AI commit message",
    },
    Message {
        id: "scm.amend_message",
        source: "Amend message",
    },
    Message {
        id: "scm.back_to_scm",
        source: "Back to Source Control",
    },
    Message {
        id: "scm.behind",
        source: " · {n} behind of",
    },
    Message {
        id: "scm.cancel",
        source: "Cancel",
    },
    Message {
        id: "scm.change_base",
        source: "Change base ref",
    },
    Message {
        id: "scm.choose_base",
        source: "choose a base",
    },
    Message {
        id: "scm.commit_message",
        source: "Commit message",
    },
    Message {
        id: "scm.compare_against",
        source: "Compare against…",
    },
    Message {
        id: "scm.compare_unavailable",
        source: "Branch compare unavailable",
    },
    Message {
        id: "scm.compare_with",
        source: "Compare with",
    },
    Message {
        id: "scm.copy_notes",
        source: "Copy unsent notes",
    },
    Message {
        id: "scm.could_not_read",
        source: "Could not read the repository",
    },
    Message {
        id: "scm.create_pr",
        source: "Create PR",
    },
    Message {
        id: "scm.delete",
        source: "Delete",
    },
    Message {
        id: "scm.delete_untracked_body",
        source: "{files} will be deleted permanently: {names}. This cannot be undone.",
    },
    Message {
        id: "scm.delete_untracked_confirm",
        source: "Delete untracked files?",
    },
    Message {
        id: "scm.detached",
        source: "Detached HEAD",
    },
    Message {
        id: "scm.detached_with_head",
        source: "Detached HEAD · {head}",
    },
    Message {
        id: "scm.directory_aria",
        source: "Directory {path}",
    },
    Message {
        id: "scm.discard",
        source: "Discard",
    },
    Message {
        id: "scm.discard_body",
        source: "Changes to {files} will be lost: {names}. This cannot be undone.",
    },
    Message {
        id: "scm.discard_confirm",
        source: "Discard changes?",
    },
    Message {
        id: "scm.discard_hunk_body",
        source: "The hunk is removed from the file in your working tree. This cannot be undone.",
    },
    Message {
        id: "scm.discard_hunk_confirm",
        source: "Discard this hunk?",
    },
    Message {
        id: "scm.dismiss",
        source: "Dismiss",
    },
    Message {
        id: "scm.drafting",
        source: "Drafting a commit message…",
    },
    Message {
        id: "scm.drafting_short",
        source: "Drafting…",
    },
    Message {
        id: "scm.file_count",
        source: "{n, plural, one {1 file} other {# files}}",
    },
    Message {
        id: "scm.filter_branches",
        source: "Filter branches",
    },
    Message {
        id: "scm.filter_files",
        source: "Filter files…",
    },
    Message {
        id: "scm.generate_commit",
        source: "Generate a commit message with the active agent",
    },
    Message {
        id: "scm.generate_commit_short",
        source: "Generate a commit message",
    },
    Message {
        id: "scm.message",
        source: "Message",
    },
    Message {
        id: "scm.more_actions",
        source: "More commit and remote actions",
    },
    Message {
        id: "scm.more_files",
        source: "{n} more files are not listed",
    },
    Message {
        id: "scm.more_notes",
        source: "{n} more notes",
    },
    Message {
        id: "scm.no_branch",
        source: "(no branch)",
    },
    Message {
        id: "scm.no_changes",
        source: "No changes",
    },
    Message {
        id: "scm.no_commits",
        source: "No commits yet",
    },
    Message {
        id: "scm.no_matching_branch",
        source: "No matching branch",
    },
    Message {
        id: "scm.not_published",
        source: "Not published",
    },
    Message {
        id: "scm.not_repo",
        source: "Not a Git repository",
    },
    Message {
        id: "scm.not_repo_detail",
        source: "Source Control needs a folder that is inside a Git repository.",
    },
    Message {
        id: "scm.note_aria",
        source: "Note on {path} line {line}",
    },
    Message {
        id: "scm.reading_branches",
        source: "Reading branches…",
    },
    Message {
        id: "scm.reading_repo",
        source: "Reading the repository…",
    },
    Message {
        id: "scm.refresh",
        source: "Refresh",
    },
    Message {
        id: "scm.refresh_panel",
        source: "Refresh Source Control",
    },
    Message {
        id: "scm.retry",
        source: "Retry",
    },
    Message {
        id: "scm.review_notes",
        source: "Review notes",
    },
    Message {
        id: "scm.review_notes_upper",
        source: "REVIEW NOTES",
    },
    Message {
        id: "scm.scope.clear",
        source: "Show all changes",
    },
    Message {
        id: "scm.scope.commit",
        source: "{n} commit",
    },
    Message {
        id: "scm.scope.commits",
        source: "{n} commits",
    },
    Message {
        id: "scm.scope.commits_branch",
        source: "Commits on this branch",
    },
    Message {
        id: "scm.scope.commits_recent",
        source: "Recent commits",
    },
    Message {
        id: "scm.scope.compare_to",
        source: "Compare to {ref}",
    },
    Message {
        id: "scm.scope.empty",
        source: "No commits yet",
    },
    Message {
        id: "scm.scope.failed",
        source: "Could not read the files of this scope",
    },
    Message {
        id: "scm.scope.file",
        source: "{n} file",
    },
    Message {
        id: "scm.scope.files",
        source: "{n} files",
    },
    Message {
        id: "scm.scope.hint",
        source: "Shift-click a second commit to list a range",
    },
    Message {
        id: "scm.scope.lines",
        source: "+{added} −{removed}",
    },
    Message {
        id: "scm.scope.loading",
        source: "Loading commits…",
    },
    Message {
        id: "scm.scope.menu",
        source: "Change scope",
    },
    Message {
        id: "scm.scope.no_files",
        source: "No files changed in this scope",
    },
    Message {
        id: "scm.scope.none",
        source: "None",
    },
    Message {
        id: "scm.scope.older",
        source: "Older commits in History",
    },
    Message {
        id: "scm.scope.pick",
        source: "Choose which changes to list",
    },
    Message {
        id: "scm.scope.reading",
        source: "Reading the files of this scope…",
    },
    Message {
        id: "scm.scope.section_commit",
        source: "In this commit",
    },
    Message {
        id: "scm.scope.section_range",
        source: "In these commits",
    },
    Message {
        id: "scm.scope.title.all",
        source: "All changes",
    },
    Message {
        id: "scm.scope.title.last",
        source: "Last commit",
    },
    Message {
        id: "scm.scope.title.uncommitted",
        source: "Uncommitted",
    },
    Message {
        id: "scm.send_n",
        source: "Send ({n})",
    },
    Message {
        id: "scm.send_notes",
        source: "Send notes to the agent",
    },
    Message {
        id: "scm.sent",
        source: "Sent",
    },
    Message {
        id: "scm.sent_tag",
        source: "Sent · ",
    },
    Message {
        id: "scm.show_flat",
        source: "Show files as a flat list",
    },
    Message {
        id: "scm.show_tree",
        source: "Show files as a tree",
    },
    Message {
        id: "scm.stage_resolved",
        source: "Stage the resolved file",
    },
    Message {
        id: "scm.tab.files",
        source: "Explorer",
    },
    Message {
        id: "scm.tab.notes",
        source: "Notes",
    },
    Message {
        id: "scm.tab.plugins",
        source: "Plugins",
    },
    Message {
        id: "scm.tab.search",
        source: "Search",
    },
    Message {
        id: "scm.tab.source_control",
        source: "Source Control",
    },
    Message {
        id: "scm.tab.source_control_key",
        source: "Source Control ({key}G)",
    },
    Message {
        id: "scm.up_to_date",
        source: "Up to date with",
    },
    Message {
        id: "scm.use_default_branch",
        source: "Use the default branch",
    },
    Message {
        id: "scm.whole_file",
        source: "Show the whole file",
    },
    Message {
        id: "scm.wrap_lines",
        source: "Wrap long lines",
    },
    Message {
        id: "settings.100_to_900_400_is_regular",
        source: "100 to 900. 400 is regular.",
    },
    Message {
        id: "settings.a_font_size_multiplier_pixels_from_8_up_or_auto",
        source: "A font size multiplier, pixels from 8 up, or Auto.",
    },
    Message {
        id: "settings.a_program_to_run_or_an_https_address",
        source: "A program to run or an https:// address.",
    },
    Message {
        id: "settings.a_schedule_starts_a_prompt_in_the_folder_you_pick",
        source: "A schedule starts a prompt in the folder you pick. Missed runs follow the catch-up rule, and every run is kept in the history.",
    },
    Message {
        id: "settings.about",
        source: "About",
    },
    Message {
        id: "settings.account_default",
        source: "Account default",
    },
    Message {
        id: "settings.account_profile_form",
        source: "Account profile form",
    },
    Message {
        id: "settings.accounts",
        source: "Accounts",
    },
    Message {
        id: "settings.action_automation_name",
        source: "{action} automation {name}",
    },
    Message {
        id: "settings.action_mcp_server_name",
        source: "{action} MCP server {name}",
    },
    Message {
        id: "settings.action_plugin_id",
        source: "{action} plugin {id}",
    },
    Message {
        id: "settings.active",
        source: "Active",
    },
    Message {
        id: "settings.active_2",
        source: "active",
    },
    Message {
        id: "settings.active_just_now",
        source: "active just now",
    },
    Message {
        id: "settings.active_profile_active_switching_applies_its_keys_base_url_and_de",
        source: "Active profile: {active}. Switching applies its keys, base URL and default model through the provider config.",
    },
    Message {
        id: "settings.active_project_name",
        source: "Active project: {name}",
    },
    Message {
        id: "settings.add",
        source: "Add",
    },
    Message {
        id: "settings.add_a_local_command_or_a_url_to_give_agents_extra_tools",
        source: "Add a local command or a URL to give agents extra tools.",
    },
    Message {
        id: "settings.add_mcp_server",
        source: "Add MCP server",
    },
    Message {
        id: "settings.add_or_edit_a_provider_profile",
        source: "Add or edit a provider profile.",
    },
    Message {
        id: "settings.add_plugin",
        source: "+ Add plugin",
    },
    Message {
        id: "settings.add_server",
        source: "Add server",
    },
    Message {
        id: "settings.add_shortcut_for_name",
        source: "Add shortcut for {name}",
    },
    Message {
        id: "settings.adds_an_inbox_entry_and_shows_a_banner_when_desktop_notification",
        source: "Adds an inbox entry and shows a banner when desktop notifications are on.",
    },
    Message {
        id: "settings.advanced",
        source: "Advanced",
    },
    Message {
        id: "settings.advertise_this_computer_on_the_local_network_so_the_app_and_cli_can_fi",
        source: "Advertise this computer on the local network so the app and CLI can find it.",
    },
    Message {
        id: "settings.after_a_rate_or_usage_limit_move_to_the_next_provider",
        source: "After a rate or usage limit, move to the next provider profile. Needs two or more profiles.",
    },
    Message {
        id: "settings.agent",
        source: "Agent",
    },
    Message {
        id: "settings.agent_complete",
        source: "Agent complete",
    },
    Message {
        id: "settings.agent_complete_sound",
        source: "Agent complete sound",
    },
    Message {
        id: "settings.agent_effort_hint",
        source: "How much the model reasons before it answers.",
    },
    Message {
        id: "settings.agent_mobile_emulator_control",
        source: "Agent mobile emulator control",
    },
    Message {
        id: "settings.agent_mode_prevents_idle_sleep_while_agents_work_keep_the_lid_op",
        source: "Agent mode prevents idle sleep while agents work. Keep the lid open.",
    },
    Message {
        id: "settings.agent_model_hint",
        source: "Provider and model that new chats start with.",
    },
    Message {
        id: "settings.agents",
        source: "Agents",
    },
    Message {
        id: "settings.all_plugins_total",
        source: "All plugins · {total}",
    },
    Message {
        id: "settings.allow_clipboard_writes_osc_52",
        source: "Allow clipboard writes (OSC 52)",
    },
    Message {
        id: "settings.allow_this_workspace_s_settings_hooks_and_mcp_servers_to_run",
        source: "Allow this workspace's settings, hooks and MCP servers to run.",
    },
    Message {
        id: "settings.always",
        source: "Always",
    },
    Message {
        id: "settings.android_apk",
        source: "Android APK",
    },
    Message {
        id: "settings.ansi_colours_used_by_terminal_programs",
        source: "ANSI colours used by terminal programs.",
    },
    Message {
        id: "settings.api_keys",
        source: "API keys",
    },
    Message {
        id: "settings.api_keys_files",
        source: "Stored in environment variables and owner-only files. Tokens saved under Integrations use the OS credential store when one is available.",
    },
    Message {
        id: "settings.api_keys_keychain",
        source: "Tokens saved under Integrations are in the OS credential store; provider keys stay in the environment and owner-only files until you move them.",
    },
    Message {
        id: "settings.app",
        source: "App",
    },
    Message {
        id: "settings.app_store",
        source: "App Store",
    },
    Message {
        id: "settings.app_version_build_platform_and_release_channel",
        source: "App version, build platform and release channel.",
    },
    Message {
        id: "settings.appearance",
        source: "Appearance",
    },
    Message {
        id: "settings.applies_to_editors_and_diffs_empty_follows_the_terminal_font",
        source: "Applies to editors and diffs. Empty follows the terminal font.",
    },
    Message {
        id: "settings.applies_to_new_bash_zsh_and_fish_sessions_in_this",
        source: "Applies to new Bash, zsh and fish sessions in this workspace.",
    },
    Message {
        id: "settings.apply",
        source: "Apply",
    },
    Message {
        id: "settings.approval_needed",
        source: "Approval needed",
    },
    Message {
        id: "settings.approval_policy",
        source: "Approval policy",
    },
    Message {
        id: "settings.arguments",
        source: "Arguments",
    },
    Message {
        id: "settings.ask",
        source: "Ask",
    },
    Message {
        id: "settings.auto",
        source: "Auto",
    },
    Message {
        id: "settings.auto_detects_the_macos_keyboard_layout_off_keeps_option",
        source: "Auto detects the macOS keyboard layout. Off keeps Option for special characters.",
    },
    Message {
        id: "settings.auto_keeps_existing_line_endings_lf_or_crlf_rewrites_them_on_save",
        source: "Auto keeps existing line endings; LF or CRLF rewrites them on save.",
    },
    Message {
        id: "settings.auto_save_delay",
        source: "Auto save delay",
    },
    Message {
        id: "settings.auto_tries_webgl_with_dom_fallback_for_unsupported_or",
        source: "Auto tries WebGL, with DOM fallback for unsupported or risky renderers.",
    },
    Message {
        id: "settings.automatic",
        source: "Automatic",
    },
    Message {
        id: "settings.automations",
        source: "Automations",
    },
    Message {
        id: "settings.back_to_app",
        source: "Back to app",
    },
    Message {
        id: "settings.backend_available",
        source: "available",
    },
    Message {
        id: "settings.backend_missing",
        source: "helper not found",
    },
    Message {
        id: "settings.background_job_done",
        source: "Background job done",
    },
    Message {
        id: "settings.balances_readability_with_your_terminal_theme",
        source: "Balances readability with your terminal theme. Recommended.",
    },
    Message {
        id: "settings.base_branch_setup_script_and_extra_files_for_new_worktrees",
        source: "Base branch, setup script and extra files for new worktrees.",
    },
    Message {
        id: "settings.base_url",
        source: "Base URL",
    },
    Message {
        id: "settings.bell_notifications_and_scrollback_size",
        source: "Bell notifications and scrollback size.",
    },
    Message {
        id: "settings.bold_text_in_bright_colors",
        source: "Bold text in bright colors",
    },
    Message {
        id: "settings.branch",
        source: "Branch",
    },
    Message {
        id: "settings.branch_or_ref_new_worktrees_start_from_empty_asks_git",
        source: "Branch or ref new worktrees start from; empty asks Git.",
    },
    Message {
        id: "settings.browser_cookies_count",
        source: "{n, plural, one {# imported cookie stored} other {# imported cookies stored}}",
    },
    Message {
        id: "settings.browser_cookies_desc",
        source: "Import logins into Default so agents can use sites you are signed in to. Reads cookies.txt, JSON exports and Chromium profile exports.",
    },
    Message {
        id: "settings.browser_cookies_forget",
        source: "Forget imported",
    },
    Message {
        id: "settings.browser_cookies_path",
        source: "Path to a cookie file",
    },
    Message {
        id: "settings.browser_copy_prompt_starter",
        source: "Copy prompt starter",
    },
    Message {
        id: "settings.browser_open_in_lumen",
        source: "Open in Lumen",
    },
    Message {
        id: "settings.browser_open_in_this_computer",
        source: "Open in this computer's browser",
    },
    Message {
        id: "settings.browser_profiles_stay_local",
        source: "Passwords, cookies and extensions live in this computer's browser profiles and stay local.",
    },
    Message {
        id: "settings.browser_same_tab",
        source: "Same tab",
    },
    Message {
        id: "settings.browser_share_default_profile",
        source: "Share the Default profile",
    },
    Message {
        id: "settings.browser_split_beside_pane",
        source: "Split beside the current pane",
    },
    Message {
        id: "settings.browser_tools_rechecked",
        source: "Browser tools re-checked",
    },
    Message {
        id: "settings.build",
        source: "Build",
    },
    Message {
        id: "settings.build_build",
        source: "{os} · {arch} · {build} build",
    },
    Message {
        id: "settings.built_in_palette_or_a_custom_json_theme_from_the_themes_folder",
        source: "Built-in palette or a custom JSON theme from the themes folder.",
    },
    Message {
        id: "settings.by_language",
        source: "By language",
    },
    Message {
        id: "settings.cancel",
        source: "Cancel",
    },
    Message {
        id: "settings.cancel_recording_for_name",
        source: "Cancel recording for {name}",
    },
    Message {
        id: "settings.certificate_authority",
        source: "Local certificate authority",
    },
    Message {
        id: "settings.certificate_fingerprint",
        source: "Certificate fingerprint (SHA-256)",
    },
    Message {
        id: "settings.change",
        source: "Change",
    },
    Message {
        id: "settings.change_shortcut_for_name_shortcut",
        source: "Change shortcut for {name}: {shortcut}",
    },
    Message {
        id: "settings.changed_since_trusted",
        source: "Changed since trusted",
    },
    Message {
        id: "settings.chat_agent",
        source: "Chat & agent",
    },
    Message {
        id: "settings.check",
        source: "Check",
    },
    Message {
        id: "settings.check_for_app_updates_and_install_a_newer_version",
        source: "Check for app updates and install a newer version.",
    },
    Message {
        id: "settings.check_for_updates",
        source: "Check for updates",
    },
    Message {
        id: "settings.check_now",
        source: "Check now",
    },
    Message {
        id: "settings.check_the_configured_release_feed_for_a_newer_version",
        source: "Check the configured release feed for a newer version.",
    },
    Message {
        id: "settings.check_which_tools_lumen_relies_on_are_installed",
        source: "Check which tools Lumen relies on are installed.",
    },
    Message {
        id: "settings.checked",
        source: "Checked",
    },
    Message {
        id: "settings.checking",
        source: "Checking…",
    },
    Message {
        id: "settings.checking_2",
        source: "Checking",
    },
    Message {
        id: "settings.checking_for_updates",
        source: "Checking for updates…",
    },
    Message {
        id: "settings.checkpoint",
        source: "Checkpoint",
    },
    Message {
        id: "settings.choose_what_lumen_opens_for_new_local_terminal_panes",
        source: "Choose what Lumen opens for new local terminal panes.",
    },
    Message {
        id: "settings.clear",
        source: "Clear",
    },
    Message {
        id: "settings.clear_data",
        source: "Clear data",
    },
    Message {
        id: "settings.clear_notifications",
        source: "Clear notifications",
    },
    Message {
        id: "settings.clear_recent_files",
        source: "Clear recent files",
    },
    Message {
        id: "settings.clear_search",
        source: "Clear search",
    },
    Message {
        id: "settings.clear_session_history",
        source: "Clear session history",
    },
    Message {
        id: "settings.click_a_shortcut_to_rebind_it_or_edit_file_directly",
        source: "Click a shortcut to rebind it, or edit {file} directly.",
    },
    Message {
        id: "settings.close_settings",
        source: "Close settings",
    },
    Message {
        id: "settings.collapse_unchanged_lines",
        source: "Collapse unchanged lines",
    },
    Message {
        id: "settings.color_contrast",
        source: "Color contrast",
    },
    Message {
        id: "settings.color_scheme",
        source: "Color scheme",
    },
    Message {
        id: "settings.colour_scheme_file_path",
        source: "Colour-scheme file path",
    },
    Message {
        id: "settings.colour_theme",
        source: "Colour theme",
    },
    Message {
        id: "settings.comfortable",
        source: "Comfortable",
    },
    Message {
        id: "settings.comma_or_newline_separated_keys_only_the_count_is_shown_after_sa",
        source: "Comma or newline separated keys. Only the count is shown after saving.",
    },
    Message {
        id: "settings.comma_separated_globs_of_extra_files_copied_into_new_worktrees",
        source: "Comma-separated globs of extra files copied into new worktrees.",
    },
    Message {
        id: "settings.command_or_url",
        source: "Command or URL",
    },
    Message {
        id: "settings.commands_in_lumen_hooks_json_run_on_events_only_after_you_trust",
        source: "Commands in .lumen/hooks.json run on events only after you trust them.",
    },
    Message {
        id: "settings.compact",
        source: "Compact",
    },
    Message {
        id: "settings.configure_mobile_emulator_support_for_lumen_and_coding_agents",
        source: "Configure mobile emulator support for Lumen and coding agents.",
    },
    Message {
        id: "settings.configure_mobile_emulator_support_pair_this_web_client",
        source: "Configure mobile emulator support. Pair this web client with a Lumen server first to run emulators.",
    },
    Message {
        id: "settings.configured_configured_enabled_enabled",
        source: "{configured} configured · {enabled} enabled",
    },
    Message {
        id: "settings.confirm",
        source: "Confirm",
    },
    Message {
        id: "settings.connection",
        source: "Connection",
    },
    Message {
        id: "settings.copy",
        source: "Copy",
    },
    Message {
        id: "settings.copy_from_android_to_this_computer",
        source: "Copy from Android to this computer",
    },
    Message {
        id: "settings.copy_on_select",
        source: "Copy on select",
    },
    Message {
        id: "settings.copy_selected_terminal_text_as_soon_as_the_mouse_is_released",
        source: "Copy selected terminal text as soon as the mouse is released.",
    },
    Message {
        id: "settings.copy_selected_text_in_terminals_as_soon_as_you_release",
        source: "Copy selected text in terminals as soon as you release the mouse.",
    },
    Message {
        id: "settings.copy_version_info",
        source: "Copy version info",
    },
    Message {
        id: "settings.crlf",
        source: "CRLF",
    },
    Message {
        id: "settings.custom",
        source: "Custom",
    },
    Message {
        id: "settings.custom_shell",
        source: "Custom shell",
    },
    Message {
        id: "settings.customize_shortcuts",
        source: "Customize shortcuts",
    },
    Message {
        id: "settings.dark",
        source: "Dark",
    },
    Message {
        id: "settings.dark_or_light_workspace_palette",
        source: "Dark or light workspace palette.",
    },
    Message {
        id: "settings.data",
        source: "Data",
    },
    Message {
        id: "settings.data_directory",
        source: "Data directory",
    },
    Message {
        id: "settings.decrease_auto_save_delay",
        source: "Decrease auto save delay",
    },
    Message {
        id: "settings.decrease_font_size",
        source: "Decrease font size",
    },
    Message {
        id: "settings.decrease_font_weight",
        source: "Decrease font weight",
    },
    Message {
        id: "settings.decrease_line_height",
        source: "Decrease line height",
    },
    Message {
        id: "settings.default",
        source: "Default",
    },
    Message {
        id: "settings.default_base_branch",
        source: "Default base branch",
    },
    Message {
        id: "settings.default_diff_view",
        source: "Default diff view",
    },
    Message {
        id: "settings.default_indentation",
        source: "Default indentation",
    },
    Message {
        id: "settings.default_markdown_view",
        source: "Default Markdown view",
    },
    Message {
        id: "settings.default_model",
        source: "Default model",
    },
    Message {
        id: "settings.defaults",
        source: "Defaults",
    },
    Message {
        id: "settings.delete_history_and_trust_data_from_this_computer",
        source: "Delete history and trust data from this computer.",
    },
    Message {
        id: "settings.delete_old_workspaces_after_reviewing_unsaved_work_first",
        source: "Delete old workspaces after reviewing unsaved work first.",
    },
    Message {
        id: "settings.delete_workspaces_you_pick_lumen_rechecks_unsaved_work_first",
        source: "Pick workspaces to remove; Lumen checks for unsaved work first.",
    },
    Message {
        id: "settings.deletes_every_session_and_leaves_one_empty_one",
        source: "Deletes every session and leaves one empty one.",
    },
    Message {
        id: "settings.delivery",
        source: "Delivery",
    },
    Message {
        id: "settings.density",
        source: "Density",
    },
    Message {
        id: "settings.deny",
        source: "Deny",
    },
    Message {
        id: "settings.desktop_notifications",
        source: "Desktop notifications",
    },
    Message {
        id: "settings.desktop_notifications_when_turns_or_agents_finish",
        source: "Desktop notifications when turns or agents finish.",
    },
    Message {
        id: "settings.detect_again",
        source: "Detect again",
    },
    Message {
        id: "settings.diagnostics",
        source: "Diagnostics",
    },
    Message {
        id: "settings.dictation_backend_language_and_model",
        source: "Dictation backend, language and model.",
    },
    Message {
        id: "settings.dictation_backends",
        source: "Detected backends",
    },
    Message {
        id: "settings.dictation_default_model",
        source: "whisper-1",
    },
    Message {
        id: "settings.dictation_endpoint",
        source: "Transcription endpoint",
    },
    Message {
        id: "settings.dictation_endpoint_desc",
        source: "OpenAI-compatible /audio/transcriptions URL. Empty derives it from the active provider.",
    },
    Message {
        id: "settings.dictation_endpoint_no_key",
        source: "Transcription endpoint: {endpoint} · no provider key configured",
    },
    Message {
        id: "settings.dictation_endpoint_placeholder",
        source: "Provider default",
    },
    Message {
        id: "settings.dictation_endpoint_problem",
        source: "Transcription endpoint: {problem}",
    },
    Message {
        id: "settings.dictation_endpoint_ready",
        source: "Transcription endpoint: {endpoint} · provider key ready",
    },
    Message {
        id: "settings.dictation_engine",
        source: "Dictation engine",
    },
    Message {
        id: "settings.dictation_engine_auto",
        source: "Auto",
    },
    Message {
        id: "settings.dictation_engine_desc",
        source: "Automatic prefers local Whisper when it is ready, then the configured endpoint.",
    },
    Message {
        id: "settings.dictation_engine_endpoint",
        source: "Endpoint",
    },
    Message {
        id: "settings.dictation_engine_local",
        source: "Local Whisper",
    },
    Message {
        id: "settings.dictation_lang_auto",
        source: "Detect automatically",
    },
    Message {
        id: "settings.dictation_lang_de",
        source: "German",
    },
    Message {
        id: "settings.dictation_lang_en",
        source: "English",
    },
    Message {
        id: "settings.dictation_lang_es",
        source: "Spanish",
    },
    Message {
        id: "settings.dictation_lang_fr",
        source: "French",
    },
    Message {
        id: "settings.dictation_lang_ja",
        source: "Japanese",
    },
    Message {
        id: "settings.dictation_lang_ko",
        source: "Korean",
    },
    Message {
        id: "settings.dictation_lang_zh",
        source: "Chinese",
    },
    Message {
        id: "settings.dictation_language",
        source: "Dictation language",
    },
    Message {
        id: "settings.dictation_language_desc",
        source: "Language hint for the transcriber; automatic lets the model detect it.",
    },
    Message {
        id: "settings.dictation_local_model_missing",
        source: "Local Whisper: {bin} found; model file not found at {path}",
    },
    Message {
        id: "settings.dictation_local_no_model",
        source: "Local Whisper: {bin} found; set the model path below",
    },
    Message {
        id: "settings.dictation_local_none",
        source: "Local Whisper: whisper-cli not found. Install whisper.cpp to transcribe on this machine.",
    },
    Message {
        id: "settings.dictation_local_ready",
        source: "Local Whisper: {bin} ready with {model}",
    },
    Message {
        id: "settings.dictation_model",
        source: "Transcription model",
    },
    Message {
        id: "settings.dictation_model_desc",
        source: "Model name sent to the endpoint; whisper-1 when empty.",
    },
    Message {
        id: "settings.dictation_model_placeholder",
        source: "whisper-1",
    },
    Message {
        id: "settings.dictation_not_checked",
        source: "Not checked yet. Open this pane or press Detect again.",
    },
    Message {
        id: "settings.dictation_permission_note",
        source: "Microphone access is asked the first time a recorder starts. If the system blocks it, allow Lumen and the recorder or terminal app in system privacy settings.",
    },
    Message {
        id: "settings.dictation_privacy_note",
        source: "Audio is recorded to a temporary WAV and removed after transcription. Local Whisper keeps it on this machine; the endpoint uploads the clip to the configured server with your provider key.",
    },
    Message {
        id: "settings.dictation_privacy_title",
        source: "Dictation privacy",
    },
    Message {
        id: "settings.dictation_recorders_arg0",
        source: "Microphone recorder: {names}",
    },
    Message {
        id: "settings.dictation_recorders_none",
        source: "Microphone recorder: none found. Install ffmpeg or sox.",
    },
    Message {
        id: "settings.dictation_silence_stop",
        source: "Stop after silence",
    },
    Message {
        id: "settings.dictation_silence_stop_desc",
        source: "End a recording after about a second of silence once speech was heard. Hold-to-talk still ends on key release.",
    },
    Message {
        id: "settings.dictation_whisper_model",
        source: "Whisper model path",
    },
    Message {
        id: "settings.dictation_whisper_model_desc",
        source: "Path to a whisper.cpp ggml model file, such as ggml-base.bin.",
    },
    Message {
        id: "settings.dictation_whisper_model_placeholder",
        source: "Path to ggml model",
    },
    Message {
        id: "settings.diffs",
        source: "Diffs",
    },
    Message {
        id: "settings.dim",
        source: "Dim",
    },
    Message {
        id: "settings.dir_size",
        source: "{dir} · {size}",
    },
    Message {
        id: "settings.disable",
        source: "Disable",
    },
    Message {
        id: "settings.disabled",
        source: "disabled",
    },
    Message {
        id: "settings.disabled_2",
        source: "Disabled",
    },
    Message {
        id: "settings.disabled_every_keystroke_waits_for_the_remote_host_to",
        source: "Disabled. Every keystroke waits for the remote host to echo it.",
    },
    Message {
        id: "settings.discovered_discovered_active_active",
        source: "{discovered} discovered · {active} active",
    },
    Message {
        id: "settings.discrete_wheel_reports_for_full_screen_terminal_apps",
        source: "Discrete wheel reports for full-screen terminal apps.",
    },
    Message {
        id: "settings.display_sixel_iterm2_iip_and_kitty_graphics_in_terminals",
        source: "Display SIXEL, iTerm2 (IIP) and Kitty graphics in terminals.",
    },
    Message {
        id: "settings.do_not_disturb",
        source: "Do not disturb",
    },
    Message {
        id: "settings.dotenv_file",
        source: "Dotenv file",
    },
    Message {
        id: "settings.dotenv_state",
        source: "{path} — {state}",
    },
    Message {
        id: "settings.drop_um_uh_and_er_from_english_dictation_before_it",
        source: "Drop “um”, “uh” and “er” from English dictation before it reaches the message box.",
    },
    Message {
        id: "settings.edit",
        source: "Edit",
    },
    Message {
        id: "settings.edit_account_profile_name",
        source: "Edit account profile {name}",
    },
    Message {
        id: "settings.edit_mcp_server",
        source: "Edit MCP server",
    },
    Message {
        id: "settings.edit_mcp_server_name",
        source: "Edit MCP server {name}",
    },
    Message {
        id: "settings.editing",
        source: "Editing",
    },
    Message {
        id: "settings.editing_id",
        source: "Editing {id}",
    },
    Message {
        id: "settings.editing_keys_are_stored_only_in_the_private_provider_config_file",
        source: "{editing}. Keys are stored only in the private provider config file.",
    },
    Message {
        id: "settings.editor",
        source: "Editor",
    },
    Message {
        id: "settings.editor_font_family",
        source: "Editor font family",
    },
    Message {
        id: "settings.editor_font_ligatures",
        source: "Editor font ligatures",
    },
    Message {
        id: "settings.editor_font_size",
        source: "Editor font size",
    },
    Message {
        id: "settings.editor_font_weight",
        source: "Editor font weight",
    },
    Message {
        id: "settings.editor_inline_blame",
        source: "Inline git blame",
    },
    Message {
        id: "settings.editor_inline_blame_desc",
        source: "Show the last commit author and summary beside each line",
    },
    Message {
        id: "settings.editor_keybindings",
        source: "Editor keybindings",
    },
    Message {
        id: "settings.editor_line_height",
        source: "Editor line height",
    },
    Message {
        id: "settings.editor_minimap",
        source: "Show minimap",
    },
    Message {
        id: "settings.editor_minimap_desc",
        source: "Draw a compressed overview of the file beside the editor",
    },
    Message {
        id: "settings.ember",
        source: "Ember",
    },
    Message {
        id: "settings.empties_the_notification_inbox",
        source: "Empties the notification inbox.",
    },
    Message {
        id: "settings.enable",
        source: "Enable",
    },
    Message {
        id: "settings.enable_mobile_emulator",
        source: "Enable mobile emulator",
    },
    Message {
        id: "settings.enabled",
        source: "enabled",
    },
    Message {
        id: "settings.end_non_empty_files_with_a_line_break_when_you_save_off",
        source: "End non-empty files with a line break when you save. Off by default.",
    },
    Message {
        id: "settings.enter_a_name_on_path_or_an_executable_path_lumen",
        source: "Enter a name on PATH or an executable path. Lumen launches a login shell.",
    },
    Message {
        id: "settings.env_config_toml",
        source: ".env*, config/*.toml",
    },
    Message {
        id: "settings.environment_doctor",
        source: "Environment doctor",
    },
    Message {
        id: "settings.environment_or_headers",
        source: "Environment or headers",
    },
    Message {
        id: "settings.environment_variables",
        source: "Environment variables",
    },
    Message {
        id: "settings.errors",
        source: "Errors",
    },
    Message {
        id: "settings.events",
        source: "Events",
    },
    Message {
        id: "settings.every_emulator_tab",
        source: "Every emulator tab",
    },
    Message {
        id: "settings.export",
        source: "Export",
    },
    Message {
        id: "settings.export_keybindings_to_file",
        source: "Export keybindings to keybindings-export.json and copy its path",
    },
    Message {
        id: "settings.extra_multiplier_while_scrolling_with_a_modifier_key",
        source: "Extra multiplier while scrolling with a modifier key.",
    },
    Message {
        id: "settings.fast",
        source: "Fast",
    },
    Message {
        id: "settings.files",
        source: "files",
    },
    Message {
        id: "settings.files_diffs_and_the_open_file_on_the_right",
        source: "Files, diffs and the open file on the right.",
    },
    Message {
        id: "settings.fish_nu_or_bin_zsh",
        source: "fish, nu, or /bin/zsh",
    },
    Message {
        id: "settings.focus_follows_mouse",
        source: "Focus follows mouse",
    },
    Message {
        id: "settings.font_line_height_palette_and_imported_colour_schemes",
        source: "Font, line height, palette and imported colour schemes.",
    },
    Message {
        id: "settings.forget_workspace_trust",
        source: "Forget workspace trust",
    },
    Message {
        id: "settings.forgets_recent_files_and_workspaces",
        source: "Forgets recent files and workspaces.",
    },
    Message {
        id: "settings.format_on_save",
        source: "Format on save",
    },
    Message {
        id: "settings.found",
        source: "Found",
    },
    Message {
        id: "settings.found_total",
        source: "{found} / {total}",
    },
    Message {
        id: "settings.full",
        source: "Full",
    },
    Message {
        id: "settings.general",
        source: "General",
    },
    Message {
        id: "settings.general.auto_save",
        source: "Auto save",
    },
    Message {
        id: "settings.general.auto_save_desc",
        source: "Save edits after a short pause.",
    },
    Message {
        id: "settings.general.confirm_close_pinned",
        source: "Closing a pinned tab",
    },
    Message {
        id: "settings.general.confirm_close_running",
        source: "Closing a running chat or terminal",
    },
    Message {
        id: "settings.general.confirm_close_running_desc",
        source: "Ask before stopping an agent or command that is still running.",
    },
    Message {
        id: "settings.general.confirm_delete_automation",
        source: "Deleting an automation",
    },
    Message {
        id: "settings.general.confirm_delete_workspace",
        source: "Deleting a workspace",
    },
    Message {
        id: "settings.general.confirmations",
        source: "Confirmations",
    },
    Message {
        id: "settings.general.editor_link",
        source: "Editor and diffs",
    },
    Message {
        id: "settings.general.editor_link_desc",
        source: "Font size, wrapping, keybindings and formatting",
    },
    Message {
        id: "settings.general.interface",
        source: "Interface",
    },
    Message {
        id: "settings.general.no_apps",
        source: "No apps added",
    },
    Message {
        id: "settings.general.open_in",
        source: "Open in",
    },
    Message {
        id: "settings.general.open_in_desc",
        source: "Apps in a workspace’s Open in menu",
    },
    Message {
        id: "settings.general.preview_tabs",
        source: "Preview tabs",
    },
    Message {
        id: "settings.general.preview_tabs_desc",
        source: "Single-click to reuse a preview tab until you edit or pin it.",
    },
    Message {
        id: "settings.general.tab_order",
        source: "Tab order",
    },
    Message {
        id: "settings.general.tab_order_desc",
        source: "Cycle through tabs by last use or by position.",
    },
    Message {
        id: "settings.general.tabs",
        source: "Tabs",
    },
    Message {
        id: "settings.general.workspace_folder",
        source: "Workspace folder",
    },
    Message {
        id: "settings.general.workspaces",
        source: "Workspaces",
    },
    Message {
        id: "settings.general.worktree_sources",
        source: "Worktrees from other tools",
    },
    Message {
        id: "settings.general.worktree_sources_desc",
        source: "Claude Code, GSD and other locations",
    },
    Message {
        id: "settings.generate_a_qr_code_then_scan_it_with_lumen_mobile_the",
        source: "Generate a QR code, then scan it with Lumen Mobile. The phone must be on this Wi-Fi or reachable over Tailscale.",
    },
    Message {
        id: "settings.generate_qr_code",
        source: "Generate QR code",
    },
    Message {
        id: "settings.git",
        source: "Git",
    },
    Message {
        id: "settings.git_author_name_and_email_from_your_configuration",
        source: "Git author name and email from your configuration.",
    },
    Message {
        id: "settings.git_identity",
        source: "Git identity",
    },
    Message {
        id: "settings.give_the_inspector_more_room_next_to_the_chat",
        source: "Give the inspector more room next to the chat.",
    },
    Message {
        id: "settings.gpu_acceleration",
        source: "GPU acceleration",
    },
    Message {
        id: "settings.hidden_more_keep_typing_to_narrow",
        source: "{hidden} more · keep typing to narrow",
    },
    Message {
        id: "settings.hooks_and_mcp_servers_must_be_trusted_again_in_every_workspace",
        source: "Hooks and MCP servers must be trusted again in every workspace.",
    },
    Message {
        id: "settings.hovering_a_terminal_pane_activates_it_without_a_click",
        source: "Hovering a terminal pane activates it without a click.",
    },
    Message {
        id: "settings.how_automations_work",
        source: "How automations work",
    },
    Message {
        id: "settings.how_automations_work_2",
        source: "How Automations work",
    },
    Message {
        id: "settings.how_long_the_editor_waits_after_your_last_edit_before_saving_automatic",
        source: "How long the editor waits after your last edit before saving automatically.",
    },
    Message {
        id: "settings.how_markdown_files_open_in_the_viewer_the_header_toggle_still_switches",
        source: "How Markdown files open in the viewer. The header toggle still switches the open file.",
    },
    Message {
        id: "settings.how_much_the_model_thinks_before_it_answers",
        source: "How much the model thinks before it answers.",
    },
    Message {
        id: "settings.how_mutating_build_mode_tools_are_approved",
        source: "How mutating Build-mode tools are approved.",
    },
    Message {
        id: "settings.how_the_server_appears_in_tool_names",
        source: "How the server appears in tool names.",
    },
    Message {
        id: "settings.https_v1",
        source: "https://…/v1",
    },
    Message {
        id: "settings.identity",
        source: "Identity",
    },
    Message {
        id: "settings.image_previews_in_pane_headers",
        source: "Image previews in pane headers",
    },
    Message {
        id: "settings.import",
        source: "Import",
    },
    Message {
        id: "settings.import_colour_scheme",
        source: "Import colour scheme",
    },
    Message {
        id: "settings.import_keybindings_from_path",
        source: "Import keybindings from this keybindings.json path",
    },
    Message {
        id: "settings.include_globs",
        source: "Include globs",
    },
    Message {
        id: "settings.increase_auto_save_delay",
        source: "Increase auto save delay",
    },
    Message {
        id: "settings.increase_font_size",
        source: "Increase font size",
    },
    Message {
        id: "settings.increase_font_weight",
        source: "Increase font weight",
    },
    Message {
        id: "settings.increase_line_height",
        source: "Increase line height",
    },
    Message {
        id: "settings.inline_images",
        source: "Inline images",
    },
    Message {
        id: "settings.insert_final_newline",
        source: "Insert final newline",
    },
    Message {
        id: "settings.inspector",
        source: "Inspector",
    },
    Message {
        id: "settings.install_lumen_mobile_from_the_app_store_or_google_play",
        source: "Install Lumen Mobile from the App Store or Google Play",
    },
    Message {
        id: "settings.its_run_history_is_deleted_too",
        source: "Its run history is deleted too.",
    },
    Message {
        id: "settings.its_setup_script_runs_in_new_worktrees",
        source: "its setup script runs in new worktrees",
    },
    Message {
        id: "settings.jis_yen_to_backslash",
        source: "JIS Yen (¥) to Backslash (\\)",
    },
    Message {
        id: "settings.jump_to_the_latest_output_when_you_type_in_a_scrolled",
        source: "Jump to the latest output when you type in a scrolled-up terminal.",
    },
    Message {
        id: "settings.keep_at_phone_size_default",
        source: "Keep at phone size (default)",
    },
    Message {
        id: "settings.keep_computer_awake",
        source: "Keep computer awake",
    },
    Message {
        id: "settings.keep_the_automations_button_in_the_left_rail_the",
        source: "Keep the Automations button in the left rail. The Automations page stays in Settings.",
    },
    Message {
        id: "settings.keep_the_phone_size_to_avoid_reflowing_the_terminal",
        source: "Keep the phone size to avoid reflowing the terminal when you disconnect.",
    },
    Message {
        id: "settings.key_one_key_two",
        source: "key-one, key-two",
    },
    Message {
        id: "settings.key_storage",
        source: "API key storage",
    },
    Message {
        id: "settings.key_value_pairs_headers_for_a_url",
        source: "KEY=VALUE pairs (headers for a URL).",
    },
    Message {
        id: "settings.keybindings_path",
        source: "Path to a keybindings.json file",
    },
    Message {
        id: "settings.keyboard_shortcuts",
        source: "Keyboard shortcuts",
    },
    Message {
        id: "settings.language",
        source: "Language",
    },
    Message {
        id: "settings.language_of_the_app_system_follows_your_locale",
        source: "Language of the app. System follows your locale.",
    },
    Message {
        id: "settings.language_of_the_settings_page",
        source: "Language of the Settings page.",
    },
    Message {
        id: "settings.language_sleep_menu_bar_and_onboarding_for_this_app",
        source: "Language, sleep, menu bar and onboarding for this app.",
    },
    Message {
        id: "settings.last_seen_ago_ago",
        source: "last seen {ago} ago",
    },
    Message {
        id: "settings.layout",
        source: "Layout",
    },
    Message {
        id: "settings.layout_new_diffs_open_in_the_diff_header_toggle_still_switches_the_ope",
        source: "Layout new diffs open in. The diff header toggle still switches the open file.",
    },
    Message {
        id: "settings.leave_the_pane_as_it_is",
        source: "Leave the pane as it is",
    },
    Message {
        id: "settings.left",
        source: "Left",
    },
    Message {
        id: "settings.let_terminal_apps_write_to_your_clipboard_like_tmux_and",
        source: "Let terminal apps write to your clipboard, like tmux and nvim copy commands.",
    },
    Message {
        id: "settings.license",
        source: "License",
    },
    Message {
        id: "settings.light",
        source: "Light",
    },
    Message {
        id: "settings.limits_your_running_terminals_while_keeping_the_most",
        source: "Limits your running terminals while keeping the most recently used ones alive.",
    },
    Message {
        id: "settings.line_endings",
        source: "Line endings",
    },
    Message {
        id: "settings.listening_url",
        source: "Listening · {url}",
    },
    Message {
        id: "settings.local_discovery",
        source: "Local discovery",
    },
    Message {
        id: "settings.local_discovery_info",
        source: "Advertised as _lumen._tcp on local while the companion runs, so the phone app and CLI can find it.",
    },
    Message {
        id: "settings.local_discovery_missing",
        source: "No mDNS publisher found (dns-sd on macOS, avahi-publish-service on Linux).",
    },
    Message {
        id: "settings.local_discovery_not_advertised",
        source: "Not advertised: {error}",
    },
    Message {
        id: "settings.local_network",
        source: "Local network",
    },
    Message {
        id: "settings.local_network_serves_plain_http_use_it_on_a_network_you_trust",
        source: "Local network serves HTTPS with a certificate from this computer's local CA; install that certificate on the phone once.",
    },
    Message {
        id: "settings.local_time_the_do_not_disturb_schedule_ends",
        source: "Local time the do-not-disturb schedule ends.",
    },
    Message {
        id: "settings.local_time_the_do_not_disturb_schedule_starts",
        source: "Local time the do-not-disturb schedule starts.",
    },
    Message {
        id: "settings.lumen",
        source: "Lumen",
    },
    Message {
        id: "settings.lumen_is_up_to_date_newest_release_latest",
        source: "Lumen is up to date · newest release {latest}",
    },
    Message {
        id: "settings.lumen_mobile_apk_is_not_published_yet",
        source: "Lumen Mobile APK is not published yet",
    },
    Message {
        id: "settings.lumen_mobile_is_in_beta_pair_it_with_this_computer_to",
        source: "Lumen Mobile is in beta. Pair it with this computer to read sessions and answer approvals.",
    },
    Message {
        id: "settings.lumen_mobile_is_not_on_the_app_store_yet",
        source: "Lumen Mobile is not on the App Store yet",
    },
    Message {
        id: "settings.lumen_sends_no_telemetry_analytics_or_crash_reports",
        source: "Lumen sends no telemetry, analytics or crash reports.",
    },
    Message {
        id: "settings.machine_name",
        source: "Machine name",
    },
    Message {
        id: "settings.manage_sessions",
        source: "Manage sessions",
    },
    Message {
        id: "settings.markdown",
        source: "Markdown",
    },
    Message {
        id: "settings.match_terminal_palette_to_app_theme",
        source: "Match terminal palette to app theme",
    },
    Message {
        id: "settings.maximum_running_terminals",
        source: "Maximum running terminals",
    },
    Message {
        id: "settings.mcp_servers",
        source: "MCP servers",
    },
    Message {
        id: "settings.mcp_servers_configured_on_this_computer",
        source: "MCP servers configured on this computer.",
    },
    Message {
        id: "settings.mcp_servers_defined_in_this_workspace_s_mcp_json",
        source: "MCP servers defined in this workspace's .mcp.json.",
    },
    Message {
        id: "settings.mdns_service",
        source: "mDNS service",
    },
    Message {
        id: "settings.menu_bar",
        source: "Menu bar",
    },
    Message {
        id: "settings.menu_bar.hidden",
        source: "Hidden",
    },
    Message {
        id: "settings.menu_bar.in_window",
        source: "In window",
    },
    Message {
        id: "settings.menu_bar.native",
        source: "Native",
    },
    Message {
        id: "settings.menu_bar_mode_description",
        source: "Choose where the File, Edit, View, Go, Window and Help menus appear: the system menu bar (macOS), inside the window, or nowhere.",
    },
    Message {
        id: "settings.microphone_permission",
        source: "Microphone",
    },
    Message {
        id: "settings.microphone_permission_note",
        source: "Asked by the system the first time dictation starts; Lumen records through ffmpeg or sox.",
    },
    Message {
        id: "settings.midnight",
        source: "Midnight",
    },
    Message {
        id: "settings.missing",
        source: "missing",
    },
    Message {
        id: "settings.mobile",
        source: "Mobile",
    },
    Message {
        id: "settings.mobile_companion",
        source: "Mobile companion",
    },
    Message {
        id: "settings.mobile_emulator",
        source: "Mobile emulator",
    },
    Message {
        id: "settings.mobile_emulator_agent_control_hint",
        source: "Enables agents to use Android emulator tools through the Lumen CLI. Requires an installed Android SDK.",
    },
    Message {
        id: "settings.mode",
        source: "Mode",
    },
    Message {
        id: "settings.model",
        source: "Model",
    },
    Message {
        id: "settings.model_id_selected_when_this_profile_is_chosen",
        source: "Model id selected when this profile is chosen.",
    },
    Message {
        id: "settings.model_new_messages_are_sent_to",
        source: "Model new messages are sent to.",
    },
    Message {
        id: "settings.model_picker",
        source: "Model picker",
    },
    Message {
        id: "settings.model_reasoning_effort_mode_and_approval_for_new_chats",
        source: "Model, reasoning effort, mode and approval for new chats.",
    },
    Message {
        id: "settings.models",
        source: "Models",
    },
    Message {
        id: "settings.monospace_family_for_the_terminal_grid_missing_fonts_fall_back_t",
        source: "Monospace family for the terminal grid. Missing fonts fall back to the built-in face.",
    },
    Message {
        id: "settings.more_keep_typing_to_narrow",
        source: "more · keep typing to narrow",
    },
    Message {
        id: "settings.most_installed",
        source: "Most installed",
    },
    Message {
        id: "settings.move_to_secure_storage",
        source: "Move to secure storage",
    },
    Message {
        id: "settings.mute_a_workspace_from_its_repository_settings",
        source: "Mute a workspace from its Repository settings.",
    },
    Message {
        id: "settings.mute_notifications_and_inspect_files_copied_into_worktrees",
        source: "Mute notifications and inspect files copied into worktrees.",
    },
    Message {
        id: "settings.mute_this_workspace",
        source: "Mute this workspace",
    },
    Message {
        id: "settings.mute_while_focused",
        source: "Mute while focused",
    },
    Message {
        id: "settings.muted_workspaces",
        source: "Muted workspaces",
    },
    Message {
        id: "settings.my_mac",
        source: "My Mac",
    },
    Message {
        id: "settings.n_plural_one_changed_file_other_changed_files",
        source: "{n, plural, one {# changed file} other {# changed files}}",
    },
    Message {
        id: "settings.n_plural_one_finding_other_findings_cargo_check",
        source: "{n, plural, one {# finding} other {# findings}} · cargo check",
    },
    Message {
        id: "settings.n_plural_one_workspace_muted_other_workspaces_muted",
        source: "{n, plural, one {# workspace muted} other {# workspaces muted}}",
    },
    Message {
        id: "settings.n_plural_one_worktree_other_worktrees",
        source: "{n, plural, one {# worktree} other {# worktrees}}",
    },
    Message {
        id: "settings.n_plural_one_worktreeinclude_lists_path_copied_into_new_worktree",
        source: "{n, plural, one {.worktreeinclude lists # path copied into new worktrees} other {.worktreeinclude lists # paths copied into new worktrees}}",
    },
    Message {
        id: "settings.n_registered",
        source: "{n} registered",
    },
    Message {
        id: "settings.name",
        source: "Name",
    },
    Message {
        id: "settings.name_members_plural_one_repo_other_repos",
        source: "{name} · {members, plural, one {# repo} other {# repos}}",
    },
    Message {
        id: "settings.named_terminal_palette_for_background_text_and_the_sixteen_ansi",
        source: "Named terminal palette for background, text and the sixteen ANSI colours.",
    },
    Message {
        id: "settings.narrow_sidebar",
        source: "Narrow sidebar",
    },
    Message {
        id: "settings.network",
        source: "Network",
    },
    Message {
        id: "settings.network_access",
        source: "Network access",
    },
    Message {
        id: "settings.network_use",
        source: "Network use",
    },
    Message {
        id: "settings.new_blank",
        source: "New blank",
    },
    Message {
        id: "settings.new_code",
        source: "New code",
    },
    Message {
        id: "settings.new_profile",
        source: "New profile",
    },
    Message {
        id: "settings.next_colour_theme",
        source: "Next colour theme",
    },
    Message {
        id: "settings.next_profile",
        source: "Next profile",
    },
    Message {
        id: "settings.no_automations_yet",
        source: "No automations yet",
    },
    Message {
        id: "settings.no_desktop_notifications_from_this_workspace",
        source: "No desktop notifications from this workspace.",
    },
    Message {
        id: "settings.no_file",
        source: "No file",
    },
    Message {
        id: "settings.no_key_configured",
        source: "no key configured",
    },
    Message {
        id: "settings.no_lumen_hooks_json_in_this_workspace",
        source: "No .lumen/hooks.json in this workspace",
    },
    Message {
        id: "settings.no_lumen_repo_json_in_this_repository",
        source: "No .lumen/repo.json in this repository",
    },
    Message {
        id: "settings.no_mcp_json_in_this_workspace",
        source: "No mcp.json in this workspace",
    },
    Message {
        id: "settings.no_mcp_servers_configured",
        source: "No MCP servers configured",
    },
    Message {
        id: "settings.no_mcp_servers_on_this_computer",
        source: "No MCP servers on this computer",
    },
    Message {
        id: "settings.no_multi_repo_projects_yet",
        source: "No multi-repo projects yet",
    },
    Message {
        id: "settings.no_origin_remote",
        source: "No origin remote",
    },
    Message {
        id: "settings.no_phone_is_paired_yet",
        source: "No phone is paired yet.",
    },
    Message {
        id: "settings.no_plugins_found",
        source: "No plugins found",
    },
    Message {
        id: "settings.no_plugins_installed_yet",
        source: "No plugins installed yet",
    },
    Message {
        id: "settings.no_profiles_yet",
        source: "No profiles yet",
    },
    Message {
        id: "settings.no_provider_endpoints_configured",
        source: "No provider endpoints are configured.",
    },
    Message {
        id: "settings.no_provider_env_vars_set",
        source: "None set",
    },
    Message {
        id: "settings.no_rate_limit_or_quota_event_in_the_sessions_header_figures_from",
        source: "No rate-limit or quota event in the sessions. Header figures from the last provider response appear above when the adapter returns them.",
    },
    Message {
        id: "settings.no_sessions_stop_sessions_or_restart_the_desktop_app_to",
        source: "No sessions. Stop sessions or restart the desktop app to apply changes.",
    },
    Message {
        id: "settings.no_settings_match",
        source: "No settings match",
    },
    Message {
        id: "settings.no_settings_match_query",
        source: "No settings match “{query}”",
    },
    Message {
        id: "settings.no_update_channel_configured",
        source: "no update channel configured",
    },
    Message {
        id: "settings.no_workspace_is_muted",
        source: "No workspace is muted.",
    },
    Message {
        id: "settings.no_worktreeinclude_file",
        source: "No .worktreeinclude file",
    },
    Message {
        id: "settings.none",
        source: "None",
    },
    Message {
        id: "settings.none_yet_set_one_with_worktree_set_comment",
        source: "None yet · set one with /worktree set --comment",
    },
    Message {
        id: "settings.normal",
        source: "Normal",
    },
    Message {
        id: "settings.not_found",
        source: "Not found",
    },
    Message {
        id: "settings.not_inside_a_git_repository",
        source: "Not inside a git repository",
    },
    Message {
        id: "settings.not_run",
        source: "Not run",
    },
    Message {
        id: "settings.not_set",
        source: "Not set",
    },
    Message {
        id: "settings.notification_backend",
        source: "How banners are delivered",
    },
    Message {
        id: "settings.notification_permission",
        source: "Notifications",
    },
    Message {
        id: "settings.notification_permission_note_short",
        source: "system permission is checked by the host",
    },
    Message {
        id: "settings.notification_sounds",
        source: "Notification sounds",
    },
    Message {
        id: "settings.notifications",
        source: "Notifications",
    },
    Message {
        id: "settings.notify_and_flash_the_pane_when_a_bell_rings_in_an_unfocused_term",
        source: "Notify and flash the pane when a bell rings in an unfocused terminal.",
    },
    Message {
        id: "settings.notify_os_banners_note",
        source: "Banners are sent through osascript. macOS may ask you to allow notifications the first time; review them in System Settings › Notifications.",
    },
    Message {
        id: "settings.npm_ci",
        source: "npm ci",
    },
    Message {
        id: "settings.npx_or_https",
        source: "npx or https://…",
    },
    Message {
        id: "settings.off",
        source: "Off",
    },
    Message {
        id: "settings.on",
        source: "On",
    },
    Message {
        id: "settings.only_new_emulator_tabs",
        source: "Only new emulator tabs",
    },
    Message {
        id: "settings.only_new_emulator_tabs_on_this_computer_use_the",
        source: "Only new emulator tabs on this computer use the selected mode.",
    },
    Message {
        id: "settings.only_the_model_provider_you_choose_and_the_tools_you_run_are_con",
        source: "Only the model provider you choose and the tools you run are contacted.",
    },
    Message {
        id: "settings.open",
        source: "Open",
    },
    Message {
        id: "settings.open_files_in_side_panel",
        source: "Open files in side panel",
    },
    Message {
        id: "settings.open_files_in_side_panel_desc",
        source: "Show files, Markdown previews and diffs in the right panel instead of as tabs next to your chats and terminals.",
    },
    Message {
        id: "settings.open_system_settings",
        source: "Open system settings",
    },
    Message {
        id: "settings.opengateway_endpoint_for_this_profile_empty_uses_the_default",
        source: "OpenGateway endpoint for this profile; empty uses the default.",
    },
    Message {
        id: "settings.opening_files",
        source: "Opening files",
    },
    Message {
        id: "settings.option_as_alt",
        source: "Option as Alt",
    },
    Message {
        id: "settings.optional_id_name_entries_comma_or_newline_separated",
        source: "Optional `id=Name` entries, comma or newline separated.",
    },
    Message {
        id: "settings.orchestration_agent_current",
        source: "Current:",
    },
    Message {
        id: "settings.orchestration_agent_unset",
        source: "not configured",
    },
    Message {
        id: "settings.orchestration_agents",
        source: "Default agents",
    },
    Message {
        id: "settings.orchestration_agents_desc",
        source: "CLI program used for each role. Use `lumen orchestrate config` for custom programs and arguments.",
    },
    Message {
        id: "settings.orchestration_approvals",
        source: "Let coordinators approve worker permissions",
    },
    Message {
        id: "settings.orchestration_approvals_desc",
        source: "Coordinators can approve requests from workers on this computer with a reason. You can still allow or deny them. The first answer counts.",
    },
    Message {
        id: "settings.orchestration_auto_release",
        source: "Auto-close finished workers",
    },
    Message {
        id: "settings.orchestration_auto_release_desc",
        source: "Remove a finished worker's worktree once its task passes. Worktrees with changes are kept.",
    },
    Message {
        id: "settings.orchestration_change_agent",
        source: "Change agent",
    },
    Message {
        id: "settings.orchestration_cli",
        source: "Agent commands",
    },
    Message {
        id: "settings.orchestration_cli_agents",
        source: "Messages, status and results",
    },
    Message {
        id: "settings.orchestration_cli_desc",
        source: "The same operations through `lumen orchestrate` and the MCP server (`lumen orchestrate mcp`).",
    },
    Message {
        id: "settings.orchestration_cli_service",
        source: "Loopback API and MCP",
    },
    Message {
        id: "settings.orchestration_concurrency",
        source: "Parallel tasks",
    },
    Message {
        id: "settings.orchestration_concurrency_desc",
        source: "Tasks allowed to run at once. Current:",
    },
    Message {
        id: "settings.orchestration_dashboard",
        source: "Task graph",
    },
    Message {
        id: "settings.orchestration_dashboard_desc",
        source: "Inspect the task graph with states, gates and messages.",
    },
    Message {
        id: "settings.orchestration_depth",
        source: "Worker nesting limit",
    },
    Message {
        id: "settings.orchestration_depth_desc",
        source: "Set how many levels of workers can run. At 1, only the coordinator can start workers.",
    },
    Message {
        id: "settings.orchestration_ex_handoff",
        source: "Hand off an active task",
    },
    Message {
        id: "settings.orchestration_ex_handoff_desc",
        source: "Move ownership to another agent with enough context to continue.",
    },
    Message {
        id: "settings.orchestration_ex_parallel",
        source: "Run independent work in parallel",
    },
    Message {
        id: "settings.orchestration_ex_parallel_desc",
        source: "Split non-overlapping investigation or implementation tasks across child agents.",
    },
    Message {
        id: "settings.orchestration_ex_sequence",
        source: "Run a phased workflow",
    },
    Message {
        id: "settings.orchestration_ex_sequence_desc",
        source: "Use child agents one after another when each phase depends on the last.",
    },
    Message {
        id: "settings.orchestration_ex_split",
        source: "Split a large change into smaller PRs",
    },
    Message {
        id: "settings.orchestration_ex_split_desc",
        source: "Give each child agent its own worktree so parallel implementation stays reviewable.",
    },
    Message {
        id: "settings.orchestration_ex_worktree",
        source: "Hand off to another worktree",
    },
    Message {
        id: "settings.orchestration_ex_worktree_desc",
        source: "Move work to an agent that is already running in a different branch.",
    },
    Message {
        id: "settings.orchestration_gates",
        source: "Gates",
    },
    Message {
        id: "settings.orchestration_gates_desc",
        source: "Preconditions a task must pass after its worker reports success.",
    },
    Message {
        id: "settings.orchestration_howto",
        source: "How to use it",
    },
    Message {
        id: "settings.orchestration_howto_desc",
        source: "Ask a coordinator to hand off worktrees or assign agents in sequence or in parallel.",
    },
    Message {
        id: "settings.orchestration_minus",
        source: "−",
    },
    Message {
        id: "settings.orchestration_missing",
        source: "Not found on PATH:",
    },
    Message {
        id: "settings.orchestration_open",
        source: "Open dashboard",
    },
    Message {
        id: "settings.orchestration_open_graph",
        source: "Open task graph",
    },
    Message {
        id: "settings.orchestration_pane_subtitle",
        source: "Coordinate multiple coding agents through Lumen.",
    },
    Message {
        id: "settings.orchestration_plus",
        source: "+",
    },
    Message {
        id: "settings.orchestration_prompt",
        source: "Coordinator prompt",
    },
    Message {
        id: "settings.orchestration_prompt_current",
        source: "Current prompt",
    },
    Message {
        id: "settings.orchestration_prompt_desc",
        source: "Instructions given to the coordinator for decomposing goals and to workers as context.",
    },
    Message {
        id: "settings.orchestration_prompt_placeholder",
        source: "Coordinator instructions",
    },
    Message {
        id: "settings.orchestration_prompt_row",
        source: "Prompt",
    },
    Message {
        id: "settings.orchestration_prompt_row_desc",
        source: "Press Enter or Save to store the prompt.",
    },
    Message {
        id: "settings.orchestration_recheck",
        source: "Re-check",
    },
    Message {
        id: "settings.orchestration_recover",
        source: "Restart recovery",
    },
    Message {
        id: "settings.orchestration_recover_button",
        source: "Recover",
    },
    Message {
        id: "settings.orchestration_recover_desc",
        source: "Requeue tasks that were interrupted by a restart.",
    },
    Message {
        id: "settings.orchestration_retries",
        source: "Retries per task",
    },
    Message {
        id: "settings.orchestration_retries_desc",
        source: "Extra attempts after a failed worker or gate. Current:",
    },
    Message {
        id: "settings.orchestration_review_gate",
        source: "Review step",
    },
    Message {
        id: "settings.orchestration_review_gate_desc",
        source: "A reviewer agent must approve before a task passes.",
    },
    Message {
        id: "settings.orchestration_role_coordinator",
        source: "Coordinator agent",
    },
    Message {
        id: "settings.orchestration_role_reviewer",
        source: "Reviewer agent",
    },
    Message {
        id: "settings.orchestration_role_worker",
        source: "Worker agent",
    },
    Message {
        id: "settings.orchestration_runs_desc",
        source: "Stored runs:",
    },
    Message {
        id: "settings.orchestration_runtime",
        source: "Runtime limits",
    },
    Message {
        id: "settings.orchestration_runtime_desc",
        source: "How the orchestrator schedules worker agents.",
    },
    Message {
        id: "settings.orchestration_save",
        source: "Save prompt",
    },
    Message {
        id: "settings.orchestration_status_attention",
        source: "Needs attention",
    },
    Message {
        id: "settings.orchestration_status_ready",
        source: "Ready",
    },
    Message {
        id: "settings.orchestration_tests_gate",
        source: "Tests must pass",
    },
    Message {
        id: "settings.orchestration_tests_gate_desc",
        source: "Run a command in the task worktree after the worker finishes. Command:",
    },
    Message {
        id: "settings.orchestration_timeout",
        source: "Task timeout",
    },
    Message {
        id: "settings.orchestration_timeout_desc",
        source: "Worker timeout in seconds. Current:",
    },
    Message {
        id: "settings.orchestration_tools",
        source: "Orchestration tools",
    },
    Message {
        id: "settings.orchestration_tools_desc",
        source: "Lets agents hand off context and coordinate work through Lumen.",
    },
    Message {
        id: "settings.orchid",
        source: "Orchid",
    },
    Message {
        id: "settings.other_devices_and_hosts_see_this_name_in_the_pairing",
        source: "Other devices and hosts see this name. Leave it blank to use the detected computer name.",
    },
    Message {
        id: "settings.owner_only",
        source: "owner-only",
    },
    Message {
        id: "settings.pair_a_phone",
        source: "Pair a phone",
    },
    Message {
        id: "settings.pair_a_phone_to_read_sessions_and_answer_approvals_nothing_leave",
        source: "Pair a phone to read sessions and answer approvals. Nothing leaves this machine unless you allow the network.",
    },
    Message {
        id: "settings.pair_a_phone_with_this_computer_over_lan_or_tailscale",
        source: "Pair a phone with this computer over LAN or Tailscale.",
    },
    Message {
        id: "settings.paired",
        source: "{n} paired",
    },
    Message {
        id: "settings.paired_devices",
        source: "Paired devices",
    },
    Message {
        id: "settings.pairing_address",
        source: "Pairing address",
    },
    Message {
        id: "settings.pairing_code",
        source: "Pairing code",
    },
    Message {
        id: "settings.pairing_qr_code",
        source: "Pairing QR code",
    },
    Message {
        id: "settings.pane.privacy_security",
        source: "Privacy & security",
    },
    Message {
        id: "settings.pane.workspaces_input",
        source: "Workspaces & input",
    },
    Message {
        id: "settings.paper",
        source: "Paper",
    },
    Message {
        id: "settings.path_owner_only_permissions_never_inside_sessions_json",
        source: "{path} (owner-only permissions; never inside sessions.json)",
    },
    Message {
        id: "settings.path_to_an_iterm2_itermcolors_alacritty_toml_yaml_ghostty_kitty",
        source: "Path to an iTerm2 .itermcolors, Alacritty TOML/YAML, Ghostty, Kitty or Lumen JSON file.",
    },
    Message {
        id: "settings.pending_approval",
        source: "Pending approval",
    },
    Message {
        id: "settings.percent",
        source: "{percent}%",
    },
    Message {
        id: "settings.permissions",
        source: "Permissions",
    },
    Message {
        id: "settings.phones_that_can_control_this_computer",
        source: "Phones that can control this computer.",
    },
    Message {
        id: "settings.plaintext_provider_keys",
        source: "Plaintext provider keys",
    },
    Message {
        id: "settings.plaintext_provider_keys_found",
        source: "{count} keys in the provider config are stored as plain text. Moving them keeps the file readable by Lumen; each key is read back before the file is rewritten.",
    },
    Message {
        id: "settings.plan",
        source: "Plan",
    },
    Message {
        id: "settings.plan_reads_build_edits_with_approval_full_runs_without_a_pause",
        source: "Plan reads, Build edits with approval, Full runs without a pause.",
    },
    Message {
        id: "settings.platform",
        source: "Platform",
    },
    Message {
        id: "settings.play_a_system_sound_with_desktop_notifications_macos",
        source: "Play a system sound with desktop notifications (macOS).",
    },
    Message {
        id: "settings.plugin_sources_are_read_from_the_data_folder",
        source: "Plugin sources are read from the data folder",
    },
    Message {
        id: "settings.plugins",
        source: "Plugins",
    },
    Message {
        id: "settings.plugins_empty_hint",
        source: "Themes, languages, commands, and more. Use Add plugin to install one.",
    },
    Message {
        id: "settings.plugins_no_match",
        source: "No plugin matches this search.",
    },
    Message {
        id: "settings.predict_typing_in_remote_terminals",
        source: "Predict typing in remote terminals",
    },
    Message {
        id: "settings.predicted_text_style",
        source: "Predicted text style",
    },
    Message {
        id: "settings.preferences",
        source: "Preferences",
    },
    Message {
        id: "settings.present",
        source: "present",
    },
    Message {
        id: "settings.press_again_to_confirm",
        source: "Press again to confirm",
    },
    Message {
        id: "settings.press_enter_in_a_field_or_use_save",
        source: "Press Enter in a field or use Save.",
    },
    Message {
        id: "settings.press_keys",
        source: "Press keys…",
    },
    Message {
        id: "settings.press_shortcut_keys_for_name_escape_cancels",
        source: "Press shortcut keys for {name}. Escape cancels.",
    },
    Message {
        id: "settings.press_the_new_shortcut_esc_cancels",
        source: "Press the new shortcut. Esc cancels.",
    },
    Message {
        id: "settings.pressing_the_jis_yen_key_sends_a_backslash_instead",
        source: "Pressing the JIS Yen key sends a backslash instead.",
    },
    Message {
        id: "settings.previous_colour_theme",
        source: "Previous colour theme",
    },
    Message {
        id: "settings.privacy",
        source: "Privacy",
    },
    Message {
        id: "settings.profile_file",
        source: "Profile file",
    },
    Message {
        id: "settings.profile_name",
        source: "Profile name",
    },
    Message {
        id: "settings.program_the_terminal_starts_empty_uses_your_account_s_shell",
        source: "Program the terminal starts. Empty uses your account's shell.",
    },
    Message {
        id: "settings.projects",
        source: "Projects",
    },
    Message {
        id: "settings.projects_registered_on_this_computer_and_their_checkouts",
        source: "Projects registered on this computer and their checkouts.",
    },
    Message {
        id: "settings.provider_accounts",
        source: "Provider accounts",
    },
    Message {
        id: "settings.provider_accounts_file",
        source: "Provider accounts file",
    },
    Message {
        id: "settings.provider_endpoints",
        source: "Provider endpoints",
    },
    Message {
        id: "settings.provider_endpoints_that_can_leave_this_computer",
        source: "Provider endpoints that can leave this computer.",
    },
    Message {
        id: "settings.provider_file_missing",
        source: "{path} — not created yet",
    },
    Message {
        id: "settings.provider_file_state",
        source: "{path} — {keys} profile keys, {mode}",
    },
    Message {
        id: "settings.provider_host_keys_plural_one_key_other_keys_model",
        source: "{provider} · {host} · {keys, plural, one {# key} other {# keys}} · {model}",
    },
    Message {
        id: "settings.provider_profiles_and_the_api_keys_and_endpoints_they_use",
        source: "Provider profiles and the API keys and endpoints they use.",
    },
    Message {
        id: "settings.provider_response_headers",
        source: "Provider response headers",
    },
    Message {
        id: "settings.quiet_hours",
        source: "Quiet hours",
    },
    Message {
        id: "settings.quiet_hours_end",
        source: "Quiet hours end",
    },
    Message {
        id: "settings.quiet_hours_end_30_minutes_earlier",
        source: "Quiet hours end 30 minutes earlier",
    },
    Message {
        id: "settings.quiet_hours_end_30_minutes_later",
        source: "Quiet hours end 30 minutes later",
    },
    Message {
        id: "settings.quiet_hours_start",
        source: "Quiet hours start",
    },
    Message {
        id: "settings.quiet_hours_start_30_minutes_earlier",
        source: "Quiet hours start 30 minutes earlier",
    },
    Message {
        id: "settings.quiet_hours_start_30_minutes_later",
        source: "Quiet hours start 30 minutes later",
    },
    Message {
        id: "settings.rate_limit_quota",
        source: "Rate limit & quota",
    },
    Message {
        id: "settings.readable_by_others",
        source: "readable by others",
    },
    Message {
        id: "settings.reasoning_effort",
        source: "Reasoning effort",
    },
    Message {
        id: "settings.reduce_motion",
        source: "Reduce motion",
    },
    Message {
        id: "settings.reduced",
        source: "Reduced",
    },
    Message {
        id: "settings.refresh",
        source: "Refresh",
    },
    Message {
        id: "settings.release_feed",
        source: "Release feed",
    },
    Message {
        id: "settings.reload",
        source: "Reload",
    },
    Message {
        id: "settings.reload_shortcuts_from_file",
        source: "Reload shortcuts from file",
    },
    Message {
        id: "settings.remote",
        source: "Remote",
    },
    Message {
        id: "settings.remote_add_address_ssh",
        source: "Add the address of a machine running lumen remote to open an SSH workspace.",
    },
    Message {
        id: "settings.remote_sync_ssh_config",
        source: "Sync ~/.ssh/config",
    },
    Message {
        id: "settings.remote_sync_ssh_config_desc",
        source: "Save every named host from your SSH config, with its address and port.",
    },
    Message {
        id: "settings.remove",
        source: "Remove",
    },
    Message {
        id: "settings.remove_account_profile_name",
        source: "Remove account profile {name}",
    },
    Message {
        id: "settings.remove_automation_name",
        source: "Remove automation {name}",
    },
    Message {
        id: "settings.remove_filler_words",
        source: "Remove filler words",
    },
    Message {
        id: "settings.remove_mcp_server_name",
        source: "Remove MCP server {name}",
    },
    Message {
        id: "settings.remove_only_the_shared_leading_spaces_when_copying",
        source: "Remove only the shared leading spaces when copying multiple lines. Relative indentation stays.",
    },
    Message {
        id: "settings.remove_spaces_and_tabs_at_the_end_of_each_line_when_you",
        source: "Remove spaces and tabs at the end of each line when you save. Off by default.",
    },
    Message {
        id: "settings.remove_this_shortcut_of_name",
        source: "Remove this shortcut of {name}",
    },
    Message {
        id: "settings.rendering",
        source: "Rendering",
    },
    Message {
        id: "settings.repository",
        source: "Repository",
    },
    Message {
        id: "settings.repository_root",
        source: "Repository root",
    },
    Message {
        id: "settings.repository_root_current_branch_and_origin_remote",
        source: "Repository root, current branch and origin remote.",
    },
    Message {
        id: "settings.repository_settings",
        source: "Repository settings",
    },
    Message {
        id: "settings.repository_settings_file",
        source: "Repository settings file",
    },
    Message {
        id: "settings.repository_settings_trust",
        source: "Repository settings trust",
    },
    Message {
        id: "settings.reset",
        source: "Reset",
    },
    Message {
        id: "settings.reset_all",
        source: "Reset all",
    },
    Message {
        id: "settings.reset_all_shortcuts_to_defaults",
        source: "Reset all shortcuts to defaults",
    },
    Message {
        id: "settings.reset_shortcut_for_name",
        source: "Reset shortcut for {name}",
    },
    Message {
        id: "settings.restart",
        source: "Restart",
    },
    Message {
        id: "settings.restart_the_terminal_session_or_open_a_new_one_when_a_pane_stops_respo",
        source: "Restart the terminal session or open a new one when a pane stops responding.",
    },
    Message {
        id: "settings.restore_desktop_size",
        source: "Restore desktop size",
    },
    Message {
        id: "settings.review_workspaces",
        source: "Review workspaces",
    },
    Message {
        id: "settings.revoke",
        source: "Revoke",
    },
    Message {
        id: "settings.revoke_name",
        source: "Revoke {name}",
    },
    Message {
        id: "settings.right",
        source: "Right",
    },
    Message {
        id: "settings.right_click_pastes_the_clipboard_off_opens_the_context",
        source: "Right-click pastes the clipboard. Off opens the context menu instead.",
    },
    Message {
        id: "settings.right_click_to_paste",
        source: "Right-click to paste",
    },
    Message {
        id: "settings.row_height_of_the_terminal_grid_in_pixels",
        source: "Row height of the terminal grid in pixels.",
    },
    Message {
        id: "settings.row_spacing_across_lists_and_the_settings_page",
        source: "Row spacing in Settings, sessions, the rail, the file tree and menus.",
    },
    Message {
        id: "settings.rows_of_history_kept_for_each_terminal",
        source: "Rows of history kept for each terminal.",
    },
    Message {
        id: "settings.run",
        source: "Run",
    },
    Message {
        id: "settings.run_a_local_command_or_connect_to_a_url",
        source: "Run a local command or connect to a URL.",
    },
    Message {
        id: "settings.run_automation_name",
        source: "Run automation {name}",
    },
    Message {
        id: "settings.run_checks_on_the_files_lumen_reads",
        source: "Run checks on the files Lumen reads.",
    },
    Message {
        id: "settings.run_the_project_formatter_on_manual_and_automatic_saves_off_by_d",
        source: "Run the project formatter on manual and automatic saves. Off by default.",
    },
    Message {
        id: "settings.running_terminal_limits_shell_history_and_keyboard_behavior",
        source: "Running terminal limits, shell history and keyboard behavior.",
    },
    Message {
        id: "settings.runs_an_interactive_shell_in_the_current_workspace",
        source: "Runs an interactive shell in the current workspace.",
    },
    Message {
        id: "settings.runs_on_the_events_it_names",
        source: "runs on the events it names",
    },
    Message {
        id: "settings.same_as_terminal_font",
        source: "Same as terminal font",
    },
    Message {
        id: "settings.save",
        source: "Save",
    },
    Message {
        id: "settings.save_changes",
        source: "Save changes",
    },
    Message {
        id: "settings.save_profile",
        source: "Save profile",
    },
    Message {
        id: "settings.save_settings",
        source: "Save settings",
    },
    Message {
        id: "settings.save_shell_history_by_workspace",
        source: "Save shell history by workspace",
    },
    Message {
        id: "settings.saved_saved_on_enabled",
        source: "{saved} saved · {on} enabled",
    },
    Message {
        id: "settings.saved_to_your_mcp_json_used_on_the_next_tool_call",
        source: "Saved to your mcp.json; used on the next tool call.",
    },
    Message {
        id: "settings.saving",
        source: "Saving",
    },
    Message {
        id: "settings.saving_editor_diff_and_markdown_options",
        source: "Saving, editor, diff and Markdown options",
    },
    Message {
        id: "settings.scale_of_the_whole_interface_cmd_cmd_cmd_0",
        source: "Scale of the whole interface. Cmd+= / Cmd+- / Cmd+0.",
    },
    Message {
        id: "settings.scan_with_the_phone_to_open_the_pairing_address",
        source: "Scan with the phone to open the pairing address.",
    },
    Message {
        id: "settings.schedule_agent_runs_and_review_their_results_together",
        source: "Schedule agent runs and review their results together.",
    },
    Message {
        id: "settings.scheduled_hours_that_silence_banners_and_sound",
        source: "Scheduled hours that silence banners and sound.",
    },
    Message {
        id: "settings.scroll_speed",
        source: "Scroll speed",
    },
    Message {
        id: "settings.scroll_to_bottom_on_input",
        source: "Scroll to bottom on input",
    },
    Message {
        id: "settings.scrollback",
        source: "Scrollback",
    },
    Message {
        id: "settings.scrollback_wheel_multiplier",
        source: "Scrollback wheel multiplier.",
    },
    Message {
        id: "settings.scrolling_mouse_and_clipboard_behavior_for_terminal_panes",
        source: "Scrolling, mouse, and clipboard behavior for terminal panes.",
    },
    Message {
        id: "settings.search_plugins",
        source: "Search plugins",
    },
    Message {
        id: "settings.search_settings",
        source: "Search settings",
    },
    Message {
        id: "settings.seconds_the_setup_script_may_run_before_it_is_stopped",
        source: "Seconds the setup script may run before it is stopped.",
    },
    Message {
        id: "settings.secret_storage",
        source: "Secret storage",
    },
    Message {
        id: "settings.secret_storage_checking",
        source: "Checking secret storage…",
    },
    Message {
        id: "settings.secret_storage_file",
        source: "Owner-only file, not encrypted: {count} ({mode})",
    },
    Message {
        id: "settings.secret_storage_last_error",
        source: "Last credential store error: {error}",
    },
    Message {
        id: "settings.secret_storage_native",
        source: "OS credential store: {name} ({count})",
    },
    Message {
        id: "settings.secret_storage_no_native",
        source: "No OS credential store is available here",
    },
    Message {
        id: "settings.secret_storage_unloaded",
        source: "Secret storage status is not loaded yet.",
    },
    Message {
        id: "settings.secrets",
        source: "Secrets",
    },
    Message {
        id: "settings.send",
        source: "Send",
    },
    Message {
        id: "settings.send_a_test_notification",
        source: "Send a test notification",
    },
    Message {
        id: "settings.serve_the_companion_over_tailscale_with_a_trusted_certificate",
        source: "Serve the companion over Tailscale with a trusted certificate.",
    },
    Message {
        id: "settings.servers",
        source: "Servers",
    },
    Message {
        id: "settings.servers_start_when_a_tool_needs_them",
        source: "servers start when a tool needs them",
    },
    Message {
        id: "settings.servers_this_workspace_s_own_mcp_json_defines_they_start_only_af",
        source: "Servers this workspace's own mcp.json defines. They start only after you trust them.",
    },
    Message {
        id: "settings.sessions_agents_and_activity_on_the_left",
        source: "Sessions, agents and activity on the left.",
    },
    Message {
        id: "settings.set_lumen_releases_url_or_updates_json_in_the_data_directory",
        source: "Set LUMEN_RELEASES_URL or updates.json in the data directory.",
    },
    Message {
        id: "settings.set_wheel_speed_for_scrollback_and_interactive_apps",
        source: "Set wheel speed for scrollback and interactive apps.",
    },
    Message {
        id: "settings.settings",
        source: "Settings",
    },
    Message {
        id: "settings.setup_script",
        source: "Setup script",
    },
    Message {
        id: "settings.setup_timeout",
        source: "Setup timeout",
    },
    Message {
        id: "settings.shape_ligatures_such_as_and_in_editors_and_diffs",
        source: "Shape ligatures such as => and !== in editors and diffs.",
    },
    Message {
        id: "settings.share_anonymous_usage_data",
        source: "Share anonymous usage data",
    },
    Message {
        id: "settings.shell",
        source: "Shell",
    },
    Message {
        id: "settings.shell_command_run_inside_each_new_worktree_once_this_file_is_tru",
        source: "Shell command run inside each new worktree once this file is trusted.",
    },
    Message {
        id: "settings.shell_program_used_for_new_terminal_panes",
        source: "Shell program used for new terminal panes.",
    },
    Message {
        id: "settings.shortcuts",
        source: "Shortcuts",
    },
    Message {
        id: "settings.shortcuts_actions_for",
        source: "Actions for {name}",
    },
    Message {
        id: "settings.shortcuts_add_another_shortcut",
        source: "Add another shortcut",
    },
    Message {
        id: "settings.shortcuts_add_shortcut",
        source: "Add shortcut",
    },
    Message {
        id: "settings.shortcuts_built_in",
        source: "Built in",
    },
    Message {
        id: "settings.shortcuts_category",
        source: "Category",
    },
    Message {
        id: "settings.shortcuts_category_shortcut",
        source: "{category} shortcut",
    },
    Message {
        id: "settings.shortcuts_chord_used",
        source: "{chord} is already used by {other}.",
    },
    Message {
        id: "settings.shortcuts_conflict_note",
        source: "Shares a chord with another shortcut.",
    },
    Message {
        id: "settings.shortcuts_customize_desc",
        source: "Customize shortcuts visually or edit {file} directly.",
    },
    Message {
        id: "settings.shortcuts_disable",
        source: "Disable",
    },
    Message {
        id: "settings.shortcuts_disable_shortcut",
        source: "Disable shortcut",
    },
    Message {
        id: "settings.shortcuts_edit_chord",
        source: "Edit {chord}",
    },
    Message {
        id: "settings.shortcuts_edit_shortcut",
        source: "Edit shortcut",
    },
    Message {
        id: "settings.shortcuts_enable",
        source: "Enable",
    },
    Message {
        id: "settings.shortcuts_enable_shortcut",
        source: "Enable shortcut",
    },
    Message {
        id: "settings.shortcuts_filter_all",
        source: "All",
    },
    Message {
        id: "settings.shortcuts_filter_conflicts",
        source: "Conflicts",
    },
    Message {
        id: "settings.shortcuts_filter_label",
        source: "Filter shortcuts",
    },
    Message {
        id: "settings.shortcuts_filter_modified",
        source: "Modified",
    },
    Message {
        id: "settings.shortcuts_filter_unassigned",
        source: "Unassigned",
    },
    Message {
        id: "settings.shortcuts_find",
        source: "Find a shortcut",
    },
    Message {
        id: "settings.shortcuts_find_shortcuts",
        source: "Find shortcuts",
    },
    Message {
        id: "settings.shortcuts_needs_modifier",
        source: "A shortcut needs a modifier: hold {mods} with the key. Esc cancels.",
    },
    Message {
        id: "settings.shortcuts_no_match",
        source: "No shortcuts match those filters.",
    },
    Message {
        id: "settings.shortcuts_reassign",
        source: "Reassign",
    },
    Message {
        id: "settings.shortcuts_remove_chord",
        source: "Remove {chord}",
    },
    Message {
        id: "settings.shortcuts_reset_all_confirm",
        source: "Reset all {n} changed shortcuts to their defaults?",
    },
    Message {
        id: "settings.shortcuts_reset_shortcuts",
        source: "Reset shortcuts",
    },
    Message {
        id: "settings.shortcuts_reset_to_default",
        source: "Reset to default",
    },
    Message {
        id: "settings.shortcuts_scope",
        source: "Scope",
    },
    Message {
        id: "settings.shortcuts_search_command_or_keys",
        source: "Search command or keys",
    },
    Message {
        id: "settings.shortcuts_shares_chord",
        source: "Shares a chord with {names}.",
    },
    Message {
        id: "settings.shortcuts_swap",
        source: "Swap",
    },
    Message {
        id: "settings.show_automations_button",
        source: "Show Automations button",
    },
    Message {
        id: "settings.show_lumen_mobile_button",
        source: "Show Lumen Mobile button",
    },
    Message {
        id: "settings.show_new_mobile_emulator_and_let_agents_drive_it",
        source: "Show New Mobile Emulator and let agents drive it.",
    },
    Message {
        id: "settings.show_recent_local_images_you_paste_or_drop",
        source: "Show recent local images you paste or drop.",
    },
    Message {
        id: "settings.show_settings_navigation",
        source: "Show settings navigation",
    },
    Message {
        id: "settings.show_the_file_edit_view_go_window_and_help_menus_in_the_window",
        source: "Show the File, Edit, View, Go, Window and Help menus in the window.",
    },
    Message {
        id: "settings.show_the_lumen_mobile_shortcut_in_the_sidebar",
        source: "Show the Lumen Mobile shortcut in the sidebar.",
    },
    Message {
        id: "settings.show_the_whole_file_with_unchanged_regions_folded_in_new_diffs",
        source: "Show the whole file with unchanged regions folded in new diffs.",
    },
    Message {
        id: "settings.show_turn_diffs",
        source: "Changed-files summary",
    },
    Message {
        id: "settings.show_turn_diffs_desc",
        source: "Show the list of changed files with Review and Restore under each finished turn",
    },
    Message {
        id: "settings.side_by_side",
        source: "Side-by-side",
    },
    Message {
        id: "settings.sidebar",
        source: "Sidebar",
    },
    Message {
        id: "settings.sidebar_width",
        source: "Sidebar width",
    },
    Message {
        id: "settings.silence_desktop_banners_and_sounds_keep_the_inbox",
        source: "Silence desktop banners and sounds; the inbox still records events.",
    },
    Message {
        id: "settings.skip_desktop_banners_when_the_window_is_focused_the_inbox_still_record",
        source: "Skip desktop banners when the window is focused. The inbox still records events.",
    },
    Message {
        id: "settings.slate",
        source: "Slate",
    },
    Message {
        id: "settings.sort",
        source: "Sort",
    },
    Message {
        id: "settings.sound_played_for_this_event",
        source: "Sound played for this event.",
    },
    Message {
        id: "settings.space_separated_quote_ones_with_spaces",
        source: "Space-separated; quote ones with spaces.",
    },
    Message {
        id: "settings.spacing_in_the_settings_page",
        source: "Spacing in the Settings page.",
    },
    Message {
        id: "settings.start",
        source: "Start",
    },
    Message {
        id: "settings.start_the_companion_to_get_a_code",
        source: "Start the companion to get a code.",
    },
    Message {
        id: "settings.start_the_companion_to_get_a_qr_code",
        source: "Start the companion to get a QR code.",
    },
    Message {
        id: "settings.status_cargo_check",
        source: "{status} · cargo check",
    },
    Message {
        id: "settings.status_comment",
        source: "{status} · {comment}",
    },
    Message {
        id: "settings.stop",
        source: "Stop",
    },
    Message {
        id: "settings.stop_caret_blink_pet_animation_and_animated_transitions_system_f",
        source: "Stop caret blink, pet animation and animated transitions. System follows the OS.",
    },
    Message {
        id: "settings.style_typed_text_until_the_remote_host_confirms_it",
        source: "Style typed text until the remote host confirms it.",
    },
    Message {
        id: "settings.switch_profile_when_a_limit_is_hit",
        source: "Switch profile when a limit is hit",
    },
    Message {
        id: "settings.sync_copied_android_text_to_the_computer_clipboard",
        source: "Sync copied Android text to the computer clipboard.",
    },
    Message {
        id: "settings.system",
        source: "System",
    },
    Message {
        id: "settings.system_permissions_for_notifications_and_the_microphone",
        source: "System permissions for notifications and the microphone.",
    },
    Message {
        id: "settings.system_shell_bin_zsh",
        source: "System shell (/bin/zsh)",
    },
    Message {
        id: "settings.tailscale",
        source: "Tailscale",
    },
    Message {
        id: "settings.tailscale_access",
        source: "Tailscale access",
    },
    Message {
        id: "settings.tailscale_cert",
        source: "Tailscale certificate",
    },
    Message {
        id: "settings.tailscale_check",
        source: "Check",
    },
    Message {
        id: "settings.tailscale_cli_missing",
        source: "tailscale CLI not found. Install Tailscale to use a MagicDNS name.",
    },
    Message {
        id: "settings.tailscale_connected_as",
        source: "Connected as {name}",
    },
    Message {
        id: "settings.tailscale_desc",
        source: "MagicDNS gives the companion a real certificate so phones need no CA profile.",
    },
    Message {
        id: "settings.tailscale_desc_line",
        source: "{status} {desc}",
    },
    Message {
        id: "settings.tailscale_fetch_cert",
        source: "Get certificate",
    },
    Message {
        id: "settings.tailscale_help",
        source: "Serve runs tailscale serve in front of the loopback listener; Get certificate fetches a certificate with tailscale cert and serves it directly.",
    },
    Message {
        id: "settings.tailscale_no_dns",
        source: "No MagicDNS name for this machine. Enable MagicDNS and HTTPS certificates in the tailnet admin console.",
    },
    Message {
        id: "settings.tailscale_not_checked",
        source: "Not checked yet.",
    },
    Message {
        id: "settings.tailscale_not_running",
        source: "Tailscale is not running ({state}).",
    },
    Message {
        id: "settings.tailscale_remove_cert",
        source: "Remove certificate",
    },
    Message {
        id: "settings.tailscale_serve",
        source: "Serve on tailnet",
    },
    Message {
        id: "settings.tailscale_serving_cert",
        source: "Serving with a tailscale certificate: {url}",
    },
    Message {
        id: "settings.tailscale_serving_serve",
        source: "Serving on the tailnet: {url}",
    },
    Message {
        id: "settings.tailscale_stop",
        source: "Stop serving",
    },
    Message {
        id: "settings.tailscale_url",
        source: "Tailscale address",
    },
    Message {
        id: "settings.target_n_plural_one_arg_other_args",
        source: "{target} · {n, plural, one {# arg} other {# args}}",
    },
    Message {
        id: "settings.telemetry",
        source: "Telemetry",
    },
    Message {
        id: "settings.telemetry_off",
        source: "Off",
    },
    Message {
        id: "settings.telemetry_on",
        source: "On",
    },
    Message {
        id: "settings.telemetry_state_note",
        source: "Telemetry is {state}. Off by default; Lumen sends no usage data.",
    },
    Message {
        id: "settings.terminal",
        source: "Terminal",
    },
    Message {
        id: "settings.terminal.behaviour",
        source: "Behaviour",
    },
    Message {
        id: "settings.terminal.bundled_schemes",
        source: "Bundled colour schemes",
    },
    Message {
        id: "settings.terminal.scheme_card",
        source: "Terminal colour scheme {name}",
    },
    Message {
        id: "settings.terminal.scheme_default",
        source: "Palette",
    },
    Message {
        id: "settings.terminal.scheme_default_label",
        source: "Use the named terminal palette",
    },
    Message {
        id: "settings.terminal.theme_library",
        source: "Theme library",
    },
    Message {
        id: "settings.terminal.theme_library_desc",
        source: "Press a card to use it; the first card returns to the named palette. Import more from a file under Appearance.",
    },
    Message {
        id: "settings.terminal.theme_library_group_desc",
        source: "Preview and pick a colour scheme for terminal panes.",
    },
    Message {
        id: "settings.terminal_appearance",
        source: "Terminal appearance",
    },
    Message {
        id: "settings.terminal_bell",
        source: "Terminal bell",
    },
    Message {
        id: "settings.terminal_bell_notifications",
        source: "Terminal bell notifications",
    },
    Message {
        id: "settings.terminal_font_family",
        source: "Terminal font family",
    },
    Message {
        id: "settings.terminal_font_size",
        source: "Terminal font size",
    },
    Message {
        id: "settings.terminal_interaction",
        source: "Terminal interaction",
    },
    Message {
        id: "settings.terminal_line_height",
        source: "Terminal line height",
    },
    Message {
        id: "settings.terminal_palette",
        source: "Terminal palette",
    },
    Message {
        id: "settings.terminal_renderer_behavior_for_live_panes_and_new_panes",
        source: "Terminal renderer behavior for live panes and new panes.",
    },
    Message {
        id: "settings.terminal_session",
        source: "Terminal session",
    },
    Message {
        id: "settings.terminal_shell",
        source: "Terminal shell",
    },
    Message {
        id: "settings.terminal_size_after_leaving_mobile",
        source: "Terminal size after leaving mobile",
    },
    Message {
        id: "settings.test",
        source: "Test",
    },
    Message {
        id: "settings.text_session_session_age_the_figure_comes_from_the_provider_s_fa",
        source: "{text} · session \"{session}\" · {age}. The figure comes from the provider's failure text; response header figures are shown above when the last turn returned them.",
    },
    Message {
        id: "settings.text_size_of_the_file_viewer_and_editor",
        source: "Text size of the file viewer and editor.",
    },
    Message {
        id: "settings.text_size_of_the_terminal_grid",
        source: "Text size of the terminal grid.",
    },
    Message {
        id: "settings.theme",
        source: "Theme",
    },
    Message {
        id: "settings.this_machine_only",
        source: "This machine only",
    },
    Message {
        id: "settings.this_workspace",
        source: "This workspace",
    },
    Message {
        id: "settings.title_context",
        source: "{title}, {context}",
    },
    Message {
        id: "settings.tls_http_this_machine",
        source: "Plain HTTP on this machine",
    },
    Message {
        id: "settings.tls_https_local_ca",
        source: "HTTPS with local certificate authority",
    },
    Message {
        id: "settings.tls_https_proxy",
        source: "HTTPS behind a reverse proxy",
    },
    Message {
        id: "settings.tls_mode",
        source: "Connection security",
    },
    Message {
        id: "settings.token",
        source: "TOKEN=…",
    },
    Message {
        id: "settings.tools_lumen_relies_on_found_the_way_a_new_terminal_finds_them",
        source: "Tools Lumen relies on, found the way a new terminal finds them.",
    },
    Message {
        id: "settings.trim_indentation_on_copy",
        source: "Trim indentation on copy",
    },
    Message {
        id: "settings.trim_trailing_whitespace",
        source: "Trim trailing whitespace",
    },
    Message {
        id: "settings.trust",
        source: "Trust",
    },
    Message {
        id: "settings.trusted",
        source: "Trusted",
    },
    Message {
        id: "settings.trusted_detail",
        source: "{trusted} · {detail}",
    },
    Message {
        id: "settings.tui",
        source: "TUI",
    },
    Message {
        id: "settings.tundra",
        source: "Tundra",
    },
    Message {
        id: "settings.turn_complete",
        source: "Turn complete",
    },
    Message {
        id: "settings.turn_complete_sound",
        source: "Turn complete sound",
    },
    Message {
        id: "settings.type_this_code_on_the_phone_it_works_once",
        source: "Type this code on the phone. It works once.",
    },
    Message {
        id: "settings.type_this_code_on_the_phone_it_works_once_for_minutes_more_min",
        source: "Type this code on the phone. It works once, for {minutes} more min.",
    },
    Message {
        id: "settings.typography",
        source: "Typography",
    },
    Message {
        id: "settings.ui_zoom",
        source: "UI zoom",
    },
    Message {
        id: "settings.unassigned",
        source: "Unassigned",
    },
    Message {
        id: "settings.underline",
        source: "Underline",
    },
    Message {
        id: "settings.unmute",
        source: "Unmute",
    },
    Message {
        id: "settings.unmute_path",
        source: "Unmute {path}",
    },
    Message {
        id: "settings.untrust",
        source: "Untrust",
    },
    Message {
        id: "settings.untrusted",
        source: "untrusted",
    },
    Message {
        id: "settings.update_available_lumen_latest",
        source: "Update available: Lumen {latest}",
    },
    Message {
        id: "settings.update_available_lumen_latest_url",
        source: "Update available: Lumen {latest} · {url}",
    },
    Message {
        id: "settings.update_channel",
        source: "Update channel",
    },
    Message {
        id: "settings.updates",
        source: "Updates",
    },
    Message {
        id: "settings.usage_data_sharing_and_what_leaves_this_computer",
        source: "Usage data sharing and what leaves this computer.",
    },
    Message {
        id: "settings.use",
        source: "Use",
    },
    Message {
        id: "settings.use_account_profile_name",
        source: "Use account profile {name}",
    },
    Message {
        id: "settings.use_brighter_versions_of_the_eight_base_ansi_colors_for",
        source: "Use brighter versions of the eight base ANSI colors for bold text.",
    },
    Message {
        id: "settings.use_paper_on_light_themes_and_midnight_on_dark_themes_whichever_palett",
        source: "Use Paper on light themes and Midnight on dark themes, whichever palette is chosen.",
    },
    Message {
        id: "settings.use_project_name",
        source: "Use project: {name}",
    },
    Message {
        id: "settings.use_the_form_below_to_save_an_api_key_set_base_url_and_default_m",
        source: "Use the form below to save an API key set, base URL and default model.",
    },
    Message {
        id: "settings.use_vim_motions_and_commands_in_editable_files_and_diffs",
        source: "Use Vim motions and commands in editable files and diffs.",
    },
    Message {
        id: "settings.used_or_expired_press_new_code_for_another",
        source: "Used or expired. Press New code for another.",
    },
    Message {
        id: "settings.user_name_and_user_email_as_git_sees_them_here",
        source: "user.name and user.email as git sees them here.",
    },
    Message {
        id: "settings.value_ms",
        source: "{value} ms",
    },
    Message {
        id: "settings.value_multiplier",
        source: "{value}×",
    },
    Message {
        id: "settings.value_px",
        source: "{value} px",
    },
    Message {
        id: "settings.vendor_model",
        source: "vendor/model",
    },
    Message {
        id: "settings.vendor_model_label",
        source: "vendor/model=Label",
    },
    Message {
        id: "settings.version",
        source: "Version",
    },
    Message {
        id: "settings.version_platform_and_release_feed",
        source: "Version, platform and build.",
    },
    Message {
        id: "settings.vim",
        source: "Vim",
    },
    Message {
        id: "settings.voice_input",
        source: "Voice input",
    },
    Message {
        id: "settings.voice_speech_model",
        source: "Speech model",
    },
    Message {
        id: "settings.voice_speech_model_desc",
        source: "Where audio is transcribed: an OpenAI-compatible endpoint or a local whisper.cpp model.",
    },
    Message {
        id: "settings.voice_words",
        source: "Words",
    },
    Message {
        id: "settings.voice_words_desc",
        source: "Clean up what the transcript puts in the message box.",
    },
    Message {
        id: "settings.when_a_long_file_operation_finishes",
        source: "When a long file operation finishes.",
    },
    Message {
        id: "settings.when_a_reply_finishes",
        source: "When a reply finishes.",
    },
    Message {
        id: "settings.when_a_scout_reviewer_worker_or_tester_finishes",
        source: "When a scout, reviewer, worker or tester finishes.",
    },
    Message {
        id: "settings.when_a_terminal_emits_a_bell_character",
        source: "When a terminal emits a bell character.",
    },
    Message {
        id: "settings.when_a_tool_call_waits_for_your_answer",
        source: "When a tool call waits for your answer.",
    },
    Message {
        id: "settings.when_a_turn_file_job_or_background_command_fails",
        source: "When a turn, file job or background command fails.",
    },
    Message {
        id: "settings.when_opening",
        source: "When opening",
    },
    Message {
        id: "settings.where_api_keys_and_account_files_are_stored_and_who_can_read_them",
        source: "Where API keys and account files are stored, and who can read them.",
    },
    Message {
        id: "settings.where_lumen_keeps_your_settings_sessions_and_files",
        source: "Where Lumen keeps your settings, sessions and files.",
    },
    Message {
        id: "settings.wide_inspector",
        source: "Wide inspector",
    },
    Message {
        id: "settings.widen_sidebar",
        source: "Widen sidebar",
    },
    Message {
        id: "settings.width_for_files_that_show_none_files_keep_the_indentation_they_a",
        source: "Width for files that show none. Files keep the indentation they already use.",
    },
    Message {
        id: "settings.width_of_the_left_sidebar_in_pixels_drag_its_edge_or_focus_it_for_arro",
        source: "Width of the left sidebar in pixels. Drag its edge or focus it for arrow keys.",
    },
    Message {
        id: "settings.window_sidebar",
        source: "Window & sidebar",
    },
    Message {
        id: "settings.window_translucency",
        source: "Window translucency",
    },
    Message {
        id: "settings.window_translucency_blocked_apply_failed",
        source: "The system refused the blur request, so the window stays opaque.",
    },
    Message {
        id: "settings.window_translucency_blocked_no_alpha_surface",
        source: "The graphics driver offers no transparent surface for this window, so it stays opaque.",
    },
    Message {
        id: "settings.window_translucency_blocked_no_session",
        source: "No Wayland or X11 session could be reached, so the window stays opaque.",
    },
    Message {
        id: "settings.window_translucency_blocked_opaque_window",
        source: "This window has no transparent surface, so it stays opaque.",
    },
    Message {
        id: "settings.window_translucency_blocked_wayland_ext_only",
        source: "This compositor offers only the standard ext-background-effect blur protocol, which this build cannot use yet.",
    },
    Message {
        id: "settings.window_translucency_blocked_wayland_no_blur",
        source: "This compositor offers no background blur protocol, so the window stays opaque.",
    },
    Message {
        id: "settings.window_translucency_blocked_windows_too_old",
        source: "Needs Windows 11 version 22H2 (build 22621) or newer for the Mica backdrop.",
    },
    Message {
        id: "settings.window_translucency_blocked_windows_unknown",
        source: "The Windows build number could not be read, so the window stays opaque.",
    },
    Message {
        id: "settings.window_translucency_blocked_x11_no_blur_hint",
        source: "This window manager does not offer the KDE blur hint (KWin does), so the window stays opaque.",
    },
    Message {
        id: "settings.window_translucency_description",
        source: "Blur the desktop behind the sidebar and window frame. Chat, editor and terminal stay opaque.",
    },
    Message {
        id: "settings.window_translucency_restart",
        source: "Takes effect after you restart Lumen: the window has to be created with a transparent surface.",
    },
    Message {
        id: "settings.window_translucency_unavailable",
        source: "Blurred translucency is not available on this system, so this setting has no effect.",
    },
    Message {
        id: "settings.window_translucency_via_kde_wayland",
        source: "Blur the desktop behind the sidebar and window frame through the KDE blur protocol. Chat, editor and terminal stay opaque.",
    },
    Message {
        id: "settings.window_translucency_via_kde_x11",
        source: "Blur the desktop behind the sidebar and window frame through the KWin blur hint. Chat, editor and terminal stay opaque.",
    },
    Message {
        id: "settings.window_translucency_via_windows_mica",
        source: "Show the Windows 11 Mica backdrop behind the sidebar and window frame. Chat, editor and terminal stay opaque.",
    },
    Message {
        id: "settings.word_wrap",
        source: "Word wrap",
    },
    Message {
        id: "settings.work",
        source: "Work",
    },
    Message {
        id: "settings.working_directory",
        source: "Working directory",
    },
    Message {
        id: "settings.workspace",
        source: "Workspace",
    },
    Message {
        id: "settings.workspace_cleanup",
        source: "Workspace cleanup",
    },
    Message {
        id: "settings.workspace_hooks",
        source: "Workspace hooks",
    },
    Message {
        id: "settings.workspace_mcp_servers",
        source: "Workspace MCP servers",
    },
    Message {
        id: "settings.workspace_mcp_trust",
        source: "Workspace MCP trust",
    },
    Message {
        id: "settings.workspace_muted",
        source: "workspace muted",
    },
    Message {
        id: "settings.workspace_servers",
        source: "Workspace servers",
    },
    Message {
        id: "settings.workspaces_muted",
        source: "workspaces muted",
    },
    Message {
        id: "settings.workspaces_whose_notifications_are_turned_off",
        source: "Workspaces whose notifications are turned off.",
    },
    Message {
        id: "settings.worktree_include_file",
        source: "Worktree include file",
    },
    Message {
        id: "settings.worktrees",
        source: "Worktrees",
    },
    Message {
        id: "settings.worktrees_changed",
        source: "{worktrees} · {changed}",
    },
    Message {
        id: "settings.wrap_lines_in_diffs",
        source: "Wrap lines in diffs",
    },
    Message {
        id: "settings.wrap_lines_in_the_editor",
        source: "Wrap lines in the editor",
    },
    Message {
        id: "settings.wrap_long_lines_in_file_editors_instead_of_requiring_horizontal_scroll",
        source: "Wrap long lines in file editors instead of requiring horizontal scrolling.",
    },
    Message {
        id: "settings.wrap_long_lines_in_new_diffs_instead_of_scrolling_sideways",
        source: "Wrap long lines in new diffs instead of scrolling sideways.",
    },
    Message {
        id: "settings.wrap_long_lines_off_scrolls_wide_lines_sideways",
        source: "Wrap long lines. Off scrolls wide lines sideways.",
    },
    Message {
        id: "settings.y_scope_server",
        source: "-y @scope/server",
    },
    Message {
        id: "settings.yours",
        source: "Yours",
    },
    Message {
        id: "settings.zoom_in",
        source: "Zoom in",
    },
    Message {
        id: "settings.zoom_out",
        source: "Zoom out",
    },
    Message {
        id: "setup.browser.action",
        source: "Open the browser",
    },
    Message {
        id: "setup.browser.desc",
        source: "Open the built-in browser to preview your app and let agents drive pages.",
    },
    Message {
        id: "setup.browser.title",
        source: "Use Lumen's browser",
    },
    Message {
        id: "setup.default_agent.action",
        source: "Choose a model",
    },
    Message {
        id: "setup.default_agent.desc",
        source: "Start new work faster with your preferred model already selected.",
    },
    Message {
        id: "setup.default_agent.fact",
        source: "Current model: {value}",
    },
    Message {
        id: "setup.default_agent.title",
        source: "Choose your default agent",
    },
    Message {
        id: "setup.done",
        source: "Done",
    },
    Message {
        id: "setup.group.milestones",
        source: "Milestones",
    },
    Message {
        id: "setup.group.setup",
        source: "Setup",
    },
    Message {
        id: "setup.hide",
        source: "Hide checklist",
    },
    Message {
        id: "setup.integrations.action",
        source: "Open MCP settings",
    },
    Message {
        id: "setup.integrations.desc",
        source: "Connect MCP servers and issue trackers so agents can read tickets and use your tools.",
    },
    Message {
        id: "setup.integrations.fact",
        source: "Connected: {value}",
    },
    Message {
        id: "setup.integrations.title",
        source: "Connect integrations",
    },
    Message {
        id: "setup.multiple_repos.action",
        source: "Add a project",
    },
    Message {
        id: "setup.multiple_repos.desc",
        source: "Add a second project and switch between repositories without losing context.",
    },
    Message {
        id: "setup.multiple_repos.fact",
        source: "Projects added: {value}",
    },
    Message {
        id: "setup.multiple_repos.title",
        source: "Start work in multiple repos",
    },
    Message {
        id: "setup.notifications.action",
        source: "Open notification settings",
    },
    Message {
        id: "setup.notifications.desc",
        source: "Hear back when an agent finishes, needs approval or fails, even while you work elsewhere.",
    },
    Message {
        id: "setup.notifications.title",
        source: "Turn on notifications",
    },
    Message {
        id: "setup.progress_hint",
        source: "{done} of {total} milestones done",
    },
    Message {
        id: "setup.show",
        source: "Show checklist in the sidebar",
    },
    Message {
        id: "setup.skills.action",
        source: "Open Skills",
    },
    Message {
        id: "setup.skills.desc",
        source: "Skills are reusable instructions an agent loads on demand: code review, release notes, your own playbooks.",
    },
    Message {
        id: "setup.skills.fact",
        source: "Enabled skills: {value}",
    },
    Message {
        id: "setup.skills.title",
        source: "Give agents Lumen skills",
    },
    Message {
        id: "setup.subtitle",
        source: "Finish the core workflows that make Lumen useful for parallel agent work.",
    },
    Message {
        id: "setup.title",
        source: "Getting started",
    },
    Message {
        id: "setup.todo",
        source: "Not done yet",
    },
    Message {
        id: "setup.two_tasks.action",
        source: "New workspace",
    },
    Message {
        id: "setup.two_tasks.desc",
        source: "Start a second workspace while the first agent is still working.",
    },
    Message {
        id: "setup.two_tasks.fact",
        source: "Agents working now: {value}",
    },
    Message {
        id: "setup.two_tasks.title",
        source: "Work on two tasks at once",
    },
    Message {
        id: "setup.workspace_setup.action",
        source: "Open repository settings",
    },
    Message {
        id: "setup.workspace_setup.desc",
        source: "Run a setup script and copy local files into every new worktree, so a fresh workspace is ready to work in.",
    },
    Message {
        id: "setup.workspace_setup.title",
        source: "Automate workspace setup",
    },
    Message {
        id: "sheet.category.all",
        source: "All",
    },
    Message {
        id: "shell.agents.diag",
        source: "{n} diag",
    },
    Message {
        id: "shell.agents.main",
        source: "Main agent",
    },
    Message {
        id: "shell.agents.meta",
        source: "{duration} · {tokens} tok",
    },
    Message {
        id: "shell.agents.no_output",
        source: "No output yet",
    },
    Message {
        id: "shell.agents.ready",
        source: "Ready",
    },
    Message {
        id: "shell.agents.running",
        source: "Agents running",
    },
    Message {
        id: "shell.agents.stop",
        source: "Stop agent",
    },
    Message {
        id: "shell.agents.thinking",
        source: "Thinking",
    },
    Message {
        id: "shell.agents.waiting",
        source: "Waiting for approval",
    },
    Message {
        id: "shell.agents.working",
        source: "Working",
    },
    Message {
        id: "shell.dock.resize_cols",
        source: "Resize split columns",
    },
    Message {
        id: "shell.dock.resize_rows",
        source: "Resize split rows",
    },
    Message {
        id: "shell.dock.split_here",
        source: "Split here",
    },
    Message {
        id: "shell.header.inbox",
        source: "Inbox",
    },
    Message {
        id: "shell.header.inbox_n",
        source: "Inbox {n}",
    },
    Message {
        id: "shell.header.inspector",
        source: "Inspector",
    },
    Message {
        id: "shell.header.toggle_inspector",
        source: "Toggle inspector",
    },
    Message {
        id: "shell.newtab.agent_settings",
        source: "Agent settings…",
    },
    Message {
        id: "shell.newtab.create_browser",
        source: "New Browser Tab",
    },
    Message {
        id: "shell.newtab.create_chat",
        source: "New chat",
    },
    Message {
        id: "shell.newtab.create_file",
        source: "New Markdown",
    },
    Message {
        id: "shell.newtab.create_settings",
        source: "Settings",
    },
    Message {
        id: "shell.newtab.create_terminal",
        source: "New Terminal",
    },
    Message {
        id: "shell.newtab.launch_agent",
        source: "Launch {name}",
    },
    Message {
        id: "shell.newtab.launch_agent_menu",
        source: "Launch agent",
    },
    Message {
        id: "shell.newtab.launch_model",
        source: "{name} · {model}",
    },
    Message {
        id: "shell.newtab.launched",
        source: "Launched {name}",
    },
    Message {
        id: "shell.newtab.new_browser",
        source: "New browser",
    },
    Message {
        id: "shell.newtab.new_chat",
        source: "New chat",
    },
    Message {
        id: "shell.newtab.new_file",
        source: "New file",
    },
    Message {
        id: "shell.newtab.new_terminal",
        source: "New terminal",
    },
    Message {
        id: "shell.newtab.new_workspace",
        source: "New workspace",
    },
    Message {
        id: "shell.newtab.no_agents",
        source: "No agents detected",
    },
    Message {
        id: "shell.newtab.recent",
        source: "Recent",
    },
    Message {
        id: "shell.newtab.search_placeholder",
        source: "Search, e.g. Opus 5.5…",
    },
    Message {
        id: "shell.newtab.search_web",
        source: "Search the web for “{query}”",
    },
    Message {
        id: "shell.newtab.session",
        source: "Session",
    },
    Message {
        id: "shell.newtab.settings",
        source: "Settings",
    },
    Message {
        id: "shell.newtab.tasks",
        source: "Tasks",
    },
    Message {
        id: "shell.panes.chat",
        source: "Chat",
    },
    Message {
        id: "shell.panes.chat_readonly",
        source: "Chat (read-only)",
    },
    Message {
        id: "shell.panes.empty",
        source: "Empty pane",
    },
    Message {
        id: "shell.panes.readonly",
        source: "Read-only · open in primary to reply",
    },
    Message {
        id: "shell.panes.session_missing",
        source: "Session not found",
    },
    Message {
        id: "shell.percent",
        source: "{pct}%",
    },
    Message {
        id: "shell.pet.aria",
        source: "Pet, {mood}",
    },
    Message {
        id: "shell.pet.hide_suffix",
        source: " — hide",
    },
    Message {
        id: "shell.popovers.agent_rate",
        source: "{provider} · {plan} · {percent}% used",
    },
    Message {
        id: "shell.popovers.agent_reset",
        source: "Resets in {span}",
    },
    Message {
        id: "shell.popovers.cached_tokens",
        source: "Cached tokens",
    },
    Message {
        id: "shell.popovers.close_menu",
        source: "Close menu",
    },
    Message {
        id: "shell.popovers.cost",
        source: "Cost",
    },
    Message {
        id: "shell.popovers.disconnected",
        source: "Disconnected",
    },
    Message {
        id: "shell.popovers.external_usage",
        source: "External agents",
    },
    Message {
        id: "shell.popovers.label_desc",
        source: "{label} · {desc}",
    },
    Message {
        id: "shell.popovers.listening",
        source: "{n} listening",
    },
    Message {
        id: "shell.popovers.manage_quick",
        source: "Manage quick commands…",
    },
    Message {
        id: "shell.popovers.model",
        source: "Model",
    },
    Message {
        id: "shell.popovers.name_detail",
        source: "{name} · {detail}",
    },
    Message {
        id: "shell.popovers.no_ports",
        source: "No listening ports in your workspaces",
    },
    Message {
        id: "shell.popovers.open",
        source: "open",
    },
    Message {
        id: "shell.popovers.open_port",
        source: "Open localhost:{port} in browser",
    },
    Message {
        id: "shell.popovers.port_kill_failed",
        source: "Couldn't stop the process on :{port}",
    },
    Message {
        id: "shell.popovers.port_killed",
        source: "Stopped the process on :{port}",
    },
    Message {
        id: "shell.popovers.ports",
        source: "Ports",
    },
    Message {
        id: "shell.popovers.provider",
        source: "Provider",
    },
    Message {
        id: "shell.popovers.quick_commands",
        source: "Quick commands",
    },
    Message {
        id: "shell.popovers.quick_count",
        source: "{n} saved",
    },
    Message {
        id: "shell.popovers.quick_run",
        source: "Run",
    },
    Message {
        id: "shell.popovers.quick_run_aria",
        source: "Run most recent quick command",
    },
    Message {
        id: "shell.popovers.span_hours_minutes",
        source: "{hours}h {rest}m",
    },
    Message {
        id: "shell.popovers.span_under_minute",
        source: "<1m",
    },
    Message {
        id: "shell.popovers.ssh_detail",
        source: "{user}@{host}:{port} · {status}",
    },
    Message {
        id: "shell.popovers.stop_port",
        source: "Stop process on :{port}",
    },
    Message {
        id: "shell.popovers.tokens",
        source: "Tokens",
    },
    Message {
        id: "shell.popovers.total",
        source: "Total",
    },
    Message {
        id: "shell.popovers.usage",
        source: "Usage",
    },
    Message {
        id: "shell.popovers.usage_app",
        source: "This app",
    },
    Message {
        id: "shell.popovers.usage_empty",
        source: "No usage yet",
    },
    Message {
        id: "shell.popovers.usage_session",
        source: "This session",
    },
    Message {
        id: "shell.rail.auto_hide",
        source: "Auto-hide rail",
    },
    Message {
        id: "shell.rail.automations",
        source: "Automations",
    },
    Message {
        id: "shell.rail.checkpoint",
        source: "{status} · {comment}",
    },
    Message {
        id: "shell.rail.clear_search",
        source: "Clear search",
    },
    Message {
        id: "shell.rail.go_back",
        source: "Go back",
    },
    Message {
        id: "shell.rail.go_forward",
        source: "Go forward",
    },
    Message {
        id: "shell.rail.inbox",
        source: "Inbox",
    },
    Message {
        id: "shell.rail.inbox_unread",
        source: "Inbox, {n} unread",
    },
    Message {
        id: "shell.rail.launch_agent",
        source: "Launch agent",
    },
    Message {
        id: "shell.rail.more",
        source: "More",
    },
    Message {
        id: "shell.rail.reveal",
        source: "Reveal current workspace",
    },
    Message {
        id: "shell.rail.search",
        source: "Search",
    },
    Message {
        id: "shell.rail.search_placeholder",
        source: "Search sessions and workspaces…",
    },
    Message {
        id: "shell.rail.sessions",
        source: "Sessions",
    },
    Message {
        id: "shell.rail.settings",
        source: "Settings",
    },
    Message {
        id: "shell.rail.split_terminal",
        source: "Split with terminal",
    },
    Message {
        id: "shell.rail.tasks",
        source: "Tasks",
    },
    Message {
        id: "shell.rail.terminal",
        source: "Terminal",
    },
    Message {
        id: "shell.rail.toggle_sidebar",
        source: "Toggle sidebar",
    },
    Message {
        id: "shell.rail.usage",
        source: "Usage",
    },
    Message {
        id: "shell.resize_inspector",
        source: "Resize inspector",
    },
    Message {
        id: "shell.resize_pane",
        source: "Resize pane",
    },
    Message {
        id: "shell.resize_sidebar",
        source: "Resize sidebar",
    },
    Message {
        id: "shell.sidebar.activity",
        source: "Activity",
    },
    Message {
        id: "shell.sidebar.agents",
        source: "Agents",
    },
    Message {
        id: "shell.sidebar.agents_summary",
        source: "{active} active · {total} total",
    },
    Message {
        id: "shell.sidebar.bots",
        source: "Bots",
    },
    Message {
        id: "shell.sidebar.checklist",
        source: "Onboarding checklist",
    },
    Message {
        id: "shell.sidebar.checklist_hide",
        source: "Hide",
    },
    Message {
        id: "shell.sidebar.collapse_section",
        source: "Collapse {title}",
    },
    Message {
        id: "shell.sidebar.drop_project_hint",
        source: "Add a folder as a new project on this computer",
    },
    Message {
        id: "shell.sidebar.drop_project_title",
        source: "Drop to add project",
    },
    Message {
        id: "shell.sidebar.expand_section",
        source: "Expand {title}",
    },
    Message {
        id: "shell.sidebar.new_bot",
        source: "New bot",
    },
    Message {
        id: "shell.sidebar.no_sessions",
        source: "No sessions match",
    },
    Message {
        id: "shell.sidebar.recent",
        source: "{n} recent",
    },
    Message {
        id: "shell.sidebar.remote_hosts",
        source: "Remote hosts",
    },
    Message {
        id: "shell.sidebar.remote_row",
        source: "{label} · {status}",
    },
    Message {
        id: "shell.sidebar.scroll_above",
        source: "{n} more above · scroll",
    },
    Message {
        id: "shell.sidebar.scroll_below",
        source: "{n} more below · scroll",
    },
    Message {
        id: "shell.sidebar.scroll_both",
        source: "{above} above · {below} below · scroll",
    },
    Message {
        id: "shell.sidebar.sessions",
        source: "Sessions",
    },
    Message {
        id: "shell.sidebar.sessions_filtered",
        source: "{shown} of {total}",
    },
    Message {
        id: "shell.sidebar.sessions_total",
        source: "{n} total",
    },
    Message {
        id: "shell.status.accounts",
        source: "Accounts: {name}",
    },
    Message {
        id: "shell.status.accounts_title",
        source: "Accounts",
    },
    Message {
        id: "shell.status.agents_busy",
        source: "{n, plural, one {# agent} other {# agents}} · {status}",
    },
    Message {
        id: "shell.status.agents_count",
        source: "Agents",
    },
    Message {
        id: "shell.status.attention",
        source: "{n} need attention",
    },
    Message {
        id: "shell.status.attention_pill",
        source: "Agents needing you",
    },
    Message {
        id: "shell.status.attention_title",
        source: "Needs you",
    },
    Message {
        id: "shell.status.caffeinate",
        source: "Keep computer awake: {mode}",
    },
    Message {
        id: "shell.status.caffeinate_title",
        source: "Keep computer awake",
    },
    Message {
        id: "shell.status.cwd",
        source: "Files · {cwd}",
    },
    Message {
        id: "shell.status.hide_pet",
        source: "Hide pet",
    },
    Message {
        id: "shell.status.keepawake_always",
        source: "On",
    },
    Message {
        id: "shell.status.keepawake_always_desc",
        source: "Keep this computer awake continuously",
    },
    Message {
        id: "shell.status.keepawake_busy",
        source: "Auto",
    },
    Message {
        id: "shell.status.keepawake_busy_desc",
        source: "Stay awake while an agent is working",
    },
    Message {
        id: "shell.status.keepawake_off",
        source: "Off",
    },
    Message {
        id: "shell.status.keepawake_off_desc",
        source: "Allow normal system sleep behavior",
    },
    Message {
        id: "shell.status.listening_ports",
        source: "Listening ports: {text}",
    },
    Message {
        id: "shell.status.memory",
        source: "Memory",
    },
    Message {
        id: "shell.status.no_attention",
        source: "Nothing needs you",
    },
    Message {
        id: "shell.status.open_commit",
        source: "Open commit · {commit}",
    },
    Message {
        id: "shell.status.pet_label",
        source: "{label} · {text}",
    },
    Message {
        id: "shell.status.ports",
        source: "{n, plural, one {1 port} other {# ports}}",
    },
    Message {
        id: "shell.status.ports_zero",
        source: "Ports — {n} listening",
    },
    Message {
        id: "shell.status.remaining_left",
        source: "{remaining} left",
    },
    Message {
        id: "shell.status.resources",
        source: "Resources",
    },
    Message {
        id: "shell.status.resources_title",
        source: "Resource usage",
    },
    Message {
        id: "shell.status.sessions_count",
        source: "Sessions",
    },
    Message {
        id: "shell.status.show_files",
        source: "Show workspace files: {cwd}",
    },
    Message {
        id: "shell.status.show_pet",
        source: "Show pet",
    },
    Message {
        id: "shell.status.ssh",
        source: "SSH",
    },
    Message {
        id: "shell.status.ssh_none",
        source: "No SSH hosts saved",
    },
    Message {
        id: "shell.status.ssh_status_connected",
        source: "connected",
    },
    Message {
        id: "shell.status.ssh_status_disconnected",
        source: "disconnected",
    },
    Message {
        id: "shell.status.ssh_title",
        source: "SSH hosts",
    },
    Message {
        id: "shell.status.terminals_count",
        source: "Terminal processes",
    },
    Message {
        id: "shell.status.tokens_total",
        source: "Tokens: {value}",
    },
    Message {
        id: "shell.status.usage",
        source: "Usage: {text}",
    },
    Message {
        id: "shell.status.usage_accounts",
        source: "Profiles",
    },
    Message {
        id: "shell.status.usage_cost",
        source: "Cost",
    },
    Message {
        id: "shell.status.usage_limit_active",
        source: "{kind} · {status}",
    },
    Message {
        id: "shell.status.usage_no_limit",
        source: "No provider rate-limit headers yet",
    },
    Message {
        id: "shell.status.usage_provider",
        source: "Provider",
    },
    Message {
        id: "shell.status.usage_quota",
        source: "Rate limit",
    },
    Message {
        id: "shell.status.usage_remaining",
        source: "{remaining} of {limit} remaining",
    },
    Message {
        id: "shell.status.usage_remaining_only",
        source: "{remaining} remaining",
    },
    Message {
        id: "shell.status.usage_reset",
        source: "Resets in {time}",
    },
    Message {
        id: "shell.status.usage_reset_label",
        source: "Reset",
    },
    Message {
        id: "shell.status.usage_retry",
        source: "Retry in {n}s",
    },
    Message {
        id: "shell.status.usage_retry_label",
        source: "Retry",
    },
    Message {
        id: "shell.status.usage_tokens",
        source: "Tokens",
    },
    Message {
        id: "shell.status.usage_used",
        source: "{pct}% used",
    },
    Message {
        id: "shell.status.usage_used_unit",
        source: "Used",
    },
    Message {
        id: "shell.tabs.close_split",
        source: "Close split pane: {title}",
    },
    Message {
        id: "shell.tabs.close_tab",
        source: "Close tab {title}",
    },
    Message {
        id: "shell.tabs.new_session",
        source: "New session",
    },
    Message {
        id: "shell.tabs.new_tab",
        source: "New tab",
    },
    Message {
        id: "shell.tabs.session_tabs",
        source: "Session tabs",
    },
    Message {
        id: "shell.tabs.show_more",
        source: "{n, plural, one {Show # more tab} other {Show # more tabs}}",
    },
    Message {
        id: "shell.tabs.split_pane",
        source: "split pane",
    },
    Message {
        id: "shell.tabs.tabs",
        source: "Tabs",
    },
    Message {
        id: "shell.tabs.toggle_split",
        source: "Toggle split orientation",
    },
    Message {
        id: "shell.window.close",
        source: "Close window",
    },
    Message {
        id: "shell.window.fullscreen",
        source: "Toggle full screen",
    },
    Message {
        id: "shell.window.maximize",
        source: "Maximize window",
    },
    Message {
        id: "shell.window.minimize",
        source: "Minimize window",
    },
    Message {
        id: "shell.workspaces.agent_working",
        source: "Agent working",
    },
    Message {
        id: "shell.workspaces.agents_running",
        source: "{n, plural, one {# agent running} other {# agents running}}",
    },
    Message {
        id: "shell.workspaces.board",
        source: "Workspace board",
    },
    Message {
        id: "shell.workspaces.card_aria",
        source: "{name}, {branch}{current}{pr}",
    },
    Message {
        id: "shell.workspaces.cleanup",
        source: "Clean up workspaces",
    },
    Message {
        id: "shell.workspaces.collapse",
        source: "Collapse",
    },
    Message {
        id: "shell.workspaces.current",
        source: ", current",
    },
    Message {
        id: "shell.workspaces.detached",
        source: "detached HEAD",
    },
    Message {
        id: "shell.workspaces.empty_active",
        source: "No workspaces match",
    },
    Message {
        id: "shell.workspaces.empty_archived",
        source: "No archived workspaces",
    },
    Message {
        id: "shell.workspaces.empty_sleeping",
        source: "No sleeping workspaces",
    },
    Message {
        id: "shell.workspaces.expand",
        source: "Expand",
    },
    Message {
        id: "shell.workspaces.filter_active",
        source: "Active",
    },
    Message {
        id: "shell.workspaces.filter_archived",
        source: "Archived",
    },
    Message {
        id: "shell.workspaces.filter_sleeping",
        source: "Sleeping",
    },
    Message {
        id: "shell.workspaces.group_aria",
        source: "{action} {name}, {n} workspaces",
    },
    Message {
        id: "shell.workspaces.group_repo",
        source: "Group by repository",
    },
    Message {
        id: "shell.workspaces.mark_aria",
        source: "{agent} {state}",
    },
    Message {
        id: "shell.workspaces.mark_done",
        source: "done",
    },
    Message {
        id: "shell.workspaces.mark_failed",
        source: "failed",
    },
    Message {
        id: "shell.workspaces.mark_waiting",
        source: "waiting for you",
    },
    Message {
        id: "shell.workspaces.mark_working",
        source: "working",
    },
    Message {
        id: "shell.workspaces.missing",
        source: "folder missing",
    },
    Message {
        id: "shell.workspaces.more",
        source: "{n} more · collapse groups",
    },
    Message {
        id: "shell.workspaces.needs_you",
        source: "Needs you",
    },
    Message {
        id: "shell.workspaces.new",
        source: "New workspace",
    },
    Message {
        id: "shell.workspaces.none_found",
        source: "No workspaces found",
    },
    Message {
        id: "shell.workspaces.pr_aria",
        source: ", PR {label} {state}{checks}",
    },
    Message {
        id: "shell.workspaces.pr_checks",
        source: ", checks {checks}",
    },
    Message {
        id: "shell.workspaces.projects",
        source: "Projects",
    },
    Message {
        id: "shell.workspaces.show_active",
        source: "Show active workspaces",
    },
    Message {
        id: "shell.workspaces.show_archived",
        source: "Show archived workspaces",
    },
    Message {
        id: "shell.workspaces.show_flat",
        source: "Show a flat list",
    },
    Message {
        id: "shell.workspaces.show_sleeping",
        source: "Show sleeping workspaces",
    },
    Message {
        id: "shell.workspaces.title",
        source: "Workspaces",
    },
    Message {
        id: "skills.args",
        source: "args: {hint}",
    },
    Message {
        id: "skills.clear",
        source: "Clear",
    },
    Message {
        id: "skills.disable",
        source: "Disable",
    },
    Message {
        id: "skills.disabled",
        source: "disabled",
    },
    Message {
        id: "skills.empty_hint",
        source: "Add a SKILL.md under .claude/skills, .agents/skills or .lumen/skills, or a markdown file under commands.",
    },
    Message {
        id: "skills.empty_new_hint",
        source: "New skill and New command create a templated file in this workspace's .lumen folder.",
    },
    Message {
        id: "skills.empty_title",
        source: "No skills or commands yet",
    },
    Message {
        id: "skills.enable",
        source: "Enable",
    },
    Message {
        id: "skills.enabled_n",
        source: "{enabled}/{total} enabled",
    },
    Message {
        id: "skills.filter",
        source: "Show: {label}",
    },
    Message {
        id: "skills.freshness.up_to_date",
        source: "Up to date",
    },
    Message {
        id: "skills.freshness.update_available",
        source: "Update available",
    },
    Message {
        id: "skills.import_executables",
        source: "Executables",
    },
    Message {
        id: "skills.import_flag_executable",
        source: " · executable",
    },
    Message {
        id: "skills.import_flag_script",
        source: " · script",
    },
    Message {
        id: "skills.import_freshness",
        source: "Freshness",
    },
    Message {
        id: "skills.import_more",
        source: "+{n} more",
    },
    Message {
        id: "skills.import_no_scripts",
        source: "No scripts or executables",
    },
    Message {
        id: "skills.import_preview_title",
        source: "Skill import preview",
    },
    Message {
        id: "skills.import_review",
        source: "Review every file before trusting this source.",
    },
    Message {
        id: "skills.import_scripts",
        source: "Scripts",
    },
    Message {
        id: "skills.import_secrets",
        source: "Secrets detected",
    },
    Message {
        id: "skills.import_source_summary",
        source: "{kind} · {url} · {files} files · {bytes} bytes",
    },
    Message {
        id: "skills.import_trust",
        source: "Trust and install",
    },
    Message {
        id: "skills.import_warning",
        source: "This source includes scripts or executables. Install it only if you trust where it came from.",
    },
    Message {
        id: "skills.install",
        source: "Install",
    },
    Message {
        id: "skills.install_cancel",
        source: "Cancel",
    },
    Message {
        id: "skills.install_confirm",
        source: "Install skill",
    },
    Message {
        id: "skills.install_detail",
        source: "Install a skill from a git URL or a local folder into this workspace.",
    },
    Message {
        id: "skills.install_hint",
        source: "Accepts https://host/repo.git or /path/to/skill-folder",
    },
    Message {
        id: "skills.install_placeholder",
        source: "git URL or local path",
    },
    Message {
        id: "skills.install_title",
        source: "Install skill",
    },
    Message {
        id: "skills.list_label",
        source: "Skills and commands",
    },
    Message {
        id: "skills.new_command",
        source: "New command",
    },
    Message {
        id: "skills.new_skill",
        source: "New skill",
    },
    Message {
        id: "skills.no_description",
        source: "(no description)",
    },
    Message {
        id: "skills.off",
        source: "Off",
    },
    Message {
        id: "skills.on",
        source: "On",
    },
    Message {
        id: "skills.open",
        source: "Open",
    },
    Message {
        id: "skills.refresh",
        source: "Refresh",
    },
    Message {
        id: "skills.row_aria",
        source: "{kind} {name}",
    },
    Message {
        id: "skills.scope.plugin",
        source: "Plugin",
    },
    Message {
        id: "skills.scope.user",
        source: "user",
    },
    Message {
        id: "skills.scope.workspace",
        source: "workspace",
    },
    Message {
        id: "skills.search_placeholder",
        source: "Search skills and commands (type to filter)",
    },
    Message {
        id: "skills.share",
        source: "Share",
    },
    Message {
        id: "skills.share_close",
        source: "Done",
    },
    Message {
        id: "skills.share_detail",
        source: "A shareable copy of the skill was written and its path copied to the clipboard.",
    },
    Message {
        id: "skills.share_title",
        source: "Share skill",
    },
    Message {
        id: "skills.shown_n",
        source: "{n} shown · type to search names, descriptions and roots",
    },
    Message {
        id: "skills.update",
        source: "Update",
    },
    Message {
        id: "state.dictation.cancelled",
        source: "Dictation cancelled",
    },
    Message {
        id: "state.dictation.discarded",
        source: "Dictation finished after the active session changed; the text was discarded.",
    },
    Message {
        id: "state.dictation.done",
        source: "Dictated {chars} characters",
    },
    Message {
        id: "state.dictation.endpoint_failed",
        source: "Transcription failed: {problem}",
    },
    Message {
        id: "state.dictation.endpoint_no_key",
        source: "No provider API key is configured for transcription. Set OPENGATEWAY_API_KEY or OPENAI_API_KEY, or use local Whisper.",
    },
    Message {
        id: "state.dictation.endpoint_problem",
        source: "Transcription endpoint problem: {problem}",
    },
    Message {
        id: "state.dictation.endpoint_saved",
        source: "Transcription endpoint saved",
    },
    Message {
        id: "state.dictation.engine_set",
        source: "Dictation engine: {engine}",
    },
    Message {
        id: "state.dictation.hold_too_short",
        source: "Hold the shortcut longer to dictate.",
    },
    Message {
        id: "state.dictation.language_set",
        source: "Dictation language: {language}",
    },
    Message {
        id: "state.dictation.local_failed",
        source: "Local transcription failed: {detail}",
    },
    Message {
        id: "state.dictation.local_model_missing",
        source: "Whisper model not found at {path}. Check the path in Settings > Chat & agent.",
    },
    Message {
        id: "state.dictation.local_no_binary",
        source: "Local Whisper is not installed. Install whisper.cpp so whisper-cli is on PATH, or set an endpoint.",
    },
    Message {
        id: "state.dictation.local_no_model",
        source: "Local Whisper has no model path. Set the Whisper model path in Settings > Chat & agent.",
    },
    Message {
        id: "state.dictation.local_start_failed",
        source: "Could not start whisper-cli: {detail}",
    },
    Message {
        id: "state.dictation.local_timeout",
        source: "Local transcription timed out.",
    },
    Message {
        id: "state.dictation.local_unavailable",
        source: "Local Whisper is unavailable.",
    },
    Message {
        id: "state.dictation.model_saved",
        source: "Transcription model saved",
    },
    Message {
        id: "state.dictation.no_microphone",
        source: "No microphone was found. Connect a microphone and check the system input device.",
    },
    Message {
        id: "state.dictation.no_recorder",
        source: "No audio recorder found. Install ffmpeg or sox (arecord or parecord on Linux) and try again.",
    },
    Message {
        id: "state.dictation.no_speech",
        source: "No speech was recognized.",
    },
    Message {
        id: "state.dictation.permission_linux",
        source: "Microphone access is blocked or no audio server is reachable. Check PipeWire or PulseAudio and audio device permissions.",
    },
    Message {
        id: "state.dictation.permission_macos",
        source: "Microphone access is blocked. Open System Settings > Privacy & Security > Microphone, allow Lumen and the recorder or terminal, then try again.",
    },
    Message {
        id: "state.dictation.permission_other",
        source: "Microphone access is blocked. Allow microphone access in system privacy settings.",
    },
    Message {
        id: "state.dictation.permission_windows",
        source: "Microphone access is blocked. Open Settings > Privacy & security > Microphone, allow desktop apps, then try again.",
    },
    Message {
        id: "state.dictation.read_failed",
        source: "Could not read the recording: {detail}",
    },
    Message {
        id: "state.dictation.recorder_failed",
        source: "Audio recording failed: {detail}",
    },
    Message {
        id: "state.dictation.recorder_produced_nothing",
        source: "{program} produced no audio.",
    },
    Message {
        id: "state.dictation.recorder_start_failed",
        source: "Could not start the audio recorder: {detail}",
    },
    Message {
        id: "state.dictation.recording_hint",
        source: "Recording… Press Ctrl+Shift+M or Stop to transcribe, Esc to cancel.",
    },
    Message {
        id: "state.dictation.silence_stop_off",
        source: "Silence auto-stop off",
    },
    Message {
        id: "state.dictation.silence_stop_on",
        source: "Silence auto-stop on",
    },
    Message {
        id: "state.dictation.thread_failed",
        source: "Could not start dictation: {err}",
    },
    Message {
        id: "state.dictation.too_long",
        source: "The recording is too large to transcribe (limit {limit} bytes).",
    },
    Message {
        id: "state.dictation.transcribing",
        source: "Transcribing…",
    },
    Message {
        id: "state.dictation.whisper_model_saved",
        source: "Whisper model path saved",
    },
    Message {
        id: "state.msg.a_commit_message_is_already_being_drafted",
        source: "A commit message is already being drafted",
    },
    Message {
        id: "state.msg.a_file_operation_stopped_unexpectedly",
        source: "A file operation stopped unexpectedly",
    },
    Message {
        id: "state.msg.a_file_operation_stopped_unexpectedly_2",
        source: "A file operation stopped unexpectedly.",
    },
    Message {
        id: "state.msg.a_forge_action_is_already_running",
        source: "A forge action is already running",
    },
    Message {
        id: "state.msg.a_native_program_must_be_built_first_debug_lldb_dap_prog_5bbcd20",
        source: "A native program must be built first: /debug lldb-dap <program>, or a launch.json",
    },
    Message {
        id: "state.msg.a_skill_with_that_name_already_exists",
        source: "A skill with that name already exists",
    },
    Message {
        id: "state.msg.account_profile_name",
        source: "Account profile: {name}",
    },
    Message {
        id: "state.msg.active_project_id",
        source: "Active project: {id}",
    },
    Message {
        id: "state.msg.add_a_name_rel",
        source: "Add a name: {rel}",
    },
    Message {
        id: "state.msg.added_a_review_note",
        source: "Added a review note",
    },
    Message {
        id: "state.msg.added_automation_arg0_disabled",
        source: "Added automation {arg0} (disabled)",
    },
    Message {
        id: "state.msg.address_is_empty",
        source: "address is empty",
    },
    Message {
        id: "state.msg.agent_cli_detection_failed",
        source: "Agent CLI detection failed",
    },
    Message {
        id: "state.msg.agent_is_turned_off_in_settings",
        source: "{name} is turned off in Settings",
    },
    Message {
        id: "state.msg.agent_status_hooks_disabled",
        source: "Agent status hooks removed.",
    },
    Message {
        id: "state.msg.agent_status_hooks_enabled",
        source: "Agent status hooks installed.",
    },
    Message {
        id: "state.msg.agent_status_hooks_failed",
        source: "Could not install agent status hooks: {err}",
    },
    Message {
        id: "state.msg.all_breakpoints_removed",
        source: "All breakpoints removed",
    },
    Message {
        id: "state.msg.already_at_first_history_entry",
        source: "Already at first history entry",
    },
    Message {
        id: "state.msg.already_at_latest_history_entry",
        source: "Already at latest history entry",
    },
    Message {
        id: "state.msg.amended_and_pushed",
        source: "Amended and pushed",
    },
    Message {
        id: "state.msg.amended_the_last_commit",
        source: "Amended the last commit",
    },
    Message {
        id: "state.msg.an_agent_command_is_already_running",
        source: "An install or update is already running",
    },
    Message {
        id: "state.msg.annotation_error_err",
        source: "Annotation error: {err}",
    },
    Message {
        id: "state.msg.another_automation_is_still_running_its_precheck",
        source: "another automation is still running its precheck",
    },
    Message {
        id: "state.msg.another_edit_is_still_being_applied",
        source: "another edit is still being applied",
    },
    Message {
        id: "state.msg.another_git_command_is_running",
        source: "Another git command is running",
    },
    Message {
        id: "state.msg.answer_every_question",
        source: "Answer every question first",
    },
    Message {
        id: "state.msg.answered_request_id",
        source: "Answered agent request #{id}",
    },
    Message {
        id: "state.msg.appended",
        source: "appended",
    },
    Message {
        id: "state.msg.approval_id_is_no_longer_pending",
        source: "Approval #{id} is no longer pending",
    },
    Message {
        id: "state.msg.approval_needed_tool",
        source: "Approval needed · {tool}",
    },
    Message {
        id: "state.msg.approvals_arg0",
        source: "Approvals: {arg0}",
    },
    Message {
        id: "state.msg.approved_n_hunk_s_of_tool_call_id",
        source: "Approved {n} hunk(s) of tool call #{id}",
    },
    Message {
        id: "state.msg.approved_tool_call_id",
        source: "Approved tool call #{id}",
    },
    Message {
        id: "state.msg.arg0",
        source: "{arg0}…",
    },
    Message {
        id: "state.msg.arg0_arg1",
        source: "{arg0} {arg1}",
    },
    Message {
        id: "state.msg.arg0_arg1_arg2",
        source: "{arg0} {arg1} · {arg2}",
    },
    Message {
        id: "state.msg.arg0_arg1_arg2_2",
        source: "{arg0}:{arg1} {arg2}",
    },
    Message {
        id: "state.msg.arg0_arg1_running_arg2",
        source: "{arg0} #{arg1} running · {arg2}",
    },
    Message {
        id: "state.msg.arg0_arg1_selected_note_text_to_send_feedback",
        source: "{arg0}:{arg1} selected · /note <text> to send feedback",
    },
    Message {
        id: "state.msg.arg0_arg1_stopped",
        source: "{arg0} #{arg1} stopped",
    },
    Message {
        id: "state.msg.arg0_changed_on_disk_overwrite_or_reload",
        source: "{arg0} changed on disk · Overwrite or Reload",
    },
    Message {
        id: "state.msg.arg0_changed_on_disk_reloaded",
        source: "{arg0} changed on disk · reloaded",
    },
    Message {
        id: "state.msg.arg0_changed_on_disk_save_to_overwrite_reload_to_reload",
        source: "{arg0} changed on disk · /save! to overwrite · /reload to reload",
    },
    Message {
        id: "state.msg.arg0_count_items",
        source: "{arg0} · {count} items",
    },
    Message {
        id: "state.msg.arg0_cursors",
        source: "{arg0} cursors",
    },
    Message {
        id: "state.msg.arg0_cursors_arg1_selected",
        source: "{arg0} cursors · {arg1} selected",
    },
    Message {
        id: "state.msg.arg0_failed_summary",
        source: "{arg0} failed · {summary}",
    },
    Message {
        id: "state.msg.arg0_for_arg1",
        source: "{arg0} for '{arg1}'",
    },
    Message {
        id: "state.msg.arg0_has_nothing_to_run",
        source: "{arg0} has nothing to run",
    },
    Message {
        id: "state.msg.arg0_is_larger_than_arg1_kb_it_stays_read_only_in_the_vi_3287ef3",
        source: "{arg0} is larger than {arg1} KB: it stays read-only in the viewer (no editing, no language server)",
    },
    Message {
        id: "state.msg.arg0_is_not_available_reason",
        source: "{arg0} is not available: {reason}",
    },
    Message {
        id: "state.msg.arg0_isn_t_installed_arg1",
        source: "{arg0} isn't installed · {arg1}",
    },
    Message {
        id: "state.msg.arg0_match_arg1_arg2_at_line_arg3",
        source: "{arg0}: match {arg1}/{arg2} at line {arg3}",
    },
    Message {
        id: "state.msg.arg0_notifications_arg1",
        source: "{arg0} notifications {arg1}",
    },
    Message {
        id: "state.msg.arg0_sound_arg1",
        source: "{arg0} sound: {arg1}",
    },
    Message {
        id: "state.msg.arg0_workspace_changed_bridge_not_attached",
        source: "{arg0} · workspace changed, bridge not attached",
    },
    Message {
        id: "state.msg.at_most_max_images_per_message_images_per_message",
        source: "At most {MAX_IMAGES_PER_MESSAGE} images per message",
    },
    Message {
        id: "state.msg.attach_picker_unavailable",
        source: "No file chooser is available on this system.",
    },
    Message {
        id: "state.msg.attached_arg0",
        source: "Attached {arg0}",
    },
    Message {
        id: "state.msg.attached_image_name",
        source: "Attached image {name}",
    },
    Message {
        id: "state.msg.automation_deleted_id",
        source: "Deleted automation {id}",
    },
    Message {
        id: "state.msg.automation_error_err",
        source: "Automation error: {err}",
    },
    Message {
        id: "state.msg.automation_id_arg0",
        source: "Automation {id} {arg0}",
    },
    Message {
        id: "state.msg.automation_id_checking",
        source: "Automation {id} · checking",
    },
    Message {
        id: "state.msg.automation_id_status_detail",
        source: "Automation {id} · {status}{detail}",
    },
    Message {
        id: "state.msg.automation_id_status_workspace_workspace",
        source: "Automation {id} · {status} · workspace {workspace}",
    },
    Message {
        id: "state.msg.automation_saved_name",
        source: "Saved automation {name}",
    },
    Message {
        id: "state.msg.automation_workspace_could_not_be_activated_path",
        source: "automation workspace could not be activated: {path}",
    },
    Message {
        id: "state.msg.automation_workspace_is_not_a_directory_path",
        source: "automation workspace is not a directory: {path}",
    },
    Message {
        id: "state.msg.automations_refreshed",
        source: "Automations refreshed",
    },
    Message {
        id: "state.msg.background_command_failed",
        source: "Background command failed",
    },
    Message {
        id: "state.msg.background_command_failed_arg0",
        source: "Background command failed: {arg0}",
    },
    Message {
        id: "state.msg.bell_in_cwd",
        source: "Bell in {cwd}",
    },
    Message {
        id: "state.msg.bell_in_terminal",
        source: "Bell in terminal",
    },
    Message {
        id: "state.msg.binary_file_copy_is_unavailable",
        source: "Binary file: copy is unavailable",
    },
    Message {
        id: "state.msg.binary_files_cannot_be_edited",
        source: "Binary files cannot be edited",
    },
    Message {
        id: "state.msg.blocked_outside_workspace_path",
        source: "Blocked (outside workspace): {path}",
    },
    Message {
        id: "state.msg.blocked_secret_file_path",
        source: "Blocked (secret file): {path}",
    },
    Message {
        id: "state.msg.blocked_secret_path_path",
        source: "Blocked (secret path): {path}",
    },
    Message {
        id: "state.msg.bookmark_removed",
        source: "Bookmark removed",
    },
    Message {
        id: "state.msg.bookmark_saved",
        source: "Bookmark saved",
    },
    Message {
        id: "state.msg.breakpoint_removed_from_line_arg0",
        source: "Breakpoint removed from line {arg0}",
    },
    Message {
        id: "state.msg.breakpoint_set_on_line_arg0",
        source: "Breakpoint set on line {arg0}",
    },
    Message {
        id: "state.msg.breakpoints_were_not_saved_err",
        source: "Breakpoints were not saved: {err}",
    },
    Message {
        id: "state.msg.broadcast_input_off_for_this_terminal_pane",
        source: "Broadcast input off for this terminal pane",
    },
    Message {
        id: "state.msg.broadcast_input_on_for_this_terminal_pane",
        source: "Broadcast input on for this terminal pane",
    },
    Message {
        id: "state.msg.browser",
        source: "Browser",
    },
    Message {
        id: "state.msg.browser_bridge_detached",
        source: "Browser bridge detached",
    },
    Message {
        id: "state.msg.browser_err",
        source: "Browser: {err}",
    },
    Message {
        id: "state.msg.browser_history_error_err",
        source: "Browser history error: {err}",
    },
    Message {
        id: "state.msg.browser_new_tab",
        source: "New tab",
    },
    Message {
        id: "state.msg.browser_open_external_failed",
        source: "Could not open the default browser",
    },
    Message {
        id: "state.msg.browser_opened_external",
        source: "Opened in the default browser",
    },
    Message {
        id: "state.msg.busy_press_esc_or_stop_first",
        source: "Busy — press Esc or /stop first",
    },
    Message {
        id: "state.msg.busy_stop_or_wait_first",
        source: "Busy — stop or wait first",
    },
    Message {
        id: "state.msg.cancelled",
        source: "Cancelled",
    },
    Message {
        id: "state.msg.cancelled_count_items_of_shown_were_already_deleted",
        source: "Cancelled · {count} items of {shown} were already deleted",
    },
    Message {
        id: "state.msg.cancelled_shown_was_not_created",
        source: "Cancelled · {shown} was not created",
    },
    Message {
        id: "state.msg.cannot_duplicate_a_link_rel",
        source: "Cannot duplicate a link: {rel}",
    },
    Message {
        id: "state.msg.cannot_inspect_path",
        source: "Cannot inspect: {path}",
    },
    Message {
        id: "state.msg.cannot_move_path_into_itself",
        source: "Cannot move {path} into itself",
    },
    Message {
        id: "state.msg.cannot_move_the_only_primary_tab_into_a_split_pane",
        source: "Cannot move the only primary tab into a split pane",
    },
    Message {
        id: "state.msg.cannot_open_default_app_err",
        source: "Cannot open the default app: {err}",
    },
    Message {
        id: "state.msg.cannot_read_path_err",
        source: "Cannot read {path}: {err}",
    },
    Message {
        id: "state.msg.cannot_rename_here_err",
        source: "Cannot rename here: {err}",
    },
    Message {
        id: "state.msg.cannot_restore_a_file_over_directory_path",
        source: "cannot restore a file over directory: {path}",
    },
    Message {
        id: "state.msg.cannot_split_a_single_tab_pane_by_itself",
        source: "Cannot split a single-tab pane by itself",
    },
    Message {
        id: "state.msg.captured_annotation_id",
        source: "Captured annotation {id}",
    },
    Message {
        id: "state.msg.captured_design_annotation_id",
        source: "Captured design annotation {id}",
    },
    Message {
        id: "state.msg.changed_verb_arg0",
        source: "{changed_verb} {arg0}",
    },
    Message {
        id: "state.msg.chat_is_running_close_the_tab_again_to_stop_it",
        source: "Chat is running · close the tab again to stop it",
    },
    Message {
        id: "state.msg.check_out_a_branch_before_pushing",
        source: "Check out a branch before pushing",
    },
    Message {
        id: "state.msg.checkpoint_arg0_arg1",
        source: "Checkpoint {arg0} · {arg1}",
    },
    Message {
        id: "state.msg.checkpoint_path_has_a_file_as_a_parent_relative",
        source: "checkpoint path has a file as a parent: {relative}",
    },
    Message {
        id: "state.msg.checks_failed_err",
        source: "Checks failed: {err}",
    },
    Message {
        id: "state.msg.checks_loaded_count",
        source: "Checks loaded: {count}",
    },
    Message {
        id: "state.msg.cleared_console_and_network_logs",
        source: "Cleared console and network logs",
    },
    Message {
        id: "state.msg.cleared_finished_agents",
        source: "Cleared finished agents",
    },
    Message {
        id: "state.msg.cleared_what",
        source: "Cleared {what}",
    },
    Message {
        id: "state.msg.click_a_line_of_the_diff_first",
        source: "Click a line of the diff first",
    },
    Message {
        id: "state.msg.click_an_element_on_the_page_esc_cancels",
        source: "Click an element on the page. Esc cancels.",
    },
    Message {
        id: "state.msg.clipboard_holds_no_image",
        source: "Clipboard holds no image",
    },
    Message {
        id: "state.msg.clipboard_image_paste_failed_error",
        source: "Clipboard image paste failed: {error}",
    },
    Message {
        id: "state.msg.clipboard_image_reader_stopped",
        source: "Clipboard image reader stopped",
    },
    Message {
        id: "state.msg.clipboard_is_empty",
        source: "Clipboard is empty",
    },
    Message {
        id: "state.msg.clipboard_unavailable",
        source: "Clipboard unavailable",
    },
    Message {
        id: "state.msg.closed_arg0_other_tabs",
        source: "Closed {arg0} other tabs",
    },
    Message {
        id: "state.msg.closed_arg0_tabs",
        source: "Closed {arg0} tabs",
    },
    Message {
        id: "state.msg.closed_buffer",
        source: "Closed buffer",
    },
    Message {
        id: "state.msg.closed_terminal_tab",
        source: "Closed terminal tab",
    },
    Message {
        id: "state.msg.code_action_discarded_the_buffer_changed_meanwhile",
        source: "Code action discarded · the buffer changed meanwhile",
    },
    Message {
        id: "state.msg.code_actions_enter_runs_esc_closes",
        source: "Code actions · Enter runs · Esc closes",
    },
    Message {
        id: "state.msg.collapsed_folders",
        source: "Collapsed folders",
    },
    Message {
        id: "state.msg.column_selection_cleared",
        source: "Column selection cleared",
    },
    Message {
        id: "state.msg.command_done",
        source: "Command done",
    },
    Message {
        id: "state.msg.command_is_not_on_path_install",
        source: "`{command}` is not on PATH: {install}",
    },
    Message {
        id: "state.msg.comment_failed_err",
        source: "Comment failed: {err}",
    },
    Message {
        id: "state.msg.comment_posted",
        source: "Comment posted",
    },
    Message {
        id: "state.msg.commented_lines",
        source: "Commented lines",
    },
    Message {
        id: "state.msg.commit",
        source: "Commit",
    },
    Message {
        id: "state.msg.commit_commit_is_empty",
        source: "Commit {commit} is empty",
    },
    Message {
        id: "state.msg.commit_message_request_failed_detail",
        source: "Commit message request failed: {detail}",
    },
    Message {
        id: "state.msg.commit_view_finished_after_the_workspace_changed",
        source: "Commit view finished after the workspace changed",
    },
    Message {
        id: "state.msg.committed",
        source: "Committed",
    },
    Message {
        id: "state.msg.committed_and_pushed",
        source: "Committed and pushed",
    },
    Message {
        id: "state.msg.compacted_context",
        source: "Compacted context",
    },
    Message {
        id: "state.msg.compacted_session_context_before_after_messages",
        source: "Compacted session context: {before} → {after} messages",
    },
    Message {
        id: "state.msg.compacted_session_context_locally_before_after_messages",
        source: "Compacted session context locally: {before} → {after} messages",
    },
    Message {
        id: "state.msg.compacting_context",
        source: "Compacting context…",
    },
    Message {
        id: "state.msg.compacting_context_2",
        source: "Compacting context",
    },
    Message {
        id: "state.msg.compaction_already_running",
        source: "Compaction already running…",
    },
    Message {
        id: "state.msg.compaction_model_failed_error_using_a_local_summary",
        source: "Compaction model failed ({error}); using a local summary",
    },
    Message {
        id: "state.msg.compaction_stopped_session_no_longer_exists",
        source: "Compaction stopped: session no longer exists",
    },
    Message {
        id: "state.msg.companion_did_not_start_err",
        source: "Companion did not start: {err}",
    },
    Message {
        id: "state.msg.companion_started_enter_the_code_on_your_phone",
        source: "Companion started · enter the code on your phone",
    },
    Message {
        id: "state.msg.companion_stopped",
        source: "Companion stopped",
    },
    Message {
        id: "state.msg.compare_binary_on_disk",
        source: "The file on disk is not text and cannot be compared.",
    },
    Message {
        id: "state.msg.compare_failed_err",
        source: "Cannot compare: {err}",
    },
    Message {
        id: "state.msg.compound_arg0_lists_no_configurations",
        source: "Compound `{arg0}` lists no configurations",
    },
    Message {
        id: "state.msg.compound_arg0_no_launch_configuration_named_member",
        source: "Compound `{arg0}`: no launch configuration named `{member}`",
    },
    Message {
        id: "state.msg.computer_use_released",
        source: "Computer use released",
    },
    Message {
        id: "state.msg.computer_use_stopped",
        source: "Computer use stopped",
    },
    Message {
        id: "state.msg.configuration_arg0_no_debug_adapter_for_type_arg1_arg2",
        source: "Configuration `{arg0}`: no debug adapter for type `{arg1}` ({arg2})",
    },
    Message {
        id: "state.msg.confirm_merge_of_arg0_click_merge_again",
        source: "Confirm merge of #{arg0}: click Merge again",
    },
    Message {
        id: "state.msg.console_and_network_logs_cleared",
        source: "Console and network logs cleared",
    },
    Message {
        id: "state.msg.cookies_encrypted",
        source: "{n, plural, one {# encrypted value cannot be read without the system key store} other {# encrypted values cannot be read without the system key store}}",
    },
    Message {
        id: "state.msg.cookies_failed",
        source: "Cookie import failed: {reason}",
    },
    Message {
        id: "state.msg.cookies_forgotten",
        source: "Imported cookies removed",
    },
    Message {
        id: "state.msg.cookies_imported",
        source: "{n, plural, one {Imported # cookie} other {Imported # cookies}}",
    },
    Message {
        id: "state.msg.cookies_need_path",
        source: "Enter the path of a cookie file first",
    },
    Message {
        id: "state.msg.cookies_none",
        source: "No cookies imported",
    },
    Message {
        id: "state.msg.cookies_skipped",
        source: "{n, plural, one {# entry skipped} other {# entries skipped}}",
    },
    Message {
        id: "state.msg.copied_arg0_characters_from_the_terminal",
        source: "Copied {arg0} characters from the terminal",
    },
    Message {
        id: "state.msg.copied_chars_characters",
        source: "Copied {chars} characters",
    },
    Message {
        id: "state.msg.copied_count_characters",
        source: "Copied {count} characters",
    },
    Message {
        id: "state.msg.copied_file",
        source: "Copied file",
    },
    Message {
        id: "state.msg.copied_last_command_output_count_characters",
        source: "Copied last command output ({count} characters)",
    },
    Message {
        id: "state.msg.copied_link",
        source: "Copied link",
    },
    Message {
        id: "state.msg.copied_name_install_command",
        source: "Copied {name} install command",
    },
    Message {
        id: "state.msg.copied_terminal_output",
        source: "Copied terminal output",
    },
    Message {
        id: "state.msg.copied_the_agent_output",
        source: "Copied the agent output",
    },
    Message {
        id: "state.msg.copied_the_review_notes",
        source: "Copied the review notes",
    },
    Message {
        id: "state.msg.copied_to_clipboard",
        source: " · copied to clipboard",
    },
    Message {
        id: "state.msg.copied_what",
        source: "Copied {what}",
    },
    Message {
        id: "state.msg.copy_failed_err",
        source: "Copy failed: {err}",
    },
    Message {
        id: "state.msg.copying_to_shown",
        source: "Copying to {shown}",
    },
    Message {
        id: "state.msg.could_not_create_config_folder_err",
        source: "Could not create config folder: {err}",
    },
    Message {
        id: "state.msg.could_not_create_file_err",
        source: "Could not create file: {err}",
    },
    Message {
        id: "state.msg.could_not_create_folder_err",
        source: "Could not create folder: {err}",
    },
    Message {
        id: "state.msg.could_not_create_note_err",
        source: "Could not create note: {err}",
    },
    Message {
        id: "state.msg.could_not_create_notes_folder_err",
        source: "Could not create notes folder: {err}",
    },
    Message {
        id: "state.msg.could_not_create_rel_err",
        source: "Could not create {rel}: {err}",
    },
    Message {
        id: "state.msg.could_not_create_the_attachment_folder",
        source: "could not create the attachment folder",
    },
    Message {
        id: "state.msg.could_not_create_themes_folder_err",
        source: "Could not create themes folder: {err}",
    },
    Message {
        id: "state.msg.could_not_delete_shown",
        source: "Could not delete {shown}",
    },
    Message {
        id: "state.msg.could_not_delete_shown_err",
        source: "Could not delete {shown}: {err}",
    },
    Message {
        id: "state.msg.could_not_delete_target_err",
        source: "Could not delete {target}: {err}",
    },
    Message {
        id: "state.msg.could_not_delete_target_folders_with_content_need_rm_r",
        source: "Could not delete {target}: folders with content need /rm -r",
    },
    Message {
        id: "state.msg.could_not_duplicate_to_shown",
        source: "Could not duplicate to {shown}",
    },
    Message {
        id: "state.msg.could_not_duplicate_to_shown_err",
        source: "Could not duplicate to {shown}: {err}",
    },
    Message {
        id: "state.msg.could_not_export_usage_err",
        source: "Could not export usage: {err}",
    },
    Message {
        id: "state.msg.could_not_forget_trust_err",
        source: "Could not forget trust: {err}",
    },
    Message {
        id: "state.msg.could_not_import_keybindings_err",
        source: "Could not import keybindings: {err}",
    },
    Message {
        id: "state.msg.could_not_import_stem_err",
        source: "Could not import {stem}: {err}",
    },
    Message {
        id: "state.msg.could_not_list_workspace_error",
        source: "Could not list workspace: {error}",
    },
    Message {
        id: "state.msg.could_not_mark_the_folder_trusted_for_name_err",
        source: "Could not mark the folder trusted for {name}: {err}",
    },
    Message {
        id: "state.msg.could_not_move_from_err",
        source: "Could not move {from}: {err}",
    },
    Message {
        id: "state.msg.could_not_open_arg0",
        source: "Could not open {arg0}",
    },
    Message {
        id: "state.msg.could_not_open_in_arg0",
        source: "Could not open in {arg0}",
    },
    Message {
        id: "state.msg.could_not_open_target",
        source: "Could not open {target}",
    },
    Message {
        id: "state.msg.could_not_open_the_file_manager",
        source: "Could not open the file manager",
    },
    Message {
        id: "state.msg.could_not_open_url",
        source: "Could not open {url}",
    },
    Message {
        id: "state.msg.could_not_read_snapshot_object_hash_err",
        source: "could not read snapshot object {hash}: {err}",
    },
    Message {
        id: "state.msg.could_not_read_target_err",
        source: "Could not read {target}: {err}",
    },
    Message {
        id: "state.msg.could_not_read_the_workspace_err",
        source: "Could not read the workspace: {err}",
    },
    Message {
        id: "state.msg.could_not_read_the_workspace_plugins",
        source: "Could not read the workspace plugins",
    },
    Message {
        id: "state.msg.could_not_read_trimmed_as_a_text_file",
        source: "Could not read {trimmed} as a text file",
    },
    Message {
        id: "state.msg.could_not_remove_name_err",
        source: "Could not remove {name}: {err}",
    },
    Message {
        id: "state.msg.could_not_restore_err",
        source: "Could not restore: {err}",
    },
    Message {
        id: "state.msg.could_not_revoke_err",
        source: "Could not revoke: {err}",
    },
    Message {
        id: "state.msg.could_not_save_accounts_err",
        source: "Could not save accounts: {err}",
    },
    Message {
        id: "state.msg.could_not_save_agent_settings_err",
        source: "Could not save agent settings: {err}",
    },
    Message {
        id: "state.msg.could_not_save_pet_preferences_err",
        source: "Could not save pet preferences: {err}",
    },
    Message {
        id: "state.msg.could_not_save_quick_commands_err",
        source: "Could not save quick commands: {err}",
    },
    Message {
        id: "state.msg.could_not_save_repository_settings_err",
        source: "Could not save repository settings: {err}",
    },
    Message {
        id: "state.msg.could_not_save_review_notes_said",
        source: "Could not save review notes: {said}",
    },
    Message {
        id: "state.msg.could_not_save_shortcuts_why",
        source: "Could not save shortcuts: {why}",
    },
    Message {
        id: "state.msg.could_not_save_skill_state_err",
        source: "Could not save skill state: {err}",
    },
    Message {
        id: "state.msg.could_not_save_workflow_settings",
        source: "Could not save workflow settings: {err}",
    },
    Message {
        id: "state.msg.could_not_save_workspace_list_err",
        source: "Could not save workspace list: {err}",
    },
    Message {
        id: "state.msg.could_not_split_pane",
        source: "Could not split pane",
    },
    Message {
        id: "state.msg.could_not_start_clipboard_image_reader",
        source: "Could not start clipboard image reader",
    },
    Message {
        id: "state.msg.could_not_start_the_agent_for_the_commit_message",
        source: "Could not start the agent for the commit message",
    },
    Message {
        id: "state.msg.could_not_switch_to_path",
        source: "Could not switch to {path}",
    },
    Message {
        id: "state.msg.could_not_trust_repository_settings_err",
        source: "Could not trust repository settings: {err}",
    },
    Message {
        id: "state.msg.could_not_trust_the_hooks_err",
        source: "Could not trust the hooks: {err}",
    },
    Message {
        id: "state.msg.could_not_trust_the_mcp_servers_err",
        source: "Could not trust the MCP servers: {err}",
    },
    Message {
        id: "state.msg.could_not_withdraw_repository_settings_trust_err",
        source: "Could not withdraw repository settings trust: {err}",
    },
    Message {
        id: "state.msg.could_not_withdraw_trust_err",
        source: "Could not withdraw trust: {err}",
    },
    Message {
        id: "state.msg.could_not_write_image_err",
        source: "could not write image: {err}",
    },
    Message {
        id: "state.msg.could_not_write_theme_err",
        source: "Could not write theme: {err}",
    },
    Message {
        id: "state.msg.count_diagnostics",
        source: "{count} diagnostics",
    },
    Message {
        id: "state.msg.count_items_copied",
        source: "{count} items copied.",
    },
    Message {
        id: "state.msg.count_items_removed",
        source: "{count} items removed.",
    },
    Message {
        id: "state.msg.count_messages_queued",
        source: "{count} messages queued",
    },
    Message {
        id: "state.msg.created_arg0_arg1",
        source: "Created {arg0}: {arg1}",
    },
    Message {
        id: "state.msg.created_rel",
        source: "Created {rel}",
    },
    Message {
        id: "state.msg.created_shown",
        source: "Created {shown}",
    },
    Message {
        id: "state.msg.creating_path",
        source: "creating {path}",
    },
    Message {
        id: "state.msg.creating_what",
        source: "creating {what}",
    },
    Message {
        id: "state.msg.cut_editor_selection",
        source: "Cut editor selection",
    },
    Message {
        id: "state.msg.cut_selection",
        source: "Cut selection",
    },
    Message {
        id: "state.msg.dap_spawn_failed_err",
        source: "DAP spawn failed: {err}",
    },
    Message {
        id: "state.msg.dap_starting_program_via_adapter",
        source: "DAP starting {program} via {adapter}",
    },
    Message {
        id: "state.msg.dap_stdin_unavailable",
        source: "DAP stdin unavailable",
    },
    Message {
        id: "state.msg.dap_stdout_unavailable",
        source: "DAP stdout unavailable",
    },
    Message {
        id: "state.msg.dap_stopped",
        source: "DAP stopped",
    },
    Message {
        id: "state.msg.dap_stopped_reason",
        source: "DAP stopped: {reason}",
    },
    Message {
        id: "state.msg.dap_terminated",
        source: "DAP terminated",
    },
    Message {
        id: "state.msg.dap_write_failed",
        source: "DAP write failed",
    },
    Message {
        id: "state.msg.debug_adapters_adapters_debug_run_configuration_debug_ad_0f4b683",
        source: "Debug adapters: {adapters} · /debug run [configuration] · /debug <adapter> <program> [args] · /debug attach <adapter> <pid|host:port> · /debug continue|next|in|out|pause|stop|restart|eval <expr>",
    },
    Message {
        id: "state.msg.debug_attach_adapter_pid_host_port_program",
        source: "/debug attach <adapter> <pid | host:port | program>",
    },
    Message {
        id: "state.msg.debug_fbreak_function_if_expression",
        source: "/debug fbreak <function> [if <expression>]",
    },
    Message {
        id: "state.msg.debug_frame_number",
        source: "/debug frame <number>",
    },
    Message {
        id: "state.msg.debug_session_finished_code",
        source: "Debug session finished{code}",
    },
    Message {
        id: "state.msg.debug_session_label",
        source: "Debug session: {label}",
    },
    Message {
        id: "state.msg.debug_session_label_ended",
        source: "Debug session: {label} (ended)",
    },
    Message {
        id: "state.msg.debug_session_stopped",
        source: "Debug session stopped",
    },
    Message {
        id: "state.msg.debug_thread_id",
        source: "/debug thread <id>",
    },
    Message {
        id: "state.msg.debug_unwatch_number_or_expression",
        source: "/debug unwatch <number or expression>",
    },
    Message {
        id: "state.msg.debug_watch_expression",
        source: "/debug watch <expression>",
    },
    Message {
        id: "state.msg.debugger_disconnected",
        source: "Debugger disconnected",
    },
    Message {
        id: "state.msg.debugger_text",
        source: "Debugger: {text}",
    },
    Message {
        id: "state.msg.debugging_arg0",
        source: "Debugging {arg0}",
    },
    Message {
        id: "state.msg.debugging_could_not_start_text",
        source: "Debugging could not start: {text}",
    },
    Message {
        id: "state.msg.debugging_ended_reason",
        source: "Debugging ended: {reason}",
    },
    Message {
        id: "state.msg.debugging_name",
        source: "debugging {name}",
    },
    Message {
        id: "state.msg.deleted_count_session",
        source: "Deleted {count} session",
    },
    Message {
        id: "state.msg.deleted_count_sessions",
        source: "Deleted {count} sessions",
    },
    Message {
        id: "state.msg.deleted_files",
        source: "Deleted {files}",
    },
    Message {
        id: "state.msg.deleted_shown",
        source: "Deleted {shown}",
    },
    Message {
        id: "state.msg.deleting_count_items",
        source: "deleting {count} items",
    },
    Message {
        id: "state.msg.deleting_path",
        source: "deleting {path}",
    },
    Message {
        id: "state.msg.deleting_shown",
        source: "Deleting {shown}",
    },
    Message {
        id: "state.msg.denied_tool_call_id",
        source: "Denied tool call #{id}",
    },
    Message {
        id: "state.msg.desktop_notifications_are_off",
        source: "desktop notifications are off",
    },
    Message {
        id: "state.msg.device_emulation_cleared",
        source: "Device emulation cleared",
    },
    Message {
        id: "state.msg.device_revoked",
        source: "Device revoked",
    },
    Message {
        id: "state.msg.diagnostics_failed_worker_stopped_without_results",
        source: "Diagnostics failed: worker stopped without results",
    },
    Message {
        id: "state.msg.discarded_changes_in_files",
        source: "Discarded changes in {files}",
    },
    Message {
        id: "state.msg.discarded_unsaved_edits",
        source: "Discarded unsaved edits",
    },
    Message {
        id: "state.msg.do_not_disturb_off",
        source: "Do not disturb off",
    },
    Message {
        id: "state.msg.do_not_disturb_on",
        source: "Do not disturb on",
    },
    Message {
        id: "state.msg.done_arg0",
        source: "{done} · {arg0}",
    },
    Message {
        id: "state.msg.done_in_the_previous_workspace",
        source: "{done} (in the previous workspace)",
    },
    Message {
        id: "state.msg.drafted_a_commit_message",
        source: "Drafted a commit message",
    },
    Message {
        id: "state.msg.drop_a_folder_to_add_it_as_a_project",
        source: "Drop a folder to add it as a project.",
    },
    Message {
        id: "state.msg.dropped_path_typed_in_the_terminal",
        source: "Dropped path typed in the terminal",
    },
    Message {
        id: "state.msg.duplicated_to_shown",
        source: "Duplicated to {shown}",
    },
    Message {
        id: "state.msg.e13_file_exists_add_to_override",
        source: "E13: File exists (add ! to override)",
    },
    Message {
        id: "state.msg.e212_can_t_open_file_for_writing",
        source: "E212: Can't open file for writing",
    },
    Message {
        id: "state.msg.e212_can_t_open_file_for_writing_err",
        source: "E212: Can't open file for writing: {err}",
    },
    Message {
        id: "state.msg.e212_can_t_write_path_w_file_only_writes_inside_the_workspace",
        source: "E212: Can't write \"{path}\": `:w <file>` only writes inside the workspace",
    },
    Message {
        id: "state.msg.e212_can_t_write_path_w_only_writes_inside_the_workspace_why",
        source: "E212: Can't write \"{path}\": `:w` only writes inside the workspace ({why})",
    },
    Message {
        id: "state.msg.e484_can_t_open_file_path_error",
        source: "E484: Can't open file {path}: {error}",
    },
    Message {
        id: "state.msg.e484_can_t_open_file_path_over_8_mib",
        source: "E484: Can't open file {path} (over 8 MiB)",
    },
    Message {
        id: "state.msg.e484_can_t_open_file_path_why",
        source: "E484: Can't open file {path} ({why})",
    },
    Message {
        id: "state.msg.e502_path_is_a_directory",
        source: "E502: \"{path}\" is a directory",
    },
    Message {
        id: "state.msg.earlier_files_were_rolled_back",
        source: "earlier files were rolled back",
    },
    Message {
        id: "state.msg.edit_failed_err",
        source: "Edit failed: {err}",
    },
    Message {
        id: "state.msg.edit_the_command_then_press_enter",
        source: "Edit the command, then press Enter",
    },
    Message {
        id: "state.msg.edit_the_message_and_press_enter_to_resend",
        source: "Edit the message and press Enter to resend",
    },
    Message {
        id: "state.msg.edit_the_title_and_press_enter",
        source: "Edit the title and press Enter",
    },
    Message {
        id: "state.msg.editing_arg0_esc_to_leave_arg1_s_to_save",
        source: "Editing {arg0} · Esc to leave · {arg1}+S to save",
    },
    Message {
        id: "state.msg.editing_arg0_unsaved_esc_to_leave_arg1_s_to_save",
        source: "Editing {arg0} · unsaved · Esc to leave · {arg1}+S to save",
    },
    Message {
        id: "state.msg.editing_arg0_unsaved_save_or_reload_to_refresh",
        source: "Editing {arg0} · unsaved · /save or /reload to refresh",
    },
    Message {
        id: "state.msg.editing_path",
        source: "Editing {path}",
    },
    Message {
        id: "state.msg.editing_path_unsaved",
        source: "Editing {path} · unsaved",
    },
    Message {
        id: "state.msg.editor_context",
        source: "editor context",
    },
    Message {
        id: "state.msg.empty_file_path",
        source: "Empty file path",
    },
    Message {
        id: "state.msg.emulating_name",
        source: "Emulating {name}",
    },
    Message {
        id: "state.msg.enabled",
        source: "Enabled",
    },
    Message {
        id: "state.msg.enter_a_colour_scheme_file_path",
        source: "Enter a colour-scheme file path",
    },
    Message {
        id: "state.msg.enter_a_commit_message",
        source: "Enter a commit message",
    },
    Message {
        id: "state.msg.enter_a_host_name_or_address",
        source: "Enter a host name or address",
    },
    Message {
        id: "state.msg.enter_an_http_or_https_url",
        source: "enter an http:// or https:// URL",
    },
    Message {
        id: "state.msg.enter_edit_mode_to_undo_file_edits",
        source: "Enter edit mode to undo file edits",
    },
    Message {
        id: "state.msg.environment_doctor_every_tool_found",
        source: "Environment doctor: every tool found",
    },
    Message {
        id: "state.msg.environment_doctor_n_not_found",
        source: "Environment doctor: {n} not found",
    },
    Message {
        id: "state.msg.environment_line_line_expected_key_value",
        source: "Environment line {line}: expected KEY=VALUE",
    },
    Message {
        id: "state.msg.environment_line_line_invalid_variable_name_key",
        source: "Environment line {line}: invalid variable name '{key}'",
    },
    Message {
        id: "state.msg.environment_line_line_value_contains_nul",
        source: "Environment line {line}: value contains NUL",
    },
    Message {
        id: "state.msg.error",
        source: " · {error}",
    },
    Message {
        id: "state.msg.error_arg0",
        source: "Error: {arg0}",
    },
    Message {
        id: "state.msg.error_n_more",
        source: " · {error} (+{n} more)",
    },
    Message {
        id: "state.msg.evaluate_needs_a_stopped_program_debug_eval_expression",
        source: "Evaluate needs a stopped program: /debug eval <expression>",
    },
    Message {
        id: "state.msg.exception_filters_filters_debug_exception_filter_off",
        source: "Exception filters: {filters} · /debug exception <filter>|off",
    },
    Message {
        id: "state.msg.export_failed_err",
        source: "Export failed: {err}",
    },
    Message {
        id: "state.msg.exported_n_sessions",
        source: "Exported {n} sessions",
    },
    Message {
        id: "state.msg.exported_shown",
        source: "Exported {shown}",
    },
    Message {
        id: "state.msg.exported_usage_to_shown",
        source: "Exported usage to {shown}",
    },
    Message {
        id: "state.msg.failed_workspaces_could_not_be_removed",
        source: "{failed} workspaces could not be removed",
    },
    Message {
        id: "state.msg.file",
        source: "file",
    },
    Message {
        id: "state.msg.file_copied_to_clipboard",
        source: "File copied to clipboard",
    },
    Message {
        id: "state.msg.file_is_not_readable_err",
        source: "File is not readable: {err}",
    },
    Message {
        id: "state.msg.file_not_found_path",
        source: "File not found: {path}",
    },
    Message {
        id: "state.msg.file_operation_failed",
        source: "File operation failed",
    },
    Message {
        id: "state.msg.file_reader_unavailable",
        source: "File reader unavailable",
    },
    Message {
        id: "state.msg.file_restore_cancelled",
        source: "File restore cancelled",
    },
    Message {
        id: "state.msg.files_copied_to_clipboard",
        source: "{n} files copied to clipboard",
    },
    Message {
        id: "state.msg.filter_cleared",
        source: "Filter cleared",
    },
    Message {
        id: "state.msg.filter_files_enter_to_apply_esc_to_clear",
        source: "Filter files · Enter to apply, Esc to clear",
    },
    Message {
        id: "state.msg.find_arg0",
        source: "Find · {arg0}",
    },
    Message {
        id: "state.msg.find_count_match_es",
        source: "Find: {count} match(es)",
    },
    Message {
        id: "state.msg.find_enter_next_shift_enter_previous_esc_closes",
        source: "Find · Enter next · Shift+Enter previous · Esc closes",
    },
    Message {
        id: "state.msg.find_error",
        source: "Find · {error}",
    },
    Message {
        id: "state.msg.find_in_page_type_a_query_and_press_enter",
        source: "Find in page: type a query and press Enter",
    },
    Message {
        id: "state.msg.find_key_in_plugins_to_install_it",
        source: "Find {key} in Plugins and install it from there",
    },
    Message {
        id: "state.msg.find_no_match_for_query",
        source: "Find · no match for {query}",
    },
    Message {
        id: "state.msg.find_position",
        source: "Find · {position}",
    },
    Message {
        id: "state.msg.find_query",
        source: "Find: {query}",
    },
    Message {
        id: "state.msg.find_wrapped_around_position",
        source: "Find · wrapped around · {position}",
    },
    Message {
        id: "state.msg.finish_connecting_source_in_integrations",
        source: "Finish connecting {source} in Integrations",
    },
    Message {
        id: "state.msg.folder",
        source: "folder",
    },
    Message {
        id: "state.msg.folder_missing_path",
        source: "Folder missing: {path}",
    },
    Message {
        id: "state.msg.force_pushed_with_lease",
        source: "Force-pushed with lease",
    },
    Message {
        id: "state.msg.forked_session_title",
        source: "Forked session: {title}",
    },
    Message {
        id: "state.msg.format_discarded_buffer_changed",
        source: "Format discarded · buffer changed",
    },
    Message {
        id: "state.msg.format_discarded_editor_closed",
        source: "Format discarded · editor closed",
    },
    Message {
        id: "state.msg.format_failed_err",
        source: "Format failed: {err}",
    },
    Message {
        id: "state.msg.format_failed_save_aborted_err",
        source: "Format failed; save aborted: {err}",
    },
    Message {
        id: "state.msg.formatting",
        source: "Formatting…",
    },
    Message {
        id: "state.msg.from_does_not_exist",
        source: "{from} does not exist",
    },
    Message {
        id: "state.msg.function_breakpoint_name_removed",
        source: "Function breakpoint {name} removed",
    },
    Message {
        id: "state.msg.function_breakpoint_on_name",
        source: "Function breakpoint on {name}",
    },
    Message {
        id: "state.msg.generated_output_cannot_be_edited",
        source: "Generated output cannot be edited",
    },
    Message {
        id: "state.msg.git_diff_failed_err",
        source: "Git diff failed: {err}",
    },
    Message {
        id: "state.msg.git_show_failed_err",
        source: "Git show failed: {err}",
    },
    Message {
        id: "state.msg.go_to_line_text_is_not_a_line_number",
        source: "Go to line: `{text}` is not a line number",
    },
    Message {
        id: "state.msg.go_to_line_type_a_number_enter_jumps",
        source: "Go to line · type a number, Enter jumps",
    },
    Message {
        id: "state.msg.go_to_symbol_count_symbols_type_to_filter_enter_jumps",
        source: "Go to symbol · {count} symbols · type to filter · Enter jumps",
    },
    Message {
        id: "state.msg.goal_cleared",
        source: "Goal cleared",
    },
    Message {
        id: "state.msg.goal_current",
        source: "Goal: {goal}",
    },
    Message {
        id: "state.msg.goal_none",
        source: "No goal set. Use /goal <objective>.",
    },
    Message {
        id: "state.msg.goal_set",
        source: "Goal set: {goal}",
    },
    Message {
        id: "state.msg.hiding_dotfiles",
        source: "Hiding dotfiles",
    },
    Message {
        id: "state.msg.hiding_git_ignored_files",
        source: "Hiding git-ignored files",
    },
    Message {
        id: "state.msg.hover",
        source: "Hover…",
    },
    Message {
        id: "state.msg.ignored_stale_approval_id",
        source: "Ignored stale approval #{id}",
    },
    Message {
        id: "state.msg.image_copied",
        source: "Image copied",
    },
    Message {
        id: "state.msg.image_copy_failed",
        source: "Could not copy the image",
    },
    Message {
        id: "state.msg.image_not_attached_reason",
        source: "Image not attached: {reason}",
    },
    Message {
        id: "state.msg.image_paste_failed_reason",
        source: "Image paste failed: {reason}",
    },
    Message {
        id: "state.msg.image_storage_is_full",
        source: "image storage is full",
    },
    Message {
        id: "state.msg.import_failed_err",
        source: "Import failed: {err}",
    },
    Message {
        id: "state.msg.import_skipped",
        source: "Import skipped",
    },
    Message {
        id: "state.msg.imported_n_keybindings_from_path",
        source: "Imported {n} keybindings from {path}",
    },
    Message {
        id: "state.msg.imported_theme_arg0",
        source: "Imported theme: {arg0}",
    },
    Message {
        id: "state.msg.inbox_cleared",
        source: "Inbox cleared",
    },
    Message {
        id: "state.msg.inbox_entry_cleared",
        source: "Inbox entry cleared",
    },
    Message {
        id: "state.msg.inbox_filter_arg0",
        source: "Inbox filter: {arg0}",
    },
    Message {
        id: "state.msg.inbox_marked_read",
        source: "Inbox marked read",
    },
    Message {
        id: "state.msg.indexing_failed",
        source: "Indexing failed",
    },
    Message {
        id: "state.msg.inserted_label",
        source: "Inserted {label}",
    },
    Message {
        id: "state.msg.inspector_width_px_px",
        source: "Inspector width: {px}px",
    },
    Message {
        id: "state.msg.installing_name",
        source: "Installing {name}",
    },
    Message {
        id: "state.msg.invalid_name_name",
        source: "Invalid name: {name}",
    },
    Message {
        id: "state.msg.invalid_snapshot_hash",
        source: "invalid snapshot hash",
    },
    Message {
        id: "state.msg.invalid_theme_file_stem_err",
        source: "Invalid theme file {stem}: {err}",
    },
    Message {
        id: "state.msg.jumped_to_arg0_line_arg1",
        source: "Jumped to {arg0} · line {arg1}",
    },
    Message {
        id: "state.msg.kept_editing",
        source: "Kept editing",
    },
    Message {
        id: "state.msg.keybindings_import_path_missing",
        source: "Enter the path of a keybindings.json file to import.",
    },
    Message {
        id: "state.msg.kind_set_on_line_arg0",
        source: "{kind} set on line {arg0}",
    },
    Message {
        id: "state.msg.label",
        source: "{label}…",
    },
    Message {
        id: "state.msg.label_error_err",
        source: "{label} error: {err}",
    },
    Message {
        id: "state.msg.label_failed_why",
        source: "{label} failed: {why}",
    },
    Message {
        id: "state.msg.label_nothing_changed",
        source: "{label}: nothing changed",
    },
    Message {
        id: "state.msg.label_nothing_to_change",
        source: "{label}: nothing to change",
    },
    Message {
        id: "state.msg.language_server_error_err",
        source: "Language server error: {err}",
    },
    Message {
        id: "state.msg.language_server_indexing",
        source: "Language server: indexing…",
    },
    Message {
        id: "state.msg.language_server_is_busy_try_again",
        source: "Language server is busy · try again",
    },
    Message {
        id: "state.msg.language_server_name_failed_to_restart_message",
        source: "Language server {name} failed to restart: {message}",
    },
    Message {
        id: "state.msg.language_server_name_failed_to_restart_message_retrying_cb8011b",
        source: "Language server {name} failed to restart ({message}) · retrying in {arg0}s",
    },
    Message {
        id: "state.msg.language_server_name_stopped_reason_gave_up_after_repeat_c7775cb",
        source: "Language server {name} stopped ({reason}) · gave up after repeated crashes",
    },
    Message {
        id: "state.msg.language_server_name_stopped_reason_restarting_in_arg0_s",
        source: "Language server {name} stopped ({reason}) · restarting in {arg0}s",
    },
    Message {
        id: "state.msg.language_server_ready",
        source: "Language server: ready",
    },
    Message {
        id: "state.msg.language_server_ready_name",
        source: "Language server ready: {name}",
    },
    Message {
        id: "state.msg.language_server_restarted_name",
        source: "Language server restarted: {name}",
    },
    Message {
        id: "state.msg.language_server_stopped_reason_gave_up_after_repeated_cr_5d3a361",
        source: "Language server stopped ({reason}) · gave up after repeated crashes · /lsp restart",
    },
    Message {
        id: "state.msg.language_server_stopped_reason_restarting_in_secs_s",
        source: "Language server stopped ({reason}) · restarting in {secs}s",
    },
    Message {
        id: "state.msg.language_servers_names",
        source: "Language servers: {names}",
    },
    Message {
        id: "state.msg.last_command_produced_no_output",
        source: "Last command produced no output",
    },
    Message {
        id: "state.msg.launch_configurations_arg0",
        source: "Launch configurations: {arg0}",
    },
    Message {
        id: "state.msg.leaves_the_workspace",
        source: "`..` leaves the workspace",
    },
    Message {
        id: "state.msg.left_edit_mode_with_unsaved_changes_editor_kept",
        source: "Left edit mode with unsaved changes (editor kept)",
    },
    Message {
        id: "state.msg.line_line_of_total",
        source: "Line {line} of {total}",
    },
    Message {
        id: "state.msg.loading_url",
        source: "Loading {url}",
    },
    Message {
        id: "state.msg.looking_for_code_actions",
        source: "Looking for code actions…",
    },
    Message {
        id: "state.msg.looking_up_definition",
        source: "Looking up definition…",
    },
    Message {
        id: "state.msg.looking_up_what",
        source: "Looking up {what}…",
    },
    Message {
        id: "state.msg.lookup_discarded_the_buffer_changed_meanwhile",
        source: "Lookup discarded · the buffer changed meanwhile",
    },
    Message {
        id: "state.msg.lsp_already_formatted",
        source: "LSP already formatted",
    },
    Message {
        id: "state.msg.lsp_connected_command",
        source: "LSP connected · {command}",
    },
    Message {
        id: "state.msg.lsp_format_discarded_buffer_changed",
        source: "LSP format discarded · buffer changed",
    },
    Message {
        id: "state.msg.lsp_format_failed_err",
        source: "LSP format failed: {err}",
    },
    Message {
        id: "state.msg.lsp_formatted",
        source: "LSP formatted",
    },
    Message {
        id: "state.msg.lsp_not_started",
        source: "LSP not started",
    },
    Message {
        id: "state.msg.lsp_start_failed_command_was_not_found_on_path",
        source: "LSP start failed: `{command}` was not found on PATH",
    },
    Message {
        id: "state.msg.lsp_starting",
        source: "LSP starting",
    },
    Message {
        id: "state.msg.lsp_stopped",
        source: "LSP stopped",
    },
    Message {
        id: "state.msg.lumen_current_is_up_to_date",
        source: "Lumen {current} is up to date",
    },
    Message {
        id: "state.msg.markdown_preview",
        source: "Markdown preview",
    },
    Message {
        id: "state.msg.markdown_split_preview",
        source: "Markdown split preview",
    },
    Message {
        id: "state.msg.mcp_server_name_disabled",
        source: "MCP server {name} disabled",
    },
    Message {
        id: "state.msg.mcp_server_name_enabled",
        source: "MCP server {name} enabled",
    },
    Message {
        id: "state.msg.mcp_server_name_removed",
        source: "MCP server {name} removed",
    },
    Message {
        id: "state.msg.mcp_server_name_saved_it_starts_when_a_tool_needs_it",
        source: "MCP server {name} saved · it starts when a tool needs it",
    },
    Message {
        id: "state.msg.menu_bar_hidden_command_palette_cmd_ctrl_k_still_available",
        source: "Menu bar hidden · command palette Cmd/Ctrl+K still available",
    },
    Message {
        id: "state.msg.menu_bar_native",
        source: "Menu bar: system menu bar",
    },
    Message {
        id: "state.msg.menu_bar_shown",
        source: "Menu bar shown",
    },
    Message {
        id: "state.msg.merge_failed_err",
        source: "Merge failed: {err}",
    },
    Message {
        id: "state.msg.message_arg0_of_arg1",
        source: "Message {arg0} of {arg1}",
    },
    Message {
        id: "state.msg.message_queued_sends_when_this_turn_ends",
        source: "Message queued · sends when this turn ends",
    },
    Message {
        id: "state.msg.motion_arg0",
        source: "Motion: {arg0}",
    },
    Message {
        id: "state.msg.moved_count_items_to_dest",
        source: "Moved {count} items to {dest}",
    },
    Message {
        id: "state.msg.moved_count_items_to_the_trash_undo_with_hint",
        source: "Moved {count} items to the Trash · undo with {hint}",
    },
    Message {
        id: "state.msg.moved_from_to_to",
        source: "Moved {from} to {to}",
    },
    Message {
        id: "state.msg.moved_path_to_dest",
        source: "Moved {path} to {dest}",
    },
    Message {
        id: "state.msg.moved_path_to_the_trash_undo_with_hint",
        source: "Moved {path} to the Trash · undo with {hint}",
    },
    Message {
        id: "state.msg.moved_target_to_the_trash_undelete_brings_it_back",
        source: "Moved {target} to the Trash · /undelete brings it back",
    },
    Message {
        id: "state.msg.moving_files",
        source: "moving files",
    },
    Message {
        id: "state.msg.moving_from_to_to",
        source: "moving {from} to {to}",
    },
    Message {
        id: "state.msg.n_file",
        source: "{n} file",
    },
    Message {
        id: "state.msg.n_files",
        source: "{n} files",
    },
    Message {
        id: "state.msg.n_match",
        source: "{n} match",
    },
    Message {
        id: "state.msg.n_matches",
        source: "{n} matches",
    },
    Message {
        id: "state.msg.name_arguments_arg0",
        source: "{name} arguments: {arg0}",
    },
    Message {
        id: "state.msg.name_asleep",
        source: "{name} (asleep)",
    },
    Message {
        id: "state.msg.name_command_saved",
        source: "{name} command saved",
    },
    Message {
        id: "state.msg.name_default_prompt_arg0",
        source: "{name} default prompt: {arg0}",
    },
    Message {
        id: "state.msg.name_does_not_use_full_access_as_root",
        source: "{name} does not use Full access while it runs as root, so it started under its own permission default",
    },
    Message {
        id: "state.msg.name_environment_saved",
        source: "{name} environment saved",
    },
    Message {
        id: "state.msg.name_install_did_not_finish_exit",
        source: "{name} install did not finish ({exit})",
    },
    Message {
        id: "state.msg.name_is_installed",
        source: "{name} is installed",
    },
    Message {
        id: "state.msg.name_is_now_at_version",
        source: "{name} is now at {version}",
    },
    Message {
        id: "state.msg.name_model_saved",
        source: "{name} model saved",
    },
    Message {
        id: "state.msg.name_opened_in_the_terminal_chat_is_not_available",
        source: "{name} opened in the terminal; chat is not available for it",
    },
    Message {
        id: "state.msg.name_resumed_after_sleeping",
        source: "{name} resumed after sleeping",
    },
    Message {
        id: "state.msg.name_update_available",
        source: "{name} update available",
    },
    Message {
        id: "state.msg.name_update_did_not_finish_exit",
        source: "{name} update did not finish ({exit})",
    },
    Message {
        id: "state.msg.name_version_is_out_update_from_settings",
        source: "{name} {version} is out. Update it from the agent list.",
    },
    Message {
        id: "state.msg.navigated_to_url",
        source: "Navigated to {url}",
    },
    Message {
        id: "state.msg.new_file_enter_to_create_esc_to_cancel",
        source: "New file · Enter to create, Esc to cancel",
    },
    Message {
        id: "state.msg.new_folder_enter_to_create_esc_to_cancel",
        source: "New folder · Enter to create, Esc to cancel",
    },
    Message {
        id: "state.msg.no_active_project_projects_open_name",
        source: "No active project · /projects open <name>",
    },
    Message {
        id: "state.msg.no_annotation_id_in_this_workspace",
        source: "No annotation {id} in this workspace",
    },
    Message {
        id: "state.msg.no_arg0_found",
        source: "No {arg0} found",
    },
    Message {
        id: "state.msg.no_artifact_preview",
        source: "No artifact preview",
    },
    Message {
        id: "state.msg.no_bot_for_that_link_on_this_computer",
        source: "No bot for that link on this computer",
    },
    Message {
        id: "state.msg.no_checkpoint_for_that_turn",
        source: "No checkpoint for that turn",
    },
    Message {
        id: "state.msg.no_checkpoints_for_this_session",
        source: "No checkpoints for this session",
    },
    Message {
        id: "state.msg.no_closed_tab_to_reopen",
        source: "No closed tab to reopen",
    },
    Message {
        id: "state.msg.no_code_actions_here",
        source: "No code actions here",
    },
    Message {
        id: "state.msg.no_debug_adapter_knows_arg0_debug_adapter_program_or_a_l_5f15bfc",
        source: "No debug adapter knows `{arg0}`: /debug <adapter> <program> or a launch.json",
    },
    Message {
        id: "state.msg.no_debug_session_run_starts_one_watch_expr_adds_a_watch",
        source: "No debug session: /run starts one, /watch <expr> adds a watch",
    },
    Message {
        id: "state.msg.no_debug_session_start_one_with_debug_run_or_debug_adapt_9cad5e9",
        source: "No debug session. Start one with /debug run or /debug <adapter> <program>",
    },
    Message {
        id: "state.msg.no_debug_session_to_restart",
        source: "No debug session to restart",
    },
    Message {
        id: "state.msg.no_diagnostics",
        source: "No diagnostics",
    },
    Message {
        id: "state.msg.no_exception_filters_yet_start_a_session_then_debug_exce_b6c0b29",
        source: "No exception filters yet: start a session, then /debug exception <filter>",
    },
    Message {
        id: "state.msg.no_file_changes_before_that_turn",
        source: "No file changes before that turn",
    },
    Message {
        id: "state.msg.no_file_changes_in_the_rewound_turns",
        source: "No file changes in the rewound turns",
    },
    Message {
        id: "state.msg.no_file_name",
        source: "no file name",
    },
    Message {
        id: "state.msg.no_file_restore_is_waiting_for_confirmation",
        source: "No file restore is waiting for confirmation",
    },
    Message {
        id: "state.msg.no_files_to_copy_to_the_clipboard",
        source: "No files to copy to the clipboard",
    },
    Message {
        id: "state.msg.no_finished_command_output_yet",
        source: "No finished command output yet",
    },
    Message {
        id: "state.msg.no_formatter_configured_for_arg0",
        source: "No formatter configured for {arg0}",
    },
    Message {
        id: "state.msg.no_free_ssh_port",
        source: "No free local port for the SSH forward",
    },
    Message {
        id: "state.msg.no_hover_information_here",
        source: "No hover information here",
    },
    Message {
        id: "state.msg.no_language_server_is_running",
        source: "No language server is running",
    },
    Message {
        id: "state.msg.no_language_server_is_running_for_what",
        source: "No language server is running for {what}",
    },
    Message {
        id: "state.msg.no_launch_configuration_named_name_arg0",
        source: "No launch configuration named `{name}` ({arg0})",
    },
    Message {
        id: "state.msg.no_launch_configurations_add_lumen_launch_json_or_vscode_2e26b08",
        source: "No launch configurations: add .lumen/launch.json (or .vscode/launch.json)",
    },
    Message {
        id: "state.msg.no_line_comment_syntax_for_language_files",
        source: "No line comment syntax for {language} files",
    },
    Message {
        id: "state.msg.no_matches_for_arg0",
        source: "No matches for '{arg0}'",
    },
    Message {
        id: "state.msg.no_matches_for_q",
        source: "No matches for '{q}'",
    },
    Message {
        id: "state.msg.no_matches_replaced",
        source: "No matches replaced",
    },
    Message {
        id: "state.msg.no_matches_to_replace",
        source: "No matches to replace",
    },
    Message {
        id: "state.msg.no_mcp_server_named_name",
        source: "No MCP server named {name}",
    },
    Message {
        id: "state.msg.no_model_selected_for_agent",
        source: "No model selected for agent",
    },
    Message {
        id: "state.msg.no_more_matches_for_needle",
        source: "No more matches for {needle}",
    },
    Message {
        id: "state.msg.no_open_file",
        source: "No open file",
    },
    Message {
        id: "state.msg.no_open_file_to_edit",
        source: "No open file to edit",
    },
    Message {
        id: "state.msg.no_open_file_to_split",
        source: "No open file to split",
    },
    Message {
        id: "state.msg.no_remote_connected",
        source: "No remote host is connected",
    },
    Message {
        id: "state.msg.no_reply",
        source: "no reply",
    },
    Message {
        id: "state.msg.no_settings_page_named_pane",
        source: "No settings page named {pane}",
    },
    Message {
        id: "state.msg.no_such_folder",
        source: "no such folder",
    },
    Message {
        id: "state.msg.no_symbols_in_this_file",
        source: "No symbols in this file",
    },
    Message {
        id: "state.msg.no_terminal_is_open",
        source: "No terminal is open",
    },
    Message {
        id: "state.msg.no_terminal_is_running",
        source: "No terminal is running",
    },
    Message {
        id: "state.msg.no_terminal_to_type_into",
        source: "No terminal to type into",
    },
    Message {
        id: "state.msg.no_tool_install_one_for_image_paste_or_attach_an_image_file",
        source: "{NO_TOOL}. Install one for image paste or attach an image file.",
    },
    Message {
        id: "state.msg.no_trash_for_shown_run_the_same_rm_again_to_delete_it_pe_292e096",
        source: "No Trash for {shown} · run the same /rm again to delete it permanently",
    },
    Message {
        id: "state.msg.no_unsent_review_notes",
        source: "No unsent review notes",
    },
    Message {
        id: "state.msg.no_what_found",
        source: "No {what} found",
    },
    Message {
        id: "state.msg.no_workspace",
        source: "no workspace",
    },
    Message {
        id: "state.msg.no_workspace_was_trusted",
        source: "No workspace was trusted",
    },
    Message {
        id: "state.msg.node_too_narrow_to_split_horizontally",
        source: "Node too narrow to split horizontally",
    },
    Message {
        id: "state.msg.node_too_short_to_split_vertically",
        source: "Node too short to split vertically",
    },
    Message {
        id: "state.msg.none_found_on_path",
        source: "none found on PATH",
    },
    Message {
        id: "state.msg.not_a_directory_arg0",
        source: "Not a directory: {arg0}",
    },
    Message {
        id: "state.msg.not_a_file_path",
        source: "Not a file: {path}",
    },
    Message {
        id: "state.msg.not_a_regular_file",
        source: "Not a regular file",
    },
    Message {
        id: "state.msg.not_a_valid_branch_name",
        source: "Not a valid branch name",
    },
    Message {
        id: "state.msg.not_a_valid_branch_prefix",
        source: "Not a valid branch prefix",
    },
    Message {
        id: "state.msg.not_a_valid_branch_template",
        source: "Not a valid branch template",
    },
    Message {
        id: "state.msg.not_available_in_terminal",
        source: "Not available in terminal",
    },
    Message {
        id: "state.msg.not_found_on_disk_arg0",
        source: "Not found on disk: {arg0}",
    },
    Message {
        id: "state.msg.not_opening_a_file_link_to_another_host",
        source: "Not opening a file link to another host",
    },
    Message {
        id: "state.msg.not_opening_scheme_links_from_a_terminal",
        source: "Not opening {scheme}: links from a terminal",
    },
    Message {
        id: "state.msg.not_opening_scheme_links_from_chat_open_web_pages_and_wo_94a38b0",
        source: "Not opening {scheme}: links from chat open web pages and workspace files",
    },
    Message {
        id: "state.msg.note_not_found_clean",
        source: "Note not found: {clean}",
    },
    Message {
        id: "state.msg.notes_preview_split_off",
        source: "Notes preview split off",
    },
    Message {
        id: "state.msg.notes_preview_split_on",
        source: "Notes preview split on",
    },
    Message {
        id: "state.msg.nothing_imported",
        source: "Nothing was imported",
    },
    Message {
        id: "state.msg.nothing_is_watched_as_tail",
        source: "Nothing is watched as `{tail}`",
    },
    Message {
        id: "state.msg.nothing_restored",
        source: "Nothing restored",
    },
    Message {
        id: "state.msg.nothing_selected",
        source: "Nothing selected",
    },
    Message {
        id: "state.msg.nothing_selected_to_cut",
        source: "Nothing selected to cut",
    },
    Message {
        id: "state.msg.nothing_to_cancel",
        source: "Nothing to cancel",
    },
    Message {
        id: "state.msg.nothing_to_format",
        source: "Nothing to format",
    },
    Message {
        id: "state.msg.nothing_to_move",
        source: "Nothing to move",
    },
    Message {
        id: "state.msg.nothing_to_navigate_back_to",
        source: "Nothing to navigate back to",
    },
    Message {
        id: "state.msg.nothing_to_navigate_forward_to",
        source: "Nothing to navigate forward to",
    },
    Message {
        id: "state.msg.nothing_to_reload",
        source: "Nothing to reload",
    },
    Message {
        id: "state.msg.nothing_to_rename_here",
        source: "Nothing to rename here",
    },
    Message {
        id: "state.msg.nothing_to_replace",
        source: "Nothing to replace",
    },
    Message {
        id: "state.msg.nothing_to_restore",
        source: "Nothing to restore",
    },
    Message {
        id: "state.msg.nothing_to_retry",
        source: "Nothing to retry",
    },
    Message {
        id: "state.msg.nothing_to_run_add_lumen_launch_json_or_open_a_file_or_d_915ff98",
        source: "Nothing to run: add .lumen/launch.json or open a file, or /debug <adapter> <program>",
    },
    Message {
        id: "state.msg.nothing_to_save",
        source: "Nothing to save",
    },
    Message {
        id: "state.msg.nothing_to_select_at_the_caret",
        source: "Nothing to select at the caret",
    },
    Message {
        id: "state.msg.notifications_cleared",
        source: "Notifications cleared",
    },
    Message {
        id: "state.msg.notifications_from_lumen_look_like_this",
        source: "Notifications from Lumen look like this.",
    },
    Message {
        id: "state.msg.off",
        source: "off",
    },
    Message {
        id: "state.msg.on",
        source: "on",
    },
    Message {
        id: "state.msg.only_http_and_https_urls_are_supported",
        source: "only http:// and https:// URLs are supported",
    },
    Message {
        id: "state.msg.only_session_tabs_can_be_renamed",
        source: "Only session tabs can be renamed",
    },
    Message {
        id: "state.msg.open_a_file_in_the_editor_first",
        source: "Open a file in the editor first",
    },
    Message {
        id: "state.msg.open_a_file_in_the_editor_to_set_a_breakpoint",
        source: "Open a file in the editor to set a breakpoint",
    },
    Message {
        id: "state.msg.open_a_git_repository_to_create_a_workspace",
        source: "Open a git repository to create a workspace",
    },
    Message {
        id: "state.msg.open_a_pull_request_first_forge_pr_view_selector_then_comment",
        source: "Open a pull request first (/forge pr-view <selector>) then comment",
    },
    Message {
        id: "state.msg.open_the_split_editor_to_sync_scrolling",
        source: "Open the split editor to sync scrolling",
    },
    Message {
        id: "state.msg.opened_arg0",
        source: "Opened {arg0}",
    },
    Message {
        id: "state.msg.opened_in_default_app_arg0",
        source: "Opened {arg0} in the default app",
    },
    Message {
        id: "state.msg.opened_path_in_arg0",
        source: "Opened {path} in {arg0}",
    },
    Message {
        id: "state.msg.opened_permission_settings",
        source: "Opened permission settings",
    },
    Message {
        id: "state.msg.opened_session_id",
        source: "Opened session {id}",
    },
    Message {
        id: "state.msg.opened_split_pane_horizontally",
        source: "Opened split pane horizontally",
    },
    Message {
        id: "state.msg.opened_split_pane_vertically",
        source: "Opened split pane vertically",
    },
    Message {
        id: "state.msg.opened_system_browser_workspace_cdp_unavailable_reason",
        source: "Opened system browser; workspace CDP unavailable: {reason}",
    },
    Message {
        id: "state.msg.opened_target",
        source: "Opened {target}",
    },
    Message {
        id: "state.msg.opening_arg0",
        source: "Opening {arg0}…",
    },
    Message {
        id: "state.msg.outdent_with_in_normal_mode",
        source: "Outdent with `<<` in Normal mode",
    },
    Message {
        id: "state.msg.outline_type_to_filter_enter_jumps",
        source: "Outline · type to filter · Enter jumps",
    },
    Message {
        id: "state.msg.outside_the_workspace",
        source: "outside the workspace",
    },
    Message {
        id: "state.msg.outside_the_workspace_arg0_arg1",
        source: "Outside the workspace: {arg0}:{arg1}",
    },
    Message {
        id: "state.msg.page_element",
        source: "page element",
    },
    Message {
        id: "state.msg.page_is_no_longer_open",
        source: "Page is no longer open",
    },
    Message {
        id: "state.msg.pane_already_even",
        source: "Pane sizes are already even",
    },
    Message {
        id: "state.msg.pane_equalized",
        source: "Pane sizes equalized",
    },
    Message {
        id: "state.msg.pane_expanded",
        source: "Pane expanded",
    },
    Message {
        id: "state.msg.pane_no_splits",
        source: "No split panes to equalize",
    },
    Message {
        id: "state.msg.pane_nothing_to_expand",
        source: "Nothing to expand",
    },
    Message {
        id: "state.msg.pane_sizes_restored",
        source: "Pane sizes restored",
    },
    Message {
        id: "state.msg.pane_too_narrow_to_split_horizontally",
        source: "Pane too narrow to split horizontally",
    },
    Message {
        id: "state.msg.pane_too_short_to_split_vertically",
        source: "Pane too short to split vertically",
    },
    Message {
        id: "state.msg.paste_cancelled",
        source: "Paste cancelled",
    },
    Message {
        id: "state.msg.pasted_image_from_clipboard",
        source: "Pasted image from clipboard",
    },
    Message {
        id: "state.msg.pasted_image_path_typed_in_the_terminal",
        source: "Pasted the image path in the terminal",
    },
    Message {
        id: "state.msg.path_leaves_the_workspace_through_a_link_rel",
        source: "Path leaves the workspace through a link: {rel}",
    },
    Message {
        id: "state.msg.path_lines_l_bytes_b_action",
        source: "\"{path}\" {lines}L, {bytes}B {action}",
    },
    Message {
        id: "state.msg.path_lines_l_bytes_b_written",
        source: "\"{path}\" {lines}L, {bytes}B written",
    },
    Message {
        id: "state.msg.path_must_be_inside_the_workspace_path",
        source: "Path must be inside the workspace: {path}",
    },
    Message {
        id: "state.msg.paused_reason",
        source: "Paused ({reason})",
    },
    Message {
        id: "state.msg.pet_disabled",
        source: "Pet disabled",
    },
    Message {
        id: "state.msg.pet_enabled",
        source: "Pet enabled",
    },
    Message {
        id: "state.msg.pet_hidden",
        source: "Pet hidden",
    },
    Message {
        id: "state.msg.pet_shown",
        source: "Pet shown",
    },
    Message {
        id: "state.msg.plan_off",
        source: "Plan mode off",
    },
    Message {
        id: "state.msg.plan_on",
        source: "Plan mode on: Lumen proposes a plan before editing.",
    },
    Message {
        id: "state.msg.plugin_error_err",
        source: "Plugin error: {err}",
    },
    Message {
        id: "state.msg.plugin_error_no_plugin_id_run_plugins_list",
        source: "Plugin error: no plugin '{id}'; run /plugins list",
    },
    Message {
        id: "state.msg.plugin_error_unknown_plugin_subcommand_other_use_list_tr_914dd1d",
        source: "Plugin error: Unknown /plugin subcommand '{other}'. Use list|trust <id>|untrust <id>|enable <id>|disable <id>|reload",
    },
    Message {
        id: "state.msg.plugin_state_updated",
        source: "Plugin state updated",
    },
    Message {
        id: "state.msg.pre_launch_task_name_could_not_start_the_integrated_term_33e0325",
        source: "Pre-launch task `{name}` could not start: the integrated terminal failed",
    },
    Message {
        id: "state.msg.pre_launch_task_name_failed_exit_code",
        source: "Pre-launch task `{name}` failed (exit {code})",
    },
    Message {
        id: "state.msg.precheck_worker_stopped_unexpectedly",
        source: "precheck worker stopped unexpectedly",
    },
    Message {
        id: "state.msg.press_the_new_shortcut_or_esc_to_cancel",
        source: "Press the new shortcut, or Esc to cancel",
    },
    Message {
        id: "state.msg.preview_is_available_for_markdown_files",
        source: "Preview is available for Markdown files",
    },
    Message {
        id: "state.msg.profile_name_applied",
        source: "Profile: {name}{applied}",
    },
    Message {
        id: "state.msg.profile_name_is_required",
        source: "Profile name is required",
    },
    Message {
        id: "state.msg.profile_removed",
        source: "Profile removed",
    },
    Message {
        id: "state.msg.program_failed_to_run",
        source: "could not run {program}: {err}",
    },
    Message {
        id: "state.msg.project_cleared",
        source: "Project cleared",
    },
    Message {
        id: "state.msg.project_command_sub",
        source: "Project command: {sub}",
    },
    Message {
        id: "state.msg.project_error_err",
        source: "Project error: {err}",
    },
    Message {
        id: "state.msg.prompt_sent_from_the_workspace_board",
        source: "Prompt sent from the workspace board",
    },
    Message {
        id: "state.msg.provider_unavailable_for_arg0_arg1",
        source: "Provider unavailable for {arg0}: {arg1}",
    },
    Message {
        id: "state.msg.published_the_branch",
        source: "Published the branch",
    },
    Message {
        id: "state.msg.pull",
        source: "Pull",
    },
    Message {
        id: "state.msg.pulled",
        source: "Pulled",
    },
    Message {
        id: "state.msg.push",
        source: "Push",
    },
    Message {
        id: "state.msg.pushed",
        source: "Pushed",
    },
    Message {
        id: "state.msg.queued_message_moved_to_the_composer",
        source: "Queued message moved to the composer",
    },
    Message {
        id: "state.msg.queued_message_removed",
        source: "Queued message removed",
    },
    Message {
        id: "state.msg.queued_prompt",
        source: "Queued prompt",
    },
    Message {
        id: "state.msg.queued_prompt_for_session_id",
        source: "Queued prompt for session {id}",
    },
    Message {
        id: "state.msg.queued_prompt_limit_reached_max_pending_prompts_dropped_e70cdc2",
        source: "Queued prompt limit reached ({MAX_PENDING_PROMPTS}) · dropped the oldest",
    },
    Message {
        id: "state.msg.queued_prompt_not_sent_save_or_discard_the_editor_buffer_first",
        source: "Queued prompt not sent: save or discard the editor buffer first",
    },
    Message {
        id: "state.msg.queued_prompt_not_sent_workspace_not_found_workspace",
        source: "Queued prompt not sent: workspace not found: {workspace}",
    },
    Message {
        id: "state.msg.queued_session_not_found_session_routed_to_active_session",
        source: "Queued session not found: {session} · routed to active session",
    },
    Message {
        id: "state.msg.quiet_hours_arg0_to_arg1",
        source: "Quiet hours {arg0} to {arg1}",
    },
    Message {
        id: "state.msg.quiet_hours_off",
        source: "Quiet hours off",
    },
    Message {
        id: "state.msg.quiet_hours_on",
        source: "Quiet hours on",
    },
    Message {
        id: "state.msg.ran_history_command_arg0",
        source: "Ran history command: {arg0}",
    },
    Message {
        id: "state.msg.ran_quick_command_arg0",
        source: "Ran quick command: {arg0}",
    },
    Message {
        id: "state.msg.raw_view",
        source: "Raw view",
    },
    Message {
        id: "state.msg.read_failed_err",
        source: "Read failed: {err}",
    },
    Message {
        id: "state.msg.read_notifications_cleared",
        source: "Read notifications cleared",
    },
    Message {
        id: "state.msg.reading_clipboard_image",
        source: "Reading clipboard image…",
    },
    Message {
        id: "state.msg.reading_staged_changes",
        source: "Reading staged changes…",
    },
    Message {
        id: "state.msg.reading_the_outline",
        source: "Reading the outline…",
    },
    Message {
        id: "state.msg.recent_files_and_workspaces_cleared",
        source: "Recent files and workspaces cleared",
    },
    Message {
        id: "state.msg.redo",
        source: "Redo",
    },
    Message {
        id: "state.msg.refreshed_console_and_network_logs",
        source: "Refreshed console and network logs",
    },
    Message {
        id: "state.msg.refreshing_files",
        source: "Refreshing files…",
    },
    Message {
        id: "state.msg.refreshing_live_page",
        source: "Refreshing live page",
    },
    Message {
        id: "state.msg.refusing_to_restore_through_symlink_path",
        source: "refusing to restore through symlink: {path}",
    },
    Message {
        id: "state.msg.refusing_to_restore_through_symlink_relative",
        source: "refusing to restore through symlink: {relative}",
    },
    Message {
        id: "state.msg.rel_already_exists",
        source: "{rel} already exists",
    },
    Message {
        id: "state.msg.releases_url_must_start_with_http_or_https",
        source: "Releases URL must start with http:// or https://",
    },
    Message {
        id: "state.msg.releases_url_url",
        source: "Releases URL: {url}",
    },
    Message {
        id: "state.msg.reload_failed_err",
        source: "Reload failed: {err}",
    },
    Message {
        id: "state.msg.reloaded",
        source: "Reloaded",
    },
    Message {
        id: "state.msg.reloaded_arg0",
        source: "Reloaded {arg0}",
    },
    Message {
        id: "state.msg.reloading",
        source: "Reloading",
    },
    Message {
        id: "state.msg.removed_annotation_id",
        source: "Removed annotation {id}",
    },
    Message {
        id: "state.msg.removed_arg0_workspaces",
        source: "Removed {arg0} workspaces",
    },
    Message {
        id: "state.msg.removed_automation_arg0",
        source: "Removed automation {arg0}",
    },
    Message {
        id: "state.msg.removed_automation_id",
        source: "Removed automation {id}",
    },
    Message {
        id: "state.msg.removed_workspace_name",
        source: "Removed workspace {name}",
    },
    Message {
        id: "state.msg.rename_discarded_the_buffer_changed_meanwhile",
        source: "Rename discarded · the buffer changed meanwhile",
    },
    Message {
        id: "state.msg.rename_enter_to_confirm_esc_to_cancel",
        source: "Rename · Enter to confirm, Esc to cancel",
    },
    Message {
        id: "state.msg.rename_needs_a_name_without_spaces",
        source: "Rename needs a name without spaces",
    },
    Message {
        id: "state.msg.rename_symbol_type_the_new_name_enter_applies",
        source: "Rename symbol · type the new name, Enter applies",
    },
    Message {
        id: "state.msg.renamed_from_to_to",
        source: "Renamed {from} to {to}",
    },
    Message {
        id: "state.msg.renamed_session_to_arg0",
        source: "Renamed session to {arg0}",
    },
    Message {
        id: "state.msg.renaming_to_name",
        source: "Renaming to {name}…",
    },
    Message {
        id: "state.msg.reopened_path",
        source: "Reopened {path}",
    },
    Message {
        id: "state.msg.replace_enter_replaces_modifier_enter_replaces_all",
        source: "Replace · Enter replaces · {modifier}+Enter replaces all",
    },
    Message {
        id: "state.msg.replace_is_already_running",
        source: "Replace is already running",
    },
    Message {
        id: "state.msg.replace_no_match_for_arg0",
        source: "Replace · no match for {arg0}",
    },
    Message {
        id: "state.msg.replace_stopped_unexpectedly",
        source: "Replace stopped unexpectedly",
    },
    Message {
        id: "state.msg.replaced_count_match_arg0",
        source: "Replaced {count} match{arg0}",
    },
    Message {
        id: "state.msg.replaced_count_selection_arg0",
        source: "Replaced {count} selection{arg0}",
    },
    Message {
        id: "state.msg.replaced_matches_in_files",
        source: "Replaced {matches} in {files}",
    },
    Message {
        id: "state.msg.replaced_status",
        source: "Replaced · {status}",
    },
    Message {
        id: "state.msg.replacing_count_matches",
        source: "Replacing {count} matches…",
    },
    Message {
        id: "state.msg.repository_settings_are_already_trusted",
        source: "Repository settings are already trusted",
    },
    Message {
        id: "state.msg.repository_settings_are_no_longer_trusted",
        source: "Repository settings are no longer trusted",
    },
    Message {
        id: "state.msg.repository_settings_saved_to_lumen_repo_json",
        source: "Repository settings saved to .lumen/repo.json",
    },
    Message {
        id: "state.msg.repository_settings_trusted_the_setup_script_runs_in_new_d8a37fc",
        source: "Repository settings trusted · the setup script runs in new worktrees",
    },
    Message {
        id: "state.msg.resolve_the_conflicts_before_committing",
        source: "Resolve the conflicts before committing",
    },
    Message {
        id: "state.msg.resolved_one_conflict_in_rel",
        source: "Resolved one conflict in {rel}",
    },
    Message {
        id: "state.msg.resolved_rel_and_staged_it",
        source: "Resolved {rel} and staged it",
    },
    Message {
        id: "state.msg.restore_count_file_s_to_back_turn_s_back_run_rewind_conf_a4b2cb9",
        source: "Restore {count} file(s) to {back} turn(s) back? Run /rewind confirm to apply",
    },
    Message {
        id: "state.msg.restore_count_file_s_to_turn_turn_id_run_rewind_confirm_7ddd03c",
        source: "Restore {count} file(s) to turn #{turn_id}? Run /rewind confirm or press Restore",
    },
    Message {
        id: "state.msg.restore_failed_for_path_err_suffix",
        source: "restore failed for {path}: {err}; {suffix}",
    },
    Message {
        id: "state.msg.restored_arg0",
        source: "Restored {arg0}",
    },
    Message {
        id: "state.msg.restored_count_file_s_to_the_checkpoint",
        source: "Restored {count} file(s) to the checkpoint",
    },
    Message {
        id: "state.msg.restored_files",
        source: "Restored {files}",
    },
    Message {
        id: "state.msg.restoring_files",
        source: "Restoring files…",
    },
    Message {
        id: "state.msg.retry_could_not_start_a_turn",
        source: "Retry could not start a turn",
    },
    Message {
        id: "state.msg.revealed_path",
        source: "Revealed {path}",
    },
    Message {
        id: "state.msg.revealed_rel",
        source: "Revealed {rel}",
    },
    Message {
        id: "state.msg.review_the_access_request_in_bots",
        source: "Review the access request in Bots",
    },
    Message {
        id: "state.msg.reviewing_sidebar_ordering_race",
        source: "Reviewing sidebar ordering race…",
    },
    Message {
        id: "state.msg.rollback_could_not_restore_n_file_s",
        source: "rollback could not restore {n} file(s)",
    },
    Message {
        id: "state.msg.running_diagnostics",
        source: "Running diagnostics…",
    },
    Message {
        id: "state.msg.running_pre_launch_task_name",
        source: "Running pre-launch task {name}",
    },
    Message {
        id: "state.msg.same_verb_arg0",
        source: "{same_verb} {arg0}",
    },
    Message {
        id: "state.msg.save_cancelled_buffer_changed_while_formatting",
        source: "Save cancelled · buffer changed while formatting",
    },
    Message {
        id: "state.msg.save_failed_err",
        source: "Save failed: {err}",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_creating_another_note",
        source: "Save or discard the editor buffer before creating another note",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_leaving_the_file_viewer",
        source: "Save or discard the editor buffer before leaving the file viewer",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_opening_another_note",
        source: "Save or discard the editor buffer before opening another note",
    },
    Message {
        id: "state.msg.save_or_discard_the_editor_buffer_before_switching_workspace",
        source: "Save or discard the editor buffer before switching workspace",
    },
    Message {
        id: "state.msg.saved_arg0",
        source: "Saved {arg0}",
    },
    Message {
        id: "state.msg.saved_profile_name",
        source: "Saved profile: {name}",
    },
    Message {
        id: "state.msg.saved_the_review_note",
        source: "Saved the review note",
    },
    Message {
        id: "state.msg.screenshot_directory_create_failed_err",
        source: "screenshot directory create failed: {err}",
    },
    Message {
        id: "state.msg.screenshot_path_is_missing",
        source: "screenshot path is missing",
    },
    Message {
        id: "state.msg.screenshot_saved_path",
        source: "Screenshot saved: {path}",
    },
    Message {
        id: "state.msg.screenshot_write_failed_err",
        source: "Screenshot write failed: {err}",
    },
    Message {
        id: "state.msg.search_cancelled_matches_arg0",
        source: "Search cancelled · {matches} {arg0}",
    },
    Message {
        id: "state.msg.search_discarded_workspace_changed",
        source: "Search discarded · workspace changed",
    },
    Message {
        id: "state.msg.search_failed_error",
        source: "Search failed: {error}",
    },
    Message {
        id: "state.msg.search_is_not_available_on_this_page",
        source: "Search is not available on this page",
    },
    Message {
        id: "state.msg.search_stopped_unexpectedly",
        source: "Search stopped unexpectedly",
    },
    Message {
        id: "state.msg.select_a_workspace_to_remove_first",
        source: "Select a workspace to remove first",
    },
    Message {
        id: "state.msg.select_all_is_available_in_the_composer_and_the_file_editor",
        source: "Select all is available in the composer and the file editor",
    },
    Message {
        id: "state.msg.select_text_to_copy",
        source: "Select text to copy",
    },
    Message {
        id: "state.msg.select_text_to_cut",
        source: "Select text to cut",
    },
    Message {
        id: "state.msg.selected_all_editor_text",
        source: "Selected all editor text",
    },
    Message {
        id: "state.msg.selected_needle_press_again_for_next",
        source: "Selected {needle} · press again for next",
    },
    Message {
        id: "state.msg.selected_page_closed_attached_to_another_page",
        source: "Selected page closed; attached to another page",
    },
    Message {
        id: "state.msg.sent_the_review_notes_to_the_agent",
        source: "Sent the review notes to the agent",
    },
    Message {
        id: "state.msg.session_changed_while_compacting_compaction_skipped",
        source: "Session changed while compacting; compaction skipped",
    },
    Message {
        id: "state.msg.session_deleted",
        source: "Session deleted",
    },
    Message {
        id: "state.msg.session_history_cleared",
        source: "Session history cleared",
    },
    Message {
        id: "state.msg.session_no_longer_exists",
        source: "Session no longer exists",
    },
    Message {
        id: "state.msg.session_not_found_id",
        source: "Session not found: {id}",
    },
    Message {
        id: "state.msg.setup_timeout_must_be_a_whole_number_of_seconds",
        source: "Setup timeout must be a whole number of seconds",
    },
    Message {
        id: "state.msg.share_failed_err",
        source: "Share failed: {err}",
    },
    Message {
        id: "state.msg.share_link_copied",
        source: "Share link copied",
    },
    Message {
        id: "state.msg.share_link_revoked",
        source: "Share link revoked",
    },
    Message {
        id: "state.msg.share_links_carry_no_files_open_the_bundle",
        source: "Share links carry no files. Open the shared bundle file to import it",
    },
    Message {
        id: "state.msg.share_ready_shown",
        source: "Share ready: {shown}",
    },
    Message {
        id: "state.msg.shortcut_saved",
        source: "Shortcut saved",
    },
    Message {
        id: "state.msg.shortcuts_reloaded",
        source: "Shortcuts reloaded",
    },
    Message {
        id: "state.msg.shortcuts_reset_to_defaults",
        source: "Shortcuts reset to defaults",
    },
    Message {
        id: "state.msg.showing_dotfiles",
        source: "Showing dotfiles",
    },
    Message {
        id: "state.msg.showing_git_ignored_files",
        source: "Showing git-ignored files",
    },
    Message {
        id: "state.msg.sidebar_width_px_px",
        source: "Sidebar width: {px}px",
    },
    Message {
        id: "state.msg.single_cursor",
        source: "Single cursor",
    },
    Message {
        id: "state.msg.skill_disabled",
        source: "Skill disabled",
    },
    Message {
        id: "state.msg.skill_enabled",
        source: "Skill enabled",
    },
    Message {
        id: "state.msg.skill_file_is_missing",
        source: "Skill file is missing",
    },
    Message {
        id: "state.msg.skill_import_cancelled",
        source: "Skill import cancelled",
    },
    Message {
        id: "state.msg.skill_import_review",
        source: "Review the skill files before installing",
    },
    Message {
        id: "state.msg.skill_imported_names",
        source: "Installed skills: {names}",
    },
    Message {
        id: "state.msg.skill_install_failed_err",
        source: "Could not install the skill: {err}",
    },
    Message {
        id: "state.msg.skill_installed_name",
        source: "Installed skill {name}",
    },
    Message {
        id: "state.msg.skill_share_ready_path",
        source: "Share file saved at {path}",
    },
    Message {
        id: "state.msg.skill_update_failed",
        source: "Could not update the skill.",
    },
    Message {
        id: "state.msg.skill_updated",
        source: "Skill updated",
    },
    Message {
        id: "state.msg.skill_updates_found_n",
        source: "{n} skill updates available",
    },
    Message {
        id: "state.msg.snapshot_for_path_was_too_large_to_keep_cannot_restore_it",
        source: "snapshot for {path} was too large to keep; cannot restore it",
    },
    Message {
        id: "state.msg.snapshot_object_hash_is_corrupt",
        source: "snapshot object {hash} is corrupt",
    },
    Message {
        id: "state.msg.snapshot_object_hash_is_missing_err",
        source: "snapshot object {hash} is missing: {err}",
    },
    Message {
        id: "state.msg.snapshot_object_hash_is_too_large",
        source: "snapshot object {hash} is too large",
    },
    Message {
        id: "state.msg.source_view",
        source: "Source view",
    },
    Message {
        id: "state.msg.split_closed",
        source: "Split closed",
    },
    Message {
        id: "state.msg.split_editor_two_panes",
        source: "Split editor: two panes",
    },
    Message {
        id: "state.msg.split_orientation_toggled",
        source: "Split orientation toggled",
    },
    Message {
        id: "state.msg.split_pane_switched_buffer",
        source: "Split pane switched buffer",
    },
    Message {
        id: "state.msg.split_ratio_ratio",
        source: "Split ratio: {ratio}",
    },
    Message {
        id: "state.msg.split_scroll_sync_off",
        source: "Split scroll sync off",
    },
    Message {
        id: "state.msg.split_scroll_sync_on",
        source: "Split scroll sync on",
    },
    Message {
        id: "state.msg.split_session_is_read_only_open_in_primary_to_reply",
        source: "Split session is read-only · open in primary to reply",
    },
    Message {
        id: "state.msg.split_terminal_closed",
        source: "Split terminal closed",
    },
    Message {
        id: "state.msg.split_terminal_open",
        source: "Split terminal open",
    },
    Message {
        id: "state.msg.stage_a_file_to_commit",
        source: "Stage a file to commit",
    },
    Message {
        id: "state.msg.stage_changes_before_asking_for_a_commit_message",
        source: "Stage changes before asking for a commit message",
    },
    Message {
        id: "state.msg.staged_changes_finished_after_the_workspace_changed",
        source: "Staged changes finished after the workspace changed",
    },
    Message {
        id: "state.msg.staged_path",
        source: "Staged {path}",
    },
    Message {
        id: "state.msg.starting_language_server_arg0",
        source: "Starting language server {arg0}…",
    },
    Message {
        id: "state.msg.state_diagnostics",
        source: "{state} · {diagnostics}",
    },
    Message {
        id: "state.msg.steering",
        source: "Steering: sending now and interrupting the run",
    },
    Message {
        id: "state.msg.stop_the_active_turn_before_generating_a_commit_message",
        source: "Stop the active turn before generating a commit message",
    },
    Message {
        id: "state.msg.stop_the_active_turn_before_sending_review_notes",
        source: "Stop the active turn before sending review notes",
    },
    Message {
        id: "state.msg.stopped_at_the_checkpoint_limit",
        source: " · stopped at the checkpoint limit",
    },
    Message {
        id: "state.msg.stopped_loading",
        source: "Stopped loading",
    },
    Message {
        id: "state.msg.stopped_watching_arg0",
        source: "Stopped watching {arg0}",
    },
    Message {
        id: "state.msg.stopping_on_exceptions_arg0",
        source: "Stopping on exceptions: {arg0}",
    },
    Message {
        id: "state.msg.stopping_the_previous_turn",
        source: "Stopping the previous turn…",
    },
    Message {
        id: "state.msg.streaming",
        source: "Streaming…",
    },
    Message {
        id: "state.msg.subject_arg0",
        source: "{subject}: {arg0}",
    },
    Message {
        id: "state.msg.switch_to_another_workspace_first",
        source: "Switch to another workspace first",
    },
    Message {
        id: "state.msg.symbol_list_closed",
        source: "Symbol list closed",
    },
    Message {
        id: "state.msg.synced",
        source: "Synced",
    },
    Message {
        id: "state.msg.table_edit_needs_the_open_editor",
        source: "Cannot edit the table while another file is open in the editor",
    },
    Message {
        id: "state.msg.table_header_row_stays",
        source: "The header row cannot be removed.",
    },
    Message {
        id: "state.msg.table_nothing_to_save",
        source: "Nothing to save: the table has no changes.",
    },
    Message {
        id: "state.msg.table_view_arg0_columns_arg1_rows",
        source: "Table view · {arg0} columns · {arg1} rows",
    },
    Message {
        id: "state.msg.table_view_is_available_for_json_csv_and_tsv_files",
        source: "Table view is available for JSON, CSV and TSV files",
    },
    Message {
        id: "state.msg.table_view_unavailable_err",
        source: "Table view unavailable: {err}",
    },
    Message {
        id: "state.msg.tailscale_cert_failed",
        source: "tailscale cert failed: {err}",
    },
    Message {
        id: "state.msg.tailscale_missing",
        source: "tailscale CLI not found",
    },
    Message {
        id: "state.msg.tailscale_no_magicdns",
        source: "Tailscale has no MagicDNS name for this machine",
    },
    Message {
        id: "state.msg.tailscale_serve_failed",
        source: "tailscale serve failed: {err}",
    },
    Message {
        id: "state.msg.target_does_not_exist",
        source: "{target} does not exist",
    },
    Message {
        id: "state.msg.target_pane_not_found",
        source: "Target pane not found",
    },
    Message {
        id: "state.msg.task_has_no_link",
        source: "This item has no link to open.",
    },
    Message {
        id: "state.msg.task_new_issue_hint",
        source: "Complete the command to create the issue, then press Enter.",
    },
    Message {
        id: "state.msg.telemetry_opted_in_saved",
        source: "Telemetry opt-in saved. Nothing is sent yet.",
    },
    Message {
        id: "state.msg.telemetry_opted_out_saved",
        source: "Telemetry opt-out saved. Nothing is sent.",
    },
    Message {
        id: "state.msg.terminal_bell",
        source: "Terminal: bell",
    },
    Message {
        id: "state.msg.terminal_bell_2",
        source: "Terminal bell",
    },
    Message {
        id: "state.msg.terminal_cleared",
        source: "Terminal cleared",
    },
    Message {
        id: "state.msg.terminal_closed",
        source: "Terminal closed",
    },
    Message {
        id: "state.msg.terminal_directory_cwd",
        source: "Terminal directory: {cwd}",
    },
    Message {
        id: "state.msg.terminal_directory_not_known_yet",
        source: "Terminal directory not known yet",
    },
    Message {
        id: "state.msg.terminal_exited_press_enter_to_restart",
        source: "Terminal exited · press Enter to restart",
    },
    Message {
        id: "state.msg.terminal_failed_err",
        source: "Terminal failed: {err}",
    },
    Message {
        id: "state.msg.terminal_font_arg0",
        source: "Terminal font: {arg0}",
    },
    Message {
        id: "state.msg.terminal_has_a_running_command_close_the_tab_again_to_stop_it",
        source: "Terminal has a running command · close the tab again to stop it",
    },
    Message {
        id: "state.msg.terminal_input_modes_reset",
        source: "Terminal input modes reset",
    },
    Message {
        id: "state.msg.terminal_is_not_running",
        source: "Terminal is not running",
    },
    Message {
        id: "state.msg.terminal_line_height_px_px",
        source: "Terminal line height: {px} px",
    },
    Message {
        id: "state.msg.terminal_palette_arg0",
        source: "Terminal palette: {arg0}",
    },
    Message {
        id: "state.msg.terminal_program",
        source: "Terminal: {program}",
    },
    Message {
        id: "state.msg.terminal_renamed_to_title",
        source: "Terminal renamed to {title}",
    },
    Message {
        id: "state.msg.terminal_restarted",
        source: "Terminal restarted",
    },
    Message {
        id: "state.msg.terminal_scheme_arg0",
        source: "Terminal colour scheme: {arg0}",
    },
    Message {
        id: "state.msg.terminal_scheme_default",
        source: "Terminal colour scheme: named palette",
    },
    Message {
        id: "state.msg.terminal_title_cleared",
        source: "Terminal title cleared",
    },
    Message {
        id: "state.msg.test_notification",
        source: "Test notification",
    },
    Message {
        id: "state.msg.test_notification_added_to_the_inbox_desktop_notificatio_b6b49c3",
        source: "Test notification added to the inbox · desktop notifications are off",
    },
    Message {
        id: "state.msg.test_notification_added_to_the_inbox_reason",
        source: "Test notification added to the inbox · {reason}",
    },
    Message {
        id: "state.msg.test_notification_sent",
        source: "Test notification sent",
    },
    Message {
        id: "state.msg.that_checkpoint_belongs_to_another_session",
        source: "That checkpoint belongs to another session",
    },
    Message {
        id: "state.msg.that_device_is_no_longer_paired",
        source: "That device is no longer paired",
    },
    Message {
        id: "state.msg.that_link_cannot_be_opened",
        source: "That link cannot be opened",
    },
    Message {
        id: "state.msg.that_match_is_no_longer_in_the_results",
        source: "That match is no longer in the results",
    },
    Message {
        id: "state.msg.that_run_workspace_is_no_longer_available",
        source: "That run workspace is no longer available.",
    },
    Message {
        id: "state.msg.that_session_no_longer_exists",
        source: "That session no longer exists",
    },
    Message {
        id: "state.msg.the_agent_reply_is_no_longer_available",
        source: "The agent reply is no longer available",
    },
    Message {
        id: "state.msg.the_agent_returned_no_commit_message",
        source: "The agent returned no commit message",
    },
    Message {
        id: "state.msg.the_command_failed_err",
        source: "The command failed: {err}",
    },
    Message {
        id: "state.msg.the_command_must_be_one_line_of_text",
        source: "The command must be one line of text",
    },
    Message {
        id: "state.msg.the_edit_worker_stopped_unexpectedly",
        source: "the edit worker stopped unexpectedly",
    },
    Message {
        id: "state.msg.the_language_server_did_not_answer_formatting_using_the_d0e3f97",
        source: "The language server did not answer formatting · using the formatter command",
    },
    Message {
        id: "state.msg.the_language_server_does_not_offer_the_command_arg0",
        source: "The language server does not offer the command {arg0}",
    },
    Message {
        id: "state.msg.the_language_server_does_not_support_what",
        source: "The language server does not support {what}",
    },
    Message {
        id: "state.msg.the_language_server_is_still_starting_try_what_again_in_a_moment",
        source: "The language server is still starting · try {what} again in a moment",
    },
    Message {
        id: "state.msg.the_language_server_is_stopped_lsp_start",
        source: "The language server is stopped · /lsp start",
    },
    Message {
        id: "state.msg.the_main_checkout_stays_in_the_list",
        source: "The main checkout stays in the list",
    },
    Message {
        id: "state.msg.the_open_file_changed_meanwhile_so_its_edits_were_not_applied",
        source: "the open file changed meanwhile, so its edits were not applied",
    },
    Message {
        id: "state.msg.the_open_file_moved_with_it",
        source: "the open file moved with it",
    },
    Message {
        id: "state.msg.the_open_file_was_deleted_the_buffer_is_still_open",
        source: "the open file was deleted (the buffer is still open)",
    },
    Message {
        id: "state.msg.the_port_must_be_1_to_65535",
        source: "The port must be 1 to 65535",
    },
    Message {
        id: "state.msg.the_program_is_running_pause_it_first",
        source: "The program is running: pause it first",
    },
    Message {
        id: "state.msg.the_server_could_not_resolve_the_code_action",
        source: "The server could not resolve the code action",
    },
    Message {
        id: "state.msg.theme_name",
        source: "Theme: {name}",
    },
    Message {
        id: "state.msg.theme_not_found_id",
        source: "Theme not found: {id}",
    },
    Message {
        id: "state.msg.there_are_no_workspace_hooks_to_trust",
        source: "There are no workspace hooks to trust",
    },
    Message {
        id: "state.msg.there_is_no_commit_to_amend_yet",
        source: "There is no commit to amend yet",
    },
    Message {
        id: "state.msg.there_is_no_lumen_repo_json_to_trust",
        source: "There is no .lumen/repo.json to trust",
    },
    Message {
        id: "state.msg.there_is_no_workspace_mcp_configuration_to_trust",
        source: "There is no workspace MCP configuration to trust",
    },
    Message {
        id: "state.msg.thinking",
        source: "Thinking…",
    },
    Message {
        id: "state.msg.this_diff_cannot_be_applied_hunk_by_hunk",
        source: "This diff cannot be applied hunk by hunk",
    },
    Message {
        id: "state.msg.this_repository_has_no_remote",
        source: "This repository has no remote",
    },
    Message {
        id: "state.msg.threads_can_be_selected_while_the_program_is_paused",
        source: "Threads can be selected while the program is paused",
    },
    Message {
        id: "state.msg.title_enter_opens_esc_closes",
        source: "{title} · Enter opens · Esc closes",
    },
    Message {
        id: "state.msg.to_already_exists",
        source: "{to} already exists",
    },
    Message {
        id: "state.msg.too_many_account_profiles",
        source: "Too many account profiles",
    },
    Message {
        id: "state.msg.too_many_background_commands_running_not_started_label",
        source: "Too many background commands running; not started: {label}",
    },
    Message {
        id: "state.msg.too_many_running_agents_max_active_agents_stop_one_with_79cc074",
        source: "Too many running agents ({MAX_ACTIVE_AGENTS}) · stop one with /agents stop <id>",
    },
    Message {
        id: "state.msg.total_matches_selected_as_cursors_arg0",
        source: "{total} matches selected as cursors{arg0}",
    },
    Message {
        id: "state.msg.trash_is_unavailable_rm_can_delete_permanently",
        source: "Trash is unavailable; /rm can delete permanently",
    },
    Message {
        id: "state.msg.turn_complete_title",
        source: "Turn complete · {title}",
    },
    Message {
        id: "state.msg.turn_failed",
        source: "Turn failed",
    },
    Message {
        id: "state.msg.turn_failed_title",
        source: "Turn failed · {title}",
    },
    Message {
        id: "state.msg.type_slash_in_name_to_sign_in",
        source: "Type {slash} in {name} to sign in",
    },
    Message {
        id: "state.msg.type_something_to_find",
        source: "Type something to find",
    },
    Message {
        id: "state.msg.unchanged",
        source: "Unchanged",
    },
    Message {
        id: "state.msg.uncommented_lines",
        source: "Uncommented lines",
    },
    Message {
        id: "state.msg.uncommitted_line_no_commit_to_open",
        source: "Uncommitted line · no commit to open",
    },
    Message {
        id: "state.msg.unknown_agent_agent",
        source: "Unknown agent: {agent}",
    },
    Message {
        id: "state.msg.unknown_agent_id",
        source: "Unknown agent: {id}",
    },
    Message {
        id: "state.msg.unknown_automate_subcommand_other_use_list_add_enable_di_fad9706",
        source: "Unknown /automate subcommand '{other}'. Use list|add|enable|disable|remove|run|history",
    },
    Message {
        id: "state.msg.unknown_browser_subcommand_other_use_panel_open_state_ta_5478800",
        source: "Unknown /browser subcommand '{other}'. Use panel|open|state|tabs|back|forward|reload|stop|find|console|network|emulate|clear|shot|history|design|annotations|close",
    },
    Message {
        id: "state.msg.unknown_debug_adapter_adapter_usage",
        source: "Unknown debug adapter `{adapter}`. {usage}",
    },
    Message {
        id: "state.msg.unknown_device_preset_args_use_arg0_or_off",
        source: "Unknown device preset '{args}'. Use {arg0} or off",
    },
    Message {
        id: "state.msg.unknown_device_preset_id",
        source: "unknown device preset: {id}",
    },
    Message {
        id: "state.msg.unknown_device_preset_id_2",
        source: "Unknown device preset: {id}",
    },
    Message {
        id: "state.msg.unknown_note",
        source: "Unknown note",
    },
    Message {
        id: "state.msg.unknown_shot_option_other",
        source: "Unknown shot option: {other}",
    },
    Message {
        id: "state.msg.unsafe_checkpoint_path_relative",
        source: "unsafe checkpoint path: {relative}",
    },
    Message {
        id: "state.msg.unsaved_edits_for_arg0_choose_save_discard_or_cancel",
        source: "Unsaved edits for {arg0} · choose Save, Discard or Cancel",
    },
    Message {
        id: "state.msg.unsaved_edits_for_arg0_save_or_reload_before_editing_ano_882e385",
        source: "Unsaved edits for {arg0} · /save or /reload before editing another file",
    },
    Message {
        id: "state.msg.unterminated_quote_quote",
        source: "unterminated {quote} quote",
    },
    Message {
        id: "state.msg.update_available_lumen_arg0",
        source: "Update available: Lumen {arg0}",
    },
    Message {
        id: "state.msg.update_channel_cleared",
        source: "Update channel cleared",
    },
    Message {
        id: "state.msg.updating_name",
        source: "Updating {name}",
    },
    Message {
        id: "state.msg.url_has_no_host",
        source: "URL has no host",
    },
    Message {
        id: "state.msg.url_must_not_contain_spaces_or_control_characters",
        source: "URL must not contain spaces or control characters",
    },
    Message {
        id: "state.msg.usage_browser_annotations_remove_id",
        source: "Usage: /browser annotations remove <id>",
    },
    Message {
        id: "state.msg.usage_browser_clear_all_cookies_storage_cache_got_other",
        source: "Usage: /browser clear [all|cookies|storage|cache] (got '{other}')",
    },
    Message {
        id: "state.msg.usage_browser_open_http_s_url_err",
        source: "Usage: /browser open <http(s)://url> · {err}",
    },
    Message {
        id: "state.msg.usage_browser_open_url",
        source: "Usage: /browser open <url>",
    },
    Message {
        id: "state.msg.usage_browser_panel_open_url_state_tabs_back_forward_rel_f61095d",
        source: "Usage: /browser panel | open <url> | state | tabs | back | forward | reload | stop | find <query> | next | prev | console | network | emulate <preset|off> | clear [cookies|storage|cache] | shot [path] [--clip] | history | design <selector> [-- note] | annotations [remove <id>] | close",
    },
    Message {
        id: "state.msg.usage_err",
        source: "{usage}: {err}",
    },
    Message {
        id: "state.msg.usage_find_query",
        source: "Usage: /find <query>",
    },
    Message {
        id: "state.msg.usage_forge_checks_selector",
        source: "Usage: /forge checks <selector>",
    },
    Message {
        id: "state.msg.usage_forge_comment_text",
        source: "Usage: /forge comment <text>",
    },
    Message {
        id: "state.msg.usage_forge_pr_view_selector",
        source: "Usage: /forge pr-view <selector>",
    },
    Message {
        id: "state.msg.usage_format_on_save_on_off",
        source: "Usage: /format-on-save [on|off]",
    },
    Message {
        id: "state.msg.usage_grep_query",
        source: "Usage: /grep <query>",
    },
    Message {
        id: "state.msg.usage_layout_reset",
        source: "Usage: /layout reset",
    },
    Message {
        id: "state.msg.usage_rewind_files_n",
        source: "Usage: /rewind files [n]",
    },
    Message {
        id: "state.msg.usage_rewind_n_restore_files_n_confirm_cancel",
        source: "Usage: /rewind [n|restore|files [n]|confirm|cancel]",
    },
    Message {
        id: "state.msg.usage_search_query",
        source: "Usage: search <query>",
    },
    Message {
        id: "state.msg.usage_spawn_role_prompt",
        source: "Usage: /spawn <role> <prompt>",
    },
    Message {
        id: "state.msg.usage_split_on_off_vertical_horizontal_axis",
        source: "Usage: /split [on|off|vertical|horizontal|axis]",
    },
    Message {
        id: "state.msg.usage_terminal_restart_close_clear_reset_rename_title_cw_16e11d1",
        source: "Usage: /terminal [restart|close|clear|reset|rename <title>|cwd|new|next|prev|tab new|close]",
    },
    Message {
        id: "state.msg.usage_theme_dark_light",
        source: "Usage: /theme [dark|light]",
    },
    Message {
        id: "state.msg.usage_usage",
        source: "Usage: {usage}",
    },
    Message {
        id: "state.msg.usage_usage_quote_a_path_that_contains_spaces",
        source: "Usage: {usage} (quote a path that contains spaces)",
    },
    Message {
        id: "state.msg.usage_vim_on_off",
        source: "Usage: /vim [on|off]",
    },
    Message {
        id: "state.msg.verb_automation_id",
        source: "{verb} automation {id}",
    },
    Message {
        id: "state.msg.viewer",
        source: "Viewer",
    },
    Message {
        id: "state.msg.viewing_arg0",
        source: "Viewing {arg0}",
    },
    Message {
        id: "state.msg.viewing_path",
        source: "Viewing {path}",
    },
    Message {
        id: "state.msg.watching_tail",
        source: "Watching {tail}",
    },
    Message {
        id: "state.msg.went_back",
        source: "Went back",
    },
    Message {
        id: "state.msg.went_forward",
        source: "Went forward",
    },
    Message {
        id: "state.msg.what_failed_arg0",
        source: "{what} failed · {arg0}",
    },
    Message {
        id: "state.msg.window_translucency_off",
        source: "Window translucency off",
    },
    Message {
        id: "state.msg.window_translucency_on",
        source: "Window translucency on",
    },
    Message {
        id: "state.msg.workspace_archived",
        source: "Workspace archived",
    },
    Message {
        id: "state.msg.workspace_arg0",
        source: "Workspace: {arg0}",
    },
    Message {
        id: "state.msg.workspace_awake",
        source: "Workspace awake",
    },
    Message {
        id: "state.msg.workspace_changed_nothing_was_deleted",
        source: "Workspace changed; nothing was deleted",
    },
    Message {
        id: "state.msg.workspace_changed_rel_was_not_duplicated",
        source: "Workspace changed; {rel} was not duplicated",
    },
    Message {
        id: "state.msg.workspace_changed_target_was_not_deleted",
        source: "Workspace changed; {target} was not deleted",
    },
    Message {
        id: "state.msg.workspace_hooks_are_no_longer_trusted",
        source: "Workspace hooks are no longer trusted",
    },
    Message {
        id: "state.msg.workspace_hooks_need_approval_hooks_trust",
        source: "Workspace hooks need approval · /hooks trust",
    },
    Message {
        id: "state.msg.workspace_hooks_trusted_they_run_on_the_events_they_name",
        source: "Workspace hooks trusted · they run on the events they name",
    },
    Message {
        id: "state.msg.workspace_is_unavailable_err",
        source: "workspace is unavailable: {err}",
    },
    Message {
        id: "state.msg.workspace_mcp_servers_are_no_longer_trusted",
        source: "Workspace MCP servers are no longer trusted",
    },
    Message {
        id: "state.msg.workspace_mcp_servers_need_approval_mcp_trust",
        source: "Workspace MCP servers need approval · /mcp trust",
    },
    Message {
        id: "state.msg.workspace_mcp_servers_trusted_they_start_when_a_tool_needs_them",
        source: "Workspace MCP servers trusted · they start when a tool needs them",
    },
    Message {
        id: "state.msg.workspace_moved_since_the_checkpoint_refusing_to_restore",
        source: "workspace moved since the checkpoint; refusing to restore",
    },
    Message {
        id: "state.msg.workspace_muted_path",
        source: "Workspace muted · {path}",
    },
    Message {
        id: "state.msg.workspace_name_reset",
        source: "Workspace name reset",
    },
    Message {
        id: "state.msg.workspace_not_found_arg0",
        source: "Workspace not found: {arg0}",
    },
    Message {
        id: "state.msg.workspace_not_found_path",
        source: "Workspace not found: {path}",
    },
    Message {
        id: "state.msg.workspace_reloaded",
        source: "Reloaded the workspace",
    },
    Message {
        id: "state.msg.workspace_renamed_to_title",
        source: "Workspace renamed to {title}",
    },
    Message {
        id: "state.msg.workspace_restored",
        source: "Workspace restored",
    },
    Message {
        id: "state.msg.workspace_sleeping",
        source: "Workspace sleeping",
    },
    Message {
        id: "state.msg.workspace_trust_forgotten",
        source: "Workspace trust forgotten",
    },
    Message {
        id: "state.msg.workspace_unavailable",
        source: "Workspace unavailable",
    },
    Message {
        id: "state.msg.workspace_unmuted_path",
        source: "Workspace unmuted · {path}",
    },
    Message {
        id: "state.msg.workspace_workspace_is_archived_restore_it_to_run_this_a_6cf8b63",
        source: "workspace {workspace} is archived; restore it to run this automation",
    },
    Message {
        id: "state.msg.workspace_workspace_is_sleeping_wake_it_to_run_this_automation",
        source: "workspace {workspace} is sleeping; wake it to run this automation",
    },
    Message {
        id: "state.msg.worktree_name_branch",
        source: "Worktree {name} · {branch}",
    },
    Message {
        id: "state.msg.write_the_note_first",
        source: "Write the note first",
    },
    Message {
        id: "state.msg.written",
        source: "written",
    },
    Message {
        id: "state.msg.zoom_arg0",
        source: "Zoom {arg0}%",
    },
    Message {
        id: "state.prefs.copy_on_select_off",
        source: "Terminal copy on select off",
    },
    Message {
        id: "state.prefs.copy_on_select_on",
        source: "Terminal copy on select on",
    },
    Message {
        id: "state.prefs.density",
        source: "Density: {value}",
    },
    Message {
        id: "state.prefs.density.comfortable",
        source: "Comfortable",
    },
    Message {
        id: "state.prefs.density.compact",
        source: "Compact",
    },
    Message {
        id: "state.prefs.editor_font",
        source: "Editor font size: {size} px",
    },
    Message {
        id: "state.prefs.indent_auto",
        source: "Default indent: by language",
    },
    Message {
        id: "state.prefs.indent_width",
        source: "Default indent: {n} spaces (applies to files opened next)",
    },
    Message {
        id: "state.prefs.save_failed",
        source: "Could not save preferences: {err}",
    },
    Message {
        id: "state.prefs.scrollback",
        source: "Terminal scrollback: {n} rows",
    },
    Message {
        id: "state.prefs.shell_custom",
        source: "Terminal shell: {shell} (applies to the next terminal)",
    },
    Message {
        id: "state.prefs.shell_default",
        source: "Terminal shell: account default (applies to the next terminal)",
    },
    Message {
        id: "state.prefs.shell_missing",
        source: "Shell not found: {shell}",
    },
    Message {
        id: "state.prefs.sounds_off",
        source: "Notification sounds off",
    },
    Message {
        id: "state.prefs.sounds_on",
        source: "Notification sounds on",
    },
    Message {
        id: "state.prefs.terminal_font",
        source: "Terminal font size: {size} px",
    },
    Message {
        id: "state.prefs.word_wrap_off",
        source: "Word wrap off",
    },
    Message {
        id: "state.prefs.word_wrap_on",
        source: "Word wrap on",
    },
    Message {
        id: "state.settings.approvals",
        source: "Approvals: {value}",
    },
    Message {
        id: "state.settings.effort",
        source: "Effort: {value}",
    },
    Message {
        id: "state.settings.effort_unsupported",
        source: "Effort {value} is not supported by {model}",
    },
    Message {
        id: "state.settings.format_on_save_off",
        source: "Format on save off",
    },
    Message {
        id: "state.settings.format_on_save_on",
        source: "Format on save on",
    },
    Message {
        id: "state.settings.keep_awake",
        source: "Keep awake: {value}",
    },
    Message {
        id: "state.settings.keys_moved",
        source: "Moved {count} provider keys into secure storage",
    },
    Message {
        id: "state.settings.mode",
        source: "Mode: {value}",
    },
    Message {
        id: "state.settings.model_selected",
        source: "{provider} · {model}",
    },
    Message {
        id: "state.settings.no_plaintext_keys",
        source: "No plaintext provider keys to move",
    },
    Message {
        id: "state.settings.notifications_off",
        source: "Notifications off",
    },
    Message {
        id: "state.settings.notifications_on",
        source: "Notifications on",
    },
    Message {
        id: "state.settings.open_privacy_settings_failed",
        source: "Could not open system privacy settings.",
    },
    Message {
        id: "state.settings.theme_dark",
        source: "Theme: dark",
    },
    Message {
        id: "state.settings.theme_light",
        source: "Theme: light",
    },
    Message {
        id: "state.settings.turn_diffs_off",
        source: "Changed-files summaries are hidden. Turn them back on in Settings > Agent",
    },
    Message {
        id: "state.settings.turn_diffs_on",
        source: "Changed-files summaries are shown under each turn",
    },
    Message {
        id: "state.settings.unavailable",
        source: "Unavailable: {provider} · {note}",
    },
    Message {
        id: "state.settings.unknown_model",
        source: "Unknown model: {provider}/{model}",
    },
    Message {
        id: "state.settings.vim_off",
        source: "Vim mode off",
    },
    Message {
        id: "state.settings.vim_on",
        source: "Vim mode on",
    },
    Message {
        id: "state.settings.workspace_muted",
        source: "Workspace muted",
    },
    Message {
        id: "state.settings.workspace_unmuted",
        source: "Workspace unmuted",
    },
    Message {
        id: "state.status.card.agents_running",
        source: "Agents running",
    },
    Message {
        id: "state.status.card.thinking",
        source: "Thinking",
    },
    Message {
        id: "state.status.card.waiting",
        source: "Waiting for approval",
    },
    Message {
        id: "state.status.card.working",
        source: "Working",
    },
    Message {
        id: "state.status.clipboard_kept",
        source: "Clipboard unavailable; selection kept",
    },
    Message {
        id: "state.status.copied_selection",
        source: "Copied selection",
    },
    Message {
        id: "state.status.copy_failed",
        source: "Copy failed: clipboard unavailable",
    },
    Message {
        id: "state.status.indexing",
        source: "Indexing…",
    },
    Message {
        id: "state.status.not_signed_in",
        source: "{agent} is not signed in. Check the API key, then send your message again.",
    },
    Message {
        id: "state.status.nothing_to_redo",
        source: "Nothing to redo",
    },
    Message {
        id: "state.status.nothing_to_undo",
        source: "Nothing to undo",
    },
    Message {
        id: "state.status.rate_limited",
        source: "{agent} is rate-limited. Wait a little and send your message again.",
    },
    Message {
        id: "state.status.ready",
        source: "Ready",
    },
    Message {
        id: "state.status.response_failed",
        source: "{agent} couldn't finish this response: {detail}.",
    },
    Message {
        id: "state.status.service_busy",
        source: "{agent} couldn't respond because the service is busy. Pick another model, or wait a little and send again.",
    },
    Message {
        id: "state.status.undone",
        source: "Undone",
    },
    Message {
        id: "state.status.usage_limit",
        source: "{agent} hit its usage limit. Check billing, then send your message again.",
    },
    Message {
        id: "state.status.working",
        source: "Working… {label}",
    },
    Message {
        id: "state.tour.off",
        source: "The product tour is turned off in Settings → Experimental.",
    },
    Message {
        id: "state.window.already_open",
        source: "{workspace} is already open in another Lumen window; bringing that window forward.",
    },
    Message {
        id: "state.window.brought_forward",
        source: "Brought the other window forward.",
    },
    Message {
        id: "state.window.focus_failed",
        source: "Could not focus that window: {err}.",
    },
    Message {
        id: "state.window.move_failed",
        source: "Could not move the workspace: {err}.",
    },
    Message {
        id: "state.window.moved",
        source: "Moved {workspace} to a new window (process {pid}).",
    },
    Message {
        id: "state.window.multi_off",
        source: "Multiple windows are turned off in Settings → Experimental.",
    },
    Message {
        id: "state.window.no_free_workspace",
        source: "Every open workspace already has a window; close one or pick another folder first.",
    },
    Message {
        id: "state.window.open_failed",
        source: "Could not open a new window: {err}.",
    },
    Message {
        id: "state.window.opened",
        source: "Opened {workspace} in a new window (process {pid}).",
    },
    Message {
        id: "stats.agent_active_days",
        source: "{n} active days",
    },
    Message {
        id: "stats.agent_best_day",
        source: "Best day: {day}",
    },
    Message {
        id: "stats.agent_cache_share",
        source: "{pct}% tokens served from cache",
    },
    Message {
        id: "stats.agent_external",
        source: "External agents",
    },
    Message {
        id: "stats.agent_no_sources",
        source: "Enable agent sources in Settings → Usage & sessions to collect local usage.",
    },
    Message {
        id: "stats.agent_provider_row",
        source: "{tokens} tokens · {cost} · {events} events",
    },
    Message {
        id: "stats.agent_sessions_indexed",
        source: "{n} sessions indexed",
    },
    Message {
        id: "stats.agent_total",
        source: "{tokens} tokens · {cost} estimated",
    },
    Message {
        id: "stats.agent_unpriced",
        source: "Cost excludes unpriced models: {models}",
    },
    Message {
        id: "stats.by_model",
        source: "By model",
    },
    Message {
        id: "stats.by_session",
        source: "By session",
    },
    Message {
        id: "stats.cost",
        source: "Cost",
    },
    Message {
        id: "stats.cost_peak",
        source: "peak ${value}",
    },
    Message {
        id: "stats.cost_per_day",
        source: "Cost per day",
    },
    Message {
        id: "stats.empty_detail",
        source: "Send a message and the turn's tokens and cost appear here by day, model and session.",
    },
    Message {
        id: "stats.empty_title",
        source: "No usage recorded yet",
    },
    Message {
        id: "stats.error_count",
        source: "{n, plural, one {# error} other {# errors}}",
    },
    Message {
        id: "stats.export_csv",
        source: "Export CSV",
    },
    Message {
        id: "stats.legend.cache_read",
        source: "Cache read",
    },
    Message {
        id: "stats.legend.input",
        source: "Input",
    },
    Message {
        id: "stats.legend.output",
        source: "Output",
    },
    Message {
        id: "stats.model_count",
        source: "{n, plural, one {# model} other {# models}}",
    },
    Message {
        id: "stats.model_none",
        source: "No model usage in this range.",
    },
    Message {
        id: "stats.model_usage",
        source: "in {input} · out {output} · cached {cached} · {turns} turns",
    },
    Message {
        id: "stats.no_turns",
        source: "No turns in range",
    },
    Message {
        id: "stats.range",
        source: "Range: {label}",
    },
    Message {
        id: "stats.range_to",
        source: "{first} to {last}",
    },
    Message {
        id: "stats.session_usage",
        source: "in {input} · out {output} · cached {cached}",
    },
    Message {
        id: "stats.sessions",
        source: "Sessions",
    },
    Message {
        id: "stats.sessions_none",
        source: "No sessions in this range.",
    },
    Message {
        id: "stats.shown_n",
        source: "{n} shown",
    },
    Message {
        id: "stats.tok",
        source: "{value} tok",
    },
    Message {
        id: "stats.tokens",
        source: "Tokens",
    },
    Message {
        id: "stats.tokens_peak",
        source: "peak {value}",
    },
    Message {
        id: "stats.tokens_per_day",
        source: "Tokens per day",
    },
    Message {
        id: "stats.tokens_per_day_detail",
        source: "Input + output + cached tokens per UTC day.",
    },
    Message {
        id: "stats.turns",
        source: "Turns",
    },
    Message {
        id: "stats.turns_summary",
        source: "{turns, plural, one {# turn} other {# turns}} · {tokens} · ${cost}",
    },
    Message {
        id: "stats.untitled",
        source: "Untitled session",
    },
    Message {
        id: "stats.usd_note",
        source: "USD reported by the provider (or its model price table).",
    },
    Message {
        id: "tab.browser",
        source: "Browser",
    },
    Message {
        id: "tab.diff",
        source: "Diff",
    },
    Message {
        id: "tab.diff_of",
        source: "{name} (diff)",
    },
    Message {
        id: "tab.inbox",
        source: "Inbox",
    },
    Message {
        id: "tab.pull_request",
        source: "Pull Request",
    },
    Message {
        id: "tab.settings",
        source: "Settings",
    },
    Message {
        id: "tab.tasks",
        source: "Tasks",
    },
    Message {
        id: "tab.terminal",
        source: "Terminal",
    },
    Message {
        id: "terminal.back_to_chat",
        source: "Back to chat",
    },
    Message {
        id: "terminal.bell_aria",
        source: "Terminal bell",
    },
    Message {
        id: "terminal.broadcast",
        source: "Broadcast",
    },
    Message {
        id: "terminal.broadcast_aria",
        source: "Broadcast input to selected panes",
    },
    Message {
        id: "terminal.chips.label",
        source: "Recently pasted images",
    },
    Message {
        id: "terminal.chips.open",
        source: "Open pasted image {path}",
    },
    Message {
        id: "terminal.close_find",
        source: "Close find",
    },
    Message {
        id: "terminal.close_split",
        source: "Close split",
    },
    Message {
        id: "terminal.close_tab",
        source: "Close terminal tab",
    },
    Message {
        id: "terminal.command_aria",
        source: "Command {label}",
    },
    Message {
        id: "terminal.copy_output",
        source: "Copy terminal output",
    },
    Message {
        id: "terminal.exit_badge",
        source: "exit {n}",
    },
    Message {
        id: "terminal.exited",
        source: "exited",
    },
    Message {
        id: "terminal.find",
        source: "Find",
    },
    Message {
        id: "terminal.find_in_terminal",
        source: "Find in terminal",
    },
    Message {
        id: "terminal.floating_close",
        source: "Close floating terminal",
    },
    Message {
        id: "terminal.floating_drag_aria",
        source: "Move floating terminal",
    },
    Message {
        id: "terminal.floating_maximize",
        source: "Maximize floating terminal",
    },
    Message {
        id: "terminal.floating_minimize",
        source: "Minimize floating terminal",
    },
    Message {
        id: "terminal.floating_minimized",
        source: "Floating terminal minimized",
    },
    Message {
        id: "terminal.floating_opened",
        source: "Floating terminal opened",
    },
    Message {
        id: "terminal.floating_resize",
        source: "Resize floating terminal",
    },
    Message {
        id: "terminal.floating_restore",
        source: "Restore floating terminal",
    },
    Message {
        id: "terminal.floating_split_unavailable",
        source: "Close the floating terminal before splitting it",
    },
    Message {
        id: "terminal.floating_title",
        source: "Floating terminal",
    },
    Message {
        id: "terminal.floating_toggle_aria",
        source: "Toggle floating terminal",
    },
    Message {
        id: "terminal.focus",
        source: "Focus terminal",
    },
    Message {
        id: "terminal.hint.split_full",
        source: "Terminal split · {key}F finds · {key}C copies a selection or sends Ctrl-C · {key}W closes the pane",
    },
    Message {
        id: "terminal.hint.split_short",
        source: "{key}F find · {key}C copy/Ctrl-C · {key}W close",
    },
    Message {
        id: "terminal.hint.terminal_full",
        source: "{key}F finds · {key}C copies a selection or sends Ctrl-C · {key}. sends Ctrl-C · {key}W closes the terminal",
    },
    Message {
        id: "terminal.hint.terminal_short",
        source: "{key}F find · {key}C copy · {key}W close",
    },
    Message {
        id: "terminal.history.empty",
        source: "No matching commands",
    },
    Message {
        id: "terminal.history.filter_aria",
        source: "Filter command history",
    },
    Message {
        id: "terminal.history.filter_placeholder",
        source: "Filter commands",
    },
    Message {
        id: "terminal.history.found",
        source: "{n} found",
    },
    Message {
        id: "terminal.history.title",
        source: "Command history",
    },
    Message {
        id: "terminal.inline_image",
        source: "Picture drawn by the program",
    },
    Message {
        id: "terminal.jump_bottom",
        source: "Jump to bottom",
    },
    Message {
        id: "terminal.match_case",
        source: "Match case",
    },
    Message {
        id: "terminal.more",
        source: "More terminal actions",
    },
    Message {
        id: "terminal.new_tab",
        source: "New terminal tab",
    },
    Message {
        id: "terminal.next_match",
        source: "Next match",
    },
    Message {
        id: "terminal.no_integration",
        source: "No integration",
    },
    Message {
        id: "terminal.not_started",
        source: "Terminal not started. Press Restart or use /terminal.",
    },
    Message {
        id: "terminal.output_aria",
        source: "Terminal output",
    },
    Message {
        id: "terminal.paste.aria",
        source: "Confirm multi-line paste",
    },
    Message {
        id: "terminal.paste.confirm",
        source: "Paste",
    },
    Message {
        id: "terminal.paste.only_breaks",
        source: "The clipboard holds only line breaks.",
    },
    Message {
        id: "terminal.paste.title",
        source: "Paste {n} lines into the terminal?",
    },
    Message {
        id: "terminal.paste.truncated",
        source: "… preview truncated",
    },
    Message {
        id: "terminal.prev_match",
        source: "Previous match",
    },
    Message {
        id: "terminal.process_exited",
        source: "Process {how} · Enter restarts · Esc returns to chat",
    },
    Message {
        id: "terminal.rename_placeholder",
        source: "Terminal title",
    },
    Message {
        id: "terminal.rename_title_aria",
        source: "Rename terminal",
    },
    Message {
        id: "terminal.restart",
        source: "Restart",
    },
    Message {
        id: "terminal.restart_aria",
        source: "Restart terminal",
    },
    Message {
        id: "terminal.rows_below",
        source: "{n} rows below",
    },
    Message {
        id: "terminal.scrollback_aria",
        source: "Terminal scrollback position",
    },
    Message {
        id: "terminal.search.all_tabs",
        source: "All tabs",
    },
    Message {
        id: "terminal.search.all_tabs_aria",
        source: "Search every terminal tab in the pane",
    },
    Message {
        id: "terminal.search_aria",
        source: "Terminal search",
    },
    Message {
        id: "terminal.shell_integration",
        source: "Shell integration",
    },
    Message {
        id: "terminal.split_down",
        source: "Split terminal down",
    },
    Message {
        id: "terminal.split_right",
        source: "Split terminal right",
    },
    Message {
        id: "terminal.tab_aria",
        source: "Terminal tab: {title}",
    },
    Message {
        id: "terminal.title",
        source: "Terminal",
    },
    Message {
        id: "terminal.unavailable",
        source: "Terminal unavailable: {error}",
    },
    Message {
        id: "terminal.use_regex",
        source: "Use regular expression",
    },
    Message {
        id: "time.days_ago",
        source: "{n, plural, one {1 day ago} other {# days ago}}",
    },
    Message {
        id: "time.hours_ago",
        source: "{n, plural, one {1 hour ago} other {# hours ago}}",
    },
    Message {
        id: "time.in_days",
        source: "{n, plural, one {in 1 day} other {in # days}}",
    },
    Message {
        id: "time.in_hours",
        source: "{n, plural, one {in 1 hour} other {in # hours}}",
    },
    Message {
        id: "time.in_minutes",
        source: "{n, plural, one {in 1 minute} other {in # minutes}}",
    },
    Message {
        id: "time.in_moments",
        source: "in a moment",
    },
    Message {
        id: "time.in_months",
        source: "{n, plural, one {in 1 month} other {in # months}}",
    },
    Message {
        id: "time.in_years",
        source: "{n, plural, one {in 1 year} other {in # years}}",
    },
    Message {
        id: "time.just_now",
        source: "just now",
    },
    Message {
        id: "time.minutes_ago",
        source: "{n, plural, one {1 minute ago} other {# minutes ago}}",
    },
    Message {
        id: "time.months_ago",
        source: "{n, plural, one {1 month ago} other {# months ago}}",
    },
    Message {
        id: "time.years_ago",
        source: "{n, plural, one {1 year ago} other {# years ago}}",
    },
    Message {
        id: "time.yesterday_at",
        source: "Yesterday {time}",
    },
    Message {
        id: "toast.approve",
        source: "Approve",
    },
    Message {
        id: "toast.card_aria",
        source: "{kind}: {title}",
    },
    Message {
        id: "toast.dismiss",
        source: "Close toast",
    },
    Message {
        id: "toast.more",
        source: "{n, plural, one {# more in Inbox} other {# more in Inbox}}",
    },
    Message {
        id: "toast.notifications",
        source: "Notifications",
    },
    Message {
        id: "toast.open",
        source: "Open",
    },
    Message {
        id: "todo.completed",
        source: "completed",
    },
    Message {
        id: "todo.header",
        source: "Plan · {done}/{total} done",
    },
    Message {
        id: "todo.in_progress",
        source: "in progress",
    },
    Message {
        id: "todo.list",
        source: "Todo list",
    },
    Message {
        id: "todo.more",
        source: "+{n} more",
    },
    Message {
        id: "todo.pending",
        source: "pending",
    },
    Message {
        id: "todo.row_aria",
        source: "{status}: {text}",
    },
    Message {
        id: "tour.agents.body",
        source: "Start a session in the center pane, fork it, or launch scout, reviewer and worker agents in parallel; each reports back into the transcript and inbox.",
    },
    Message {
        id: "tour.agents.title",
        source: "Agents and parallel runs",
    },
    Message {
        id: "tour.approvals.body",
        source: "Build mode asks before mutating tools run; review the exact diff or command in the approval card, or switch to Auto or Deny in Settings.",
    },
    Message {
        id: "tour.approvals.title",
        source: "Approvals before changes",
    },
    Message {
        id: "tour.back",
        source: "Back",
    },
    Message {
        id: "tour.browser.body",
        source: "Inspect pages in the browser pane, edit files beside the chat, and search or replace across the workspace with Mod+Shift+F.",
    },
    Message {
        id: "tour.browser.title",
        source: "Live browser and editor",
    },
    Message {
        id: "tour.close",
        source: "Close tour",
    },
    Message {
        id: "tour.done",
        source: "Done",
    },
    Message {
        id: "tour.next",
        source: "Next",
    },
    Message {
        id: "tour.open_button",
        source: "Open tour",
    },
    Message {
        id: "tour.show_again",
        source: "Show tour again",
    },
    Message {
        id: "tour.show_again_desc",
        source: "Replay the five-step tour of workspaces, agents, approvals, the terminal and the browser.",
    },
    Message {
        id: "tour.skip",
        source: "Skip tour",
    },
    Message {
        id: "tour.step",
        source: "{current} of {total}",
    },
    Message {
        id: "tour.subtitle",
        source: "Five places to start in Lumen.",
    },
    Message {
        id: "tour.terminal.body",
        source: "The dock hosts a real PTY with tabs, splits, search and saved quick commands; Mod+J jumps back to sessions from anywhere.",
    },
    Message {
        id: "tour.terminal.title",
        source: "Terminal and quick commands",
    },
    Message {
        id: "tour.title",
        source: "Take the tour",
    },
    Message {
        id: "tour.workspaces.body",
        source: "Each worktree opens as a workspace with its own sessions, files, branch and status. Switch with the Jump palette, Mod+J.",
    },
    Message {
        id: "tour.workspaces.title",
        source: "Workspaces and worktrees",
    },
    Message {
        id: "viewer.mermaid.diagram",
        source: "Rendered Mermaid diagram",
    },
    Message {
        id: "viewer.mermaid.label",
        source: "Mermaid",
    },
];

/// Every message, base and parts, sorted by id.
pub fn catalog() -> &'static [Message] {
    &super::parts::merged().messages
}

/// Look up one message by its stable id.
pub fn lookup(id: &str) -> Option<&'static Message> {
    let all = catalog();
    all.binary_search_by(|message| message.id.cmp(id))
        .ok()
        .and_then(|index| all.get(index))
}
