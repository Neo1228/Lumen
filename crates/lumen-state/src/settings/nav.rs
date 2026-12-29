//! Settings navigation: the panes, the search catalogue with its anchors, the focused text field
//! and the keys that edit it. The view reads [`SettingsUi`] through `State::app.settings_ui` and sends
//! every change back through the `State::settings_*` methods.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use lumen_core::textfield::{Lines, TextField};
use lumen_input::{Chord, ChordKey, KeyInput};

use super::themes::ThemesUi;
use super::{DoctorState, GitFacts, McpUi, MobileUi, Prefs, PrivacyUi};
use crate::State;
use crate::composer_field::field::edit_field_key;
use crate::remote_hosts::RemoteHostsUi;
use crate::status::StatusMessage;
use crate::types::CenterTab;

/// How long the row a search result opened stays highlighted.
const HIGHLIGHT: Duration = Duration::from_secs(3);
/// How long a destructive button stays armed for its confirming second press.
const CONFIRM_WINDOW: Duration = Duration::from_secs(6);
/// Longest text a settings field accepts.
const FIELD_MAX_CHARS: usize = 400;
/// Search results shown at once.
pub const SEARCH_RESULT_LIMIT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsPane {
    General,
    Appearance,
    Notifications,
    Shortcuts,
    Privacy,
    Sharing,
    Usage,
    Agent,
    Voice,
    Orchestration,
    Accounts,
    Bots,
    Projects,
    Repository,
    Git,
    Editor,
    Terminal,
    Integrations,
    Mcp,
    Plugins,
    Browser,
    Remote,
    Mobile,
    Advanced,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsGroup {
    App,
    Agents,
    Workspace,
    EditorTerminal,
    Connections,
    Advanced,
}

impl SettingsGroup {
    pub const ALL: [Self; 6] = [
        Self::App,
        Self::Agents,
        Self::Workspace,
        Self::EditorTerminal,
        Self::Connections,
        Self::Advanced,
    ];

    /// The group's heading.
    pub const fn title(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Agents => "Agents & models",
            Self::Workspace => "Workspace",
            Self::EditorTerminal => "Editor & terminal",
            Self::Connections => "Connections",
            Self::Advanced => "Advanced",
        }
    }
}

/// Names of panes that merged into another: the pane that holds their settings now, and the row
/// each one starts at there. Old deep links, commands and saved scripts keep working.
pub const SETTINGS_ALIASES: &[(&str, &str, SettingsPane, &str)] = &[
    (
        "tasks",
        "Task sources",
        SettingsPane::Integrations,
        "tasks-source",
    ),
    (
        "account",
        "Account & sharing",
        SettingsPane::Sharing,
        "share-publish",
    ),
    (
        "skills",
        "Share Skills",
        SettingsPane::Sharing,
        "share-allow",
    ),
    (
        "artifacts",
        "Artifacts",
        SettingsPane::Sharing,
        "artifacts-open",
    ),
    (
        "automations",
        "Automations",
        SettingsPane::Agent,
        "automations",
    ),
    (
        "computer-use",
        "Computer Use",
        SettingsPane::Browser,
        "computer-use",
    ),
    (
        "quick-commands",
        "Quick commands",
        SettingsPane::Terminal,
        "quick-list",
    ),
    (
        "experimental",
        "Experimental",
        SettingsPane::Advanced,
        "flag-pet",
    ),
];

impl SettingsPane {
    /// Every pane in sidebar order.
    pub const ALL: [Self; 25] = [
        Self::General,
        Self::Appearance,
        Self::Notifications,
        Self::Shortcuts,
        Self::Privacy,
        Self::Sharing,
        Self::Usage,
        Self::Agent,
        Self::Voice,
        Self::Orchestration,
        Self::Accounts,
        Self::Bots,
        Self::Projects,
        Self::Repository,
        Self::Git,
        Self::Editor,
        Self::Terminal,
        Self::Integrations,
        Self::Mcp,
        Self::Plugins,
        Self::Browser,
        Self::Remote,
        Self::Mobile,
        Self::Advanced,
        Self::About,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Notifications => "Notifications",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::Privacy => "Privacy & security",
            Self::Sharing => "Sharing",
            Self::Usage => "Usage & history",
            Self::Agent => "Agents",
            Self::Voice => "Voice & dictation",
            Self::Orchestration => "Orchestration",
            Self::Accounts => "AI Accounts",
            Self::Bots => "Bots",
            Self::Projects => "Workspaces",
            Self::Repository => "Repository",
            Self::Git => "Git & source control",
            Self::Editor => "Editor",
            Self::Terminal => "Terminal",
            Self::Integrations => "Integrations",
            Self::Mcp => "MCP servers",
            Self::Plugins => "Plugins",
            Self::Browser => "Browser & computer use",
            Self::Remote => "SSH hosts",
            Self::Mobile => "Mobile",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }

    /// The line under the pane title (`None` for General, which opens straight on its groups).
    pub const fn description(self) -> Option<&'static str> {
        Some(match self {
            Self::General => return None,
            Self::Appearance => "settings_a.appearance.pane_desc",
            Self::Notifications => "Native desktop notifications for agent and terminal events.",
            Self::Shortcuts => "",
            Self::Privacy => "Stored secrets, diagnostics and crash reports.",
            Self::Sharing => "Shared links, sharing targets, skills and artifacts.",
            Self::Usage => "Token usage, rate limits and session history from your coding agents.",
            Self::Agent => "ui_polish.pane.agent_desc",
            Self::Voice => "ui_polish.pane.voice_desc",
            Self::Orchestration => "ui_polish.pane.orchestration_desc",
            Self::Accounts => "settings_a.accounts.pane_desc",
            Self::Bots => "Your AI teammate with a name, memory and automations.",
            Self::Projects => "Workspaces cleanup, projects and input behavior.",
            Self::Repository => "Base branch, setup script and file copies for this repository.",
            Self::Git => "Branch naming, base refs, and what Git shows in a chat.",
            Self::Editor => "Font, wrapping, keybindings and formatting for files and diffs.",
            Self::Terminal => "Shells, renderer, sessions, quick commands, and terminal behavior.",
            Self::Integrations => "Connect GitHub, GitLab, Linear, and source-hosting services.",
            Self::Mcp => "Servers your agents can use. Changes apply to new sessions.",
            Self::Plugins => "Install and manage plugins.",
            Self::Browser => "Home page, link routing, session cookies, and computer use.",
            Self::Remote => "Run on another Mac or Linux machine, or over SSH.",
            Self::Mobile => "Control terminals and agents from your phone.",
            Self::Advanced => {
                "Diagnostics, the data folder, experimental features and low-level options."
            }
            Self::About => "Version, build and licences.",
        })
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Notifications => "notifications",
            Self::Shortcuts => "shortcuts",
            Self::Privacy => "privacy",
            Self::Sharing => "sharing",
            Self::Usage => "usage",
            Self::Agent => "agent",
            Self::Voice => "voice",
            Self::Orchestration => "orchestration",
            Self::Accounts => "accounts",
            Self::Bots => "bots",
            Self::Projects => "projects",
            Self::Repository => "repository",
            Self::Git => "git",
            Self::Editor => "editor",
            Self::Terminal => "terminal",
            Self::Integrations => "integrations",
            Self::Mcp => "mcp",
            Self::Plugins => "plugins",
            Self::Browser => "browser",
            Self::Remote => "remote",
            Self::Mobile => "mobile",
            Self::Advanced => "advanced",
            Self::About => "about",
        }
    }

    /// The command palette's id for opening this pane.
    pub(crate) const fn command_id(self) -> &'static str {
        match self {
            Self::General => "settings.pane.general",
            Self::Appearance => "settings.pane.appearance",
            Self::Notifications => "settings.pane.notifications",
            Self::Shortcuts => "settings.pane.shortcuts",
            Self::Privacy => "settings.pane.privacy",
            Self::Sharing => "settings.pane.sharing",
            Self::Usage => "settings.pane.usage",
            Self::Agent => "settings.pane.agent",
            Self::Voice => "settings.pane.voice",
            Self::Orchestration => "settings.pane.orchestration",
            Self::Accounts => "settings.pane.accounts",
            Self::Bots => "settings.pane.bots",
            Self::Projects => "settings.pane.projects",
            Self::Repository => "settings.pane.repository",
            Self::Git => "settings.pane.git",
            Self::Editor => "settings.pane.editor",
            Self::Terminal => "settings.pane.terminal",
            Self::Integrations => "settings.pane.integrations",
            Self::Mcp => "settings.pane.mcp",
            Self::Plugins => "settings.pane.plugins",
            Self::Browser => "settings.pane.browser",
            Self::Remote => "settings.pane.remote",
            Self::Mobile => "settings.pane.mobile",
            Self::Advanced => "settings.pane.advanced",
            Self::About => "settings.pane.about",
        }
    }

    /// The pane named `text` (its slug or title, or those of a pane merged into it; any case).
    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_link(text).map(|(pane, _)| pane)
    }

    /// Like [`Self::parse`], with the row to scroll to when `text` names a merged pane.
    pub fn parse_link(text: &str) -> Option<(Self, Option<&'static str>)> {
        let text = text.trim();
        let current = Self::ALL.into_iter().find(|pane| {
            pane.slug().eq_ignore_ascii_case(text) || pane.title().eq_ignore_ascii_case(text)
        });
        if let Some(pane) = current {
            return Some((pane, None));
        }
        SETTINGS_ALIASES
            .iter()
            .find(|(slug, title, _, _)| {
                slug.eq_ignore_ascii_case(text) || title.eq_ignore_ascii_case(text)
            })
            .map(|&(_, _, pane, anchor)| (pane, Some(anchor)))
    }

    pub const fn group(self) -> SettingsGroup {
        match self {
            Self::General
            | Self::Appearance
            | Self::Notifications
            | Self::Shortcuts
            | Self::Privacy
            | Self::Sharing
            | Self::Usage => SettingsGroup::App,
            Self::Agent | Self::Voice | Self::Orchestration | Self::Accounts | Self::Bots => {
                SettingsGroup::Agents
            }
            Self::Projects | Self::Repository | Self::Git => SettingsGroup::Workspace,
            Self::Editor | Self::Terminal => SettingsGroup::EditorTerminal,
            Self::Integrations
            | Self::Mcp
            | Self::Plugins
            | Self::Browser
            | Self::Remote
            | Self::Mobile => SettingsGroup::Connections,
            Self::Advanced | Self::About => SettingsGroup::Advanced,
        }
    }
}

/// One searchable setting: the pane it lives on and the row anchor the view gives that row.
#[derive(Clone, Copy, Debug)]
pub struct SettingsEntry {
    pub pane: SettingsPane,
    pub anchor: &'static str,
    pub title: &'static str,
    pub keywords: &'static str,
}

pub(in crate::settings) const fn entry(
    pane: SettingsPane,
    anchor: &'static str,
    title: &'static str,
    keywords: &'static str,
) -> SettingsEntry {
    SettingsEntry {
        pane,
        anchor,
        title,
        keywords,
    }
}

use SettingsPane as P;

/// Every setting the search finds: the frozen base list, then each owner's entries
/// (`settings/search_parts/<owner>.rs`). A view test renders each pane and checks that each
/// entry's anchor exists there, so this list cannot drift from the rows.
pub static SETTINGS_ENTRIES: LazyLock<Vec<SettingsEntry>> = LazyLock::new(|| {
    let mut all = BASE_SETTINGS_ENTRIES.to_vec();
    all.extend(super::search_parts::entries());
    all
});

/// The frozen base entries. Do not add rows here: add them to `settings/search_parts/<owner>.rs`.
const BASE_SETTINGS_ENTRIES: &[SettingsEntry] = &[
    entry(
        P::Appearance,
        "language",
        "Language",
        "locale korean english 한국어 i18n",
    ),
    entry(
        P::Agent,
        "keepawake",
        "Keep computer awake",
        "sleep caffeinate power lid",
    ),
    entry(
        P::Appearance,
        "menu-bar",
        "Menu bar",
        "application menu file edit view go window help bar",
    ),
    entry(
        P::General,
        "workdir",
        "Working directory",
        "cwd folder path workspace",
    ),
    entry(
        P::General,
        "tab-order",
        "Tab order",
        "tabs cycle most recent position ctrl tab switch",
    ),
    entry(
        P::Editor,
        "open-files-side-panel",
        "Open files in side panel",
        "files tabs centre center inspector viewer markdown diff preview editor",
    ),
    entry(
        P::General,
        "auto-save",
        "Auto save",
        "save edits pause automatically editor write",
    ),
    entry(
        P::General,
        "editor-link",
        "Editor and diffs",
        "editor settings font wrap keybindings format",
    ),
    entry(
        P::General,
        "settings-export",
        "Export settings",
        "backup profile file move computer",
    ),
    entry(
        P::General,
        "settings-import",
        "Import settings",
        "restore backup profile file move computer",
    ),
    entry(
        P::General,
        "confirm-close-running",
        "Closing a running chat or terminal",
        "confirm ask close stop running agent command tab",
    ),
    entry(
        P::General,
        "confirm-delete-workspace",
        "Deleting a workspace",
        "confirm ask remove delete workspace",
    ),
    entry(
        P::General,
        "confirm-delete-automation",
        "Deleting an automation",
        "confirm ask remove delete automation",
    ),
    entry(
        P::Appearance,
        "theme",
        "Theme",
        "dark light color colour mode custom themes json palette picker",
    ),
    entry(
        P::Appearance,
        "reduce-motion",
        "Reduce motion",
        "animation blink caret pet motion accessibility",
    ),
    entry(
        P::Appearance,
        "window-translucency",
        "Window translucency",
        "blur vibrancy transparent glass opacity background macos",
    ),
    entry(
        P::Appearance,
        "ui-zoom",
        "UI zoom",
        "scale magnify size percentage",
    ),
    entry(
        P::Appearance,
        "sidebar",
        "Sidebar",
        "rail sessions show hide left",
    ),
    entry(
        P::Appearance,
        "inspector",
        "Inspector",
        "files panel right show hide",
    ),
    entry(
        P::Appearance,
        "inspector-wide",
        "Wide inspector",
        "files panel width",
    ),
    entry(P::Agent, "model", "Model", "provider llm default"),
    entry(
        P::Agent,
        "effort",
        "Reasoning effort",
        "thinking low medium high",
    ),
    entry(P::Agent, "mode", "Mode", "plan build full harness"),
    entry(
        P::Agent,
        "approval",
        "Approval policy",
        "tools ask auto deny permissions",
    ),
    entry(
        P::Voice,
        "dictation-status",
        "Dictation",
        "voice microphone speech record transcribe whisper",
    ),
    entry(
        P::Voice,
        "dictation-engine",
        "Dictation engine",
        "auto local whisper endpoint",
    ),
    entry(
        P::Voice,
        "dictation-language",
        "Dictation language",
        "spoken korean english japanese",
    ),
    entry(
        P::Voice,
        "dictation-silence",
        "Stop after silence",
        "vad voice activity auto stop pause quiet",
    ),
    entry(
        P::Voice,
        "dictation-endpoint",
        "Transcription endpoint",
        "openai audio transcriptions url server",
    ),
    entry(
        P::Voice,
        "dictation-model",
        "Transcription model",
        "whisper-1 gpt-transcribe audio",
    ),
    entry(
        P::Voice,
        "dictation-whisper-model",
        "Whisper model",
        "local ggml model path",
    ),
    entry(
        P::Voice,
        "dictation-privacy",
        "Dictation privacy",
        "audio upload local privacy microphone",
    ),
    entry(
        P::Mcp,
        "mcp-servers",
        "MCP servers",
        "model context protocol tools list",
    ),
    entry(
        P::Mcp,
        "mcp-add",
        "Add MCP server",
        "new create command url stdio http",
    ),
    entry(
        P::Mcp,
        "mcp-workspace",
        "Workspace MCP servers",
        "trust untrust repository mcp.json",
    ),
    entry(
        P::Plugins,
        "plugins",
        "Plugins",
        "extensions trust enable disable",
    ),
    entry(
        P::Agent,
        "automations",
        "Automations",
        "schedule cron run history",
    ),
    entry(P::Editor, "vim", "Editor keybindings", "vim motions modal"),
    entry(
        P::Editor,
        "font-size",
        "Editor font size",
        "text size pixels typography",
    ),
    entry(
        P::Editor,
        "word-wrap",
        "Word wrap",
        "wrap lines horizontal scroll",
    ),
    entry(
        P::Editor,
        "format-on-save",
        "Format on save",
        "formatter rustfmt prettier save",
    ),
    entry(
        P::Editor,
        "remote-schemas",
        "Download JSON and YAML schemas",
        "schema json yaml language server network",
    ),
    entry(
        P::Editor,
        "indent",
        "Default indentation",
        "tab size spaces width",
    ),
    entry(P::Terminal, "shell", "Shell", "zsh bash fish program login"),
    entry(
        P::Terminal,
        "terminal-font",
        "Terminal font size",
        "text size pixels typography",
    ),
    entry(
        P::Terminal,
        "terminal-line-height",
        "Terminal line height",
        "row height spacing leading pixels",
    ),
    entry(
        P::Terminal,
        "terminal-font-family",
        "Terminal font family",
        "monospace menlo sf mono jetbrains fira code consolas font",
    ),
    entry(
        P::Terminal,
        "terminal-bell",
        "Terminal bell notifications",
        "bell alert notify flash ring",
    ),
    entry(
        P::Terminal,
        "terminal",
        "Terminal session",
        "open restart pty",
    ),
    entry(
        P::Terminal,
        "scrollback",
        "Scrollback",
        "history lines buffer",
    ),
    entry(
        P::Terminal,
        "terminal-palette",
        "Terminal palette",
        "color scheme palette theme colours ansi background",
    ),
    entry(
        P::Terminal,
        "terminal-themes",
        "Terminal theme library",
        "scheme swatch colours dracula nord solarized gruvbox theme preview",
    ),
    entry(
        P::Terminal,
        "terminal-import",
        "Import colour scheme",
        "itermcolors alacritty ghostty kitty theme colours colour scheme",
    ),
    entry(
        P::Repository,
        "git-repository",
        "Repository",
        "branch remote origin root",
    ),
    entry(
        P::Repository,
        "git-identity",
        "Git identity",
        "user name email author",
    ),
    entry(
        P::Repository,
        "git-worktrees",
        "Worktrees",
        "linked worktree list",
    ),
    entry(
        P::Projects,
        "projects",
        "Projects",
        "multi repo workspace group",
    ),
    entry(
        P::Repository,
        "hooks",
        "Workspace hooks",
        "hooks.json trust events scripts",
    ),
    entry(
        P::Repository,
        "repo-default-base",
        "Default base branch",
        "repo.json base branch worktree start",
    ),
    entry(
        P::Repository,
        "repo-setup-script",
        "Setup script",
        "repo.json setup script timeout worktree",
    ),
    entry(
        P::Repository,
        "repo-setup-timeout",
        "Setup timeout",
        "repo.json timeout seconds setup",
    ),
    entry(
        P::Repository,
        "repo-include-globs",
        "Include globs",
        "repo.json include globs copy files",
    ),
    entry(
        P::Repository,
        "repo-settings-save",
        "Repository settings file",
        "repo.json save repository",
    ),
    entry(
        P::Repository,
        "repo-file-trust",
        "Repository settings trust",
        "repo.json trust setup script",
    ),
    entry(
        P::Repository,
        "repo-mcp",
        "Workspace MCP trust",
        "mcp.json trust",
    ),
    entry(
        P::Repository,
        "repo-notifications",
        "Mute this workspace",
        "notifications mute silent",
    ),
    entry(
        P::Repository,
        "worktreeinclude",
        "Worktree include file",
        "worktreeinclude copy ignored",
    ),
    entry(
        P::Repository,
        "checkpoint",
        "Status note",
        "status comment note todo checkpoint",
    ),
    entry(
        P::Notifications,
        "notifications",
        "Desktop notifications",
        "alerts banner",
    ),
    entry(
        P::Notifications,
        "notify-sound",
        "Notification sounds",
        "sound audio alert chime",
    ),
    entry(
        P::Notifications,
        "notify-agent",
        "Agent complete",
        "worker reviewer scout notify",
    ),
    entry(
        P::Notifications,
        "notify-turn",
        "Turn complete",
        "reply finished answer done notify",
    ),
    entry(
        P::Notifications,
        "notify-error",
        "Errors",
        "failed failure tool notify",
    ),
    entry(
        P::Notifications,
        "notify-job",
        "Background jobs",
        "task command finished notify",
    ),
    entry(
        P::Notifications,
        "notify-agent-sound",
        "Agent task sound",
        "sound audio chime subagent",
    ),
    entry(
        P::Notifications,
        "notify-test",
        "Send a test notification",
        "test delivery try",
    ),
    entry(
        P::Notifications,
        "notify-muted",
        "Muted workspaces",
        "mute unmute silent",
    ),
    entry(
        P::Notifications,
        "notify-approval",
        "Approval needed",
        "tool permission answer wait notify",
    ),
    entry(
        P::Notifications,
        "notify-bell",
        "Terminal bell",
        "bell character terminal notify",
    ),
    entry(
        P::Notifications,
        "notify-dnd",
        "Do not disturb",
        "silence mute banner sound",
    ),
    entry(
        P::Notifications,
        "notify-quiet",
        "Quiet hours",
        "schedule silence hours night",
    ),
    entry(
        P::Notifications,
        "notify-permission",
        "Notifications",
        "permission allow banner backend",
    ),
    entry(
        P::Shortcuts,
        "shortcuts",
        "Keyboard shortcuts",
        "keys keybindings chords hotkeys",
    ),
    entry(
        P::Mobile,
        "companion",
        "Mobile companion",
        "phone pwa server start stop",
    ),
    entry(
        P::Mobile,
        "devices",
        "Paired devices",
        "revoke phone remove",
    ),
    entry(
        P::Mobile,
        "tailscale",
        "Tailscale",
        "magicdns serve certificate https tailnet phone ca",
    ),
    entry(
        P::Mobile,
        "local-discovery",
        "Local discovery",
        "mdns bonjour avahi dns-sd _lumen._tcp find",
    ),
    entry(
        P::Privacy,
        "telemetry",
        "Telemetry",
        "analytics tracking crash reports",
    ),
    entry(
        P::Privacy,
        "network",
        "Provider endpoints",
        "network requests provider api endpoint leaves machine",
    ),
    entry(
        P::Privacy,
        "secrets",
        "API key storage",
        "secrets keys keychain provider json dotenv",
    ),
    entry(
        P::Privacy,
        "permissions",
        "Permissions",
        "notifications microphone system permission",
    ),
    entry(
        P::Privacy,
        "data-dir",
        "Data directory",
        "storage folder location size",
    ),
    entry(
        P::Privacy,
        "remove-data",
        "Remove Lumen data",
        "uninstall delete everything hooks keychain",
    ),
    entry(
        P::Privacy,
        "clear-history",
        "Clear session history",
        "delete sessions chats",
    ),
    entry(
        P::Privacy,
        "clear-inbox",
        "Clear notifications",
        "inbox delete",
    ),
    entry(
        P::Privacy,
        "clear-recents",
        "Clear recent files",
        "recent workspaces forget",
    ),
    entry(
        P::Privacy,
        "forget-trust",
        "Forget workspace trust",
        "hooks mcp revoke grants",
    ),
    entry(
        P::Advanced,
        "diagnostics",
        "Diagnostics",
        "cargo check problems errors",
    ),
    entry(
        P::Advanced,
        "doctor",
        "Environment doctor",
        "git gh rust-analyzer lldb-dap shell ssh tools",
    ),
    entry(P::About, "version", "Version", "build release lumen"),
    entry(
        P::Repository,
        "git-fetch",
        "Background fetch",
        "auto fetch interval minutes remote refresh",
    ),
    entry(
        P::Git,
        "git-branch-prefix",
        "Branch prefix",
        "worktree new branch naming wt feature",
    ),
    entry(
        P::Git,
        "git-commit-style",
        "Conventional commits",
        "commit message generator feat fix subject style",
    ),
    entry(
        P::Git,
        "git-commit-hint",
        "Commit message instructions",
        "commit message generator prompt extra rules",
    ),
    entry(
        P::Repository,
        "git-default-base",
        "Default base branch",
        "worktree start point main master origin branch",
    ),
    entry(
        P::Remote,
        "remote-hosts",
        "Saved hosts",
        "ssh server lumen remote list connect",
    ),
    entry(
        P::Remote,
        "remote-add",
        "Add host",
        "ssh server address port label new",
    ),
    entry(
        P::Integrations,
        "tasks-source",
        "Default task source",
        "github gitlab linear jira issues provider",
    ),
    entry(
        P::Integrations,
        "tasks-kind",
        "Default task type",
        "issues pull requests prs filter",
    ),
    entry(
        P::Integrations,
        "tasks-state",
        "Default task state",
        "open closed all filter",
    ),
    entry(
        P::Integrations,
        "merge-method",
        "Merge method",
        "squash rebase merge commit pull request default",
    ),
    entry(
        P::Integrations,
        "integrations-github",
        "GitHub",
        "integration connect token gh cli device flow review provider enterprise",
    ),
    entry(
        P::Integrations,
        "integrations-gitlab",
        "GitLab",
        "integration connect token glab self-managed review provider merge request",
    ),
    entry(
        P::Integrations,
        "integrations-bitbucket",
        "Bitbucket",
        "integration connect app password api token workspace review provider",
    ),
    entry(
        P::Integrations,
        "integrations-azure-devops",
        "Azure DevOps",
        "integration connect pat organization project review provider",
    ),
    entry(
        P::Integrations,
        "integrations-gitea",
        "Gitea",
        "integration connect forgejo token server url review provider",
    ),
    entry(
        P::Integrations,
        "integrations-linear",
        "Linear",
        "integration connect api key oauth workspace task provider",
    ),
    entry(
        P::Integrations,
        "integrations-jira",
        "Jira",
        "integration connect atlassian site email api token task provider",
    ),
    entry(
        P::Terminal,
        "quick-list",
        "Saved commands",
        "snippets terminal run shell paste enter",
    ),
    entry(
        P::Terminal,
        "quick-add",
        "Add quick command",
        "new snippet label save terminal",
    ),
    entry(
        P::Browser,
        "search-engine",
        "Search engine",
        "google duckduckgo bing brave address bar query",
    ),
    entry(
        P::Browser,
        "browser-home",
        "Home page",
        "start url launch first page",
    ),
    entry(
        P::Browser,
        "browser-clear",
        "Clear browsing data",
        "history cookies cache privacy",
    ),
    entry(
        P::Bots,
        "bots-enabled",
        "Enable bots",
        "teammate chat connectors telegram slack discord on off",
    ),
    entry(
        P::Bots,
        "bots-new",
        "New bot",
        "create template blank teammate",
    ),
    entry(
        P::Bots,
        "bots-cleanup",
        "Delete finished bot workspaces",
        "automatic cleanup idle worktrees",
    ),
    entry(
        P::Sharing,
        "artifact-preview",
        "Preview size",
        "bytes kilobytes limit read file",
    ),
    entry(
        P::Sharing,
        "artifact-limit",
        "Artifacts listed",
        "count limit most recent edited files",
    ),
    entry(
        P::Sharing,
        "artifacts-open",
        "Open artifacts",
        "page list edited files preview",
    ),
    entry(
        P::Sharing,
        "skills-list",
        "Skills and commands",
        "enable disable slash prompt custom",
    ),
    entry(
        P::Sharing,
        "skills-open",
        "Open skills",
        "page catalogue new create refresh",
    ),
    entry(
        P::Orchestration,
        "orchestration-parallel",
        "Parallel tasks",
        "concurrency workers agents limit",
    ),
    entry(
        P::Sharing,
        "share-publish",
        "Allow publishing public artifact links",
        "artifacts sharing links publish public team",
    ),
    entry(
        P::Sharing,
        "share-destination",
        "Share destination",
        "export file companion link gist github s3 bucket upload",
    ),
    entry(
        P::Sharing,
        "share-links",
        "Shared links",
        "published links revoke copy manage sessions skills artifacts",
    ),
    entry(
        P::Sharing,
        "skills-import",
        "Import skills from link",
        "install bundle url git trust preview provenance",
    ),
    entry(
        P::Usage,
        "usage-source-claude",
        "Usage and session history sources",
        "stats usage claude codex opencode gemini copilot cursor tokens cost rate limits history search session import resume privacy",
    ),
];

/// Which part of an entry a query matched, best tier first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingsMatch {
    Title,
    Section,
    Description,
    Keyword,
}

/// A matching catalogue entry with its rank.
#[derive(Clone, Copy, Debug)]
pub struct SettingsHit {
    pub entry: &'static SettingsEntry,
    /// The best tier any query word matched in.
    pub matched: SettingsMatch,
}

/// Edit distance between `a` and `b`, or `None` once it exceeds `max` (bounded, so a long word
/// costs at most `max + 1` cells per row).
fn bounded_distance(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        let mut best = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let v = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
            best = best.min(v);
            cur.push(v);
        }
        if best > max {
            return None;
        }
        prev = cur;
    }
    prev.last().copied().filter(|d| *d <= max)
}

/// Typos tolerated for a query word: none below four letters, one up to six, two beyond.
const fn typo_budget(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// Rank of `term` against one lowercase `text` (lower is better): exact word 0, text prefix 1,
/// word prefix 2, substring 4, typo 6, relative to the tier base.
fn rank_in(text: &str, term: &str) -> Option<u32> {
    if text.starts_with(term) {
        return Some(if text == term { 0 } else { 1 });
    }
    if words(text).any(|word| word == term) {
        return Some(0);
    }
    if words(text).any(|word| word.starts_with(term)) {
        return Some(2);
    }
    if text.contains(term) {
        return Some(4);
    }
    let budget = typo_budget(term.chars().count());
    if budget > 0
        && words(text).any(|word| {
            let head: String = word.chars().take(term.chars().count()).collect();
            bounded_distance(term, word, budget).is_some()
                || (word.chars().count() > term.chars().count()
                    && bounded_distance(term, &head, budget).is_some())
        })
    {
        return Some(6);
    }
    None
}

/// Whether the pane draws the row of `anchor`: sound rows need a sound player, the unread badge
/// does not exist on Windows, and the permission row needs a system page to open.
fn row_shown(anchor: &str, sound_ok: bool, os: crate::DesktopOs) -> bool {
    match anchor {
        "notify-sound" | "notify-agent-sound" | "notify-custom-file" => sound_ok,
        "notify-dock-unread" => os != crate::DesktopOs::Windows,
        "permissions" => crate::settings_page(os, "notifications").is_some(),
        _ => true,
    }
}

/// Whether this machine shows the settings row of `anchor`.
#[must_use]
pub fn settings_row_shown(anchor: &str) -> bool {
    row_shown(
        anchor,
        crate::notify::sound_supported(),
        crate::DesktopOs::current(),
    )
}

#[cfg(test)]
mod row_tests {
    use super::row_shown;
    use crate::{DesktopOs, settings_page};

    #[test]
    fn hidden_rows_are_decided_per_system() {
        assert!(!row_shown("notify-sound", false, DesktopOs::Linux));
        assert!(!row_shown("notify-dock-unread", true, DesktopOs::Windows));
        for os in [DesktopOs::Mac, DesktopOs::Linux, DesktopOs::Windows] {
            assert_eq!(
                row_shown("permissions", true, os),
                settings_page(os, "notifications").is_some()
            );
        }
    }
}

/// Entries matching every word of `query`, best first. Tiers: title, then section (the pane
/// name), then the pane description, then keywords; inside a tier an exact word beats a prefix,
/// a prefix beats a substring, and a small typo ranks last. Hits are grouped by pane, the pane
/// holding the best hit first.
pub fn search_settings(query: &str, shortcuts_available: bool) -> Vec<SettingsHit> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u32, usize, SettingsMatch, &'static SettingsEntry)> = Vec::new();
    let sound_ok = crate::notify::sound_supported();
    for (index, entry) in SETTINGS_ENTRIES.iter().enumerate() {
        if entry.pane == SettingsPane::Shortcuts && !shortcuts_available {
            continue;
        }
        // A result must lead to a row that this machine shows.
        if !row_shown(entry.anchor, sound_ok, crate::DesktopOs::current()) {
            continue;
        }
        let title = entry.title.to_lowercase();
        let section = entry.pane.title().to_lowercase();
        let description = entry.pane.description().unwrap_or("").to_lowercase();
        let keywords = entry.keywords.to_lowercase();
        let mut score = 0;
        let mut best = SettingsMatch::Keyword;
        let mut all = true;
        for term in &terms {
            let hit = rank_in(&title, term)
                .map(|r| (r, SettingsMatch::Title))
                .or_else(|| rank_in(&section, term).map(|r| (10 + r, SettingsMatch::Section)))
                .or_else(|| {
                    (term.chars().count() >= 3)
                        .then(|| rank_in(&description, term))
                        .flatten()
                        .map(|r| (20 + r, SettingsMatch::Description))
                })
                .or_else(|| rank_in(&keywords, term).map(|r| (30 + r, SettingsMatch::Keyword)));
            let Some((rank, tier)) = hit else {
                all = false;
                break;
            };
            score += rank;
            best = best.min(tier);
        }
        if all {
            scored.push((score, index, best, entry));
        }
    }
    let panes = SettingsPane::ALL;
    let rank_of = |pane: SettingsPane| panes.iter().position(|p| *p == pane).unwrap_or(0);
    let mut group_best: Vec<(SettingsPane, u32)> = Vec::new();
    for (score, _, _, entry) in &scored {
        match group_best.iter_mut().find(|(pane, _)| *pane == entry.pane) {
            Some((_, best)) => *best = (*best).min(*score),
            None => group_best.push((entry.pane, *score)),
        }
    }
    let group_key = |pane: SettingsPane| {
        let best = group_best
            .iter()
            .find(|(p, _)| *p == pane)
            .map_or(u32::MAX, |(_, b)| *b);
        (best, rank_of(pane))
    };
    scored.sort_by_key(|&(score, index, _, entry)| (group_key(entry.pane), score, index));
    scored
        .into_iter()
        .map(|(_, _, matched, entry)| SettingsHit { entry, matched })
        .collect()
}

/// A text field of the Settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsField {
    Search,
    McpName,
    McpTarget,
    McpArgs,
    McpExtra,
    McpCatalogSearch,
    TerminalShell,
    TerminalScrollback,
    ColorSchemePath,
    ProfileImportPath,
    AccountName,
    AccountSearch,
    AccountBaseUrl,
    AccountKeys,
    AccountModel,
    AccountModels,
    RepoBase,
    RepoPrefix,
    RepoScript,
    RepoTimeout,
    RepoGlobs,
    RepoRun,
    RepoEnv,
    QuickLabel,
    QuickCommand,
    BrowserHome,
    BrowserUserAgent,
    BrowserCookieFile,
    NotifyCustomFile,
    HttpProxyUrl,
    HttpProxyBypass,
    GitBranchPrefix,
    GitCommitHint,
    GitCommitPrompt,
    ShortcutSearch,
    DictationEndpoint,
    DictationModel,
    DictationWhisperModel,
    VoiceVocabulary,
    GitDefaultBase,
    RemoteLabel,
    RemoteHost,
    RemotePort,
    RemoteIdentity,
    RemoteJump,
    WorkspaceDir,
    WorktreeRoot,
    OpenInLabel,
    OpenInCommand,
    KeybindingsPath,
    MobileMachineName,
    PluginSearch,
    OrchestrationPrompt,
    OrchestrationDepth,
    BotNewName,
    BotNewPurpose,
    BotImportName,
    BotImportExport,
    BotSidebarSearch,
    InboxSearch,
    InboxReply,
    BotName,
    BotInstructions,
    BotMemoryAdd,
    BotTokenA,
    BotTokenB,
    BotTokenC,
    BotAvatarPath,
    BotChats,
    BotUsers,
    BotScopePath,
    BotCron,
    BotPrompt,
    BotTemplateSearch,
    BotItemAdd,
    BotItemTitle,
    BotItemDetail,
    BotItemComment,
    BotItemLink,
    BotItemDue,
    BotLookSchedule,
    BotLookPrompt,
    BotRoomName,
    BotRoomChat,
    BotTools,
    BotMcpServers,
    BotPrRepos,
    BotPrToken,
    BotWebhookSecret,
    IntegrationUrl,
    IntegrationUser,
    IntegrationToken,
    IntegrationWorkspace,
    IntegrationProject,
    IntegrationClientId,
    /// Where to install a plugin from (git URL, folder or archive).
    PluginSource,
    /// The one text field a plugin setting or form value is edited in.
    PluginValue,
    /// Telemetry upload endpoint (empty keeps events local).
    TelemetryEndpoint,
    /// Crash report upload endpoint.
    CrashEndpoint,
}

impl SettingsField {
    /// Stable id the view puts in the field's key (`settings.field.<slug>`).
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::McpName => "mcp-name",
            Self::McpTarget => "mcp-target",
            Self::McpArgs => "mcp-args",
            Self::McpExtra => "mcp-extra",
            Self::McpCatalogSearch => "mcp-catalog-search",
            Self::TerminalShell => "shell",
            Self::TerminalScrollback => "terminal-scrollback",
            Self::ColorSchemePath => "colour-scheme",
            Self::ProfileImportPath => "profile-import",
            Self::AccountName => "account-name",
            Self::AccountSearch => "account-search",
            Self::AccountBaseUrl => "account-base-url",
            Self::AccountKeys => "account-keys",
            Self::AccountModel => "account-model",
            Self::AccountModels => "account-models",
            Self::RepoBase => "repo-base",
            Self::RepoPrefix => "repo-prefix",
            Self::RepoScript => "repo-script",
            Self::RepoTimeout => "repo-timeout",
            Self::RepoGlobs => "repo-globs",
            Self::RepoRun => "repo-run",
            Self::RepoEnv => "repo-env",
            Self::QuickLabel => "quick-label",
            Self::QuickCommand => "quick-command",
            Self::BrowserHome => "browser-home",
            Self::BrowserUserAgent => "browser-user-agent",
            Self::BrowserCookieFile => "browser-cookie-file",
            Self::NotifyCustomFile => "notify-custom-file",
            Self::HttpProxyUrl => "http-proxy-url",
            Self::HttpProxyBypass => "http-proxy-bypass",
            Self::GitBranchPrefix => "git-branch-prefix",
            Self::GitCommitHint => "git-commit-hint",
            Self::GitCommitPrompt => "git-commit-prompt",
            Self::ShortcutSearch => "shortcut-search",
            Self::DictationEndpoint => "dictation-endpoint",
            Self::DictationModel => "dictation-model",
            Self::DictationWhisperModel => "dictation-whisper-model",
            Self::VoiceVocabulary => "voice-vocabulary",
            Self::GitDefaultBase => "git-default-base",
            Self::RemoteLabel => "remote-label",
            Self::RemoteHost => "remote-host",
            Self::RemotePort => "remote-port",
            Self::RemoteIdentity => "remote-identity",
            Self::RemoteJump => "remote-jump",
            Self::WorkspaceDir => "workspace-dir",
            Self::WorktreeRoot => "worktree-root",
            Self::OpenInLabel => "open-in-label",
            Self::OpenInCommand => "open-in-command",
            Self::KeybindingsPath => "keybindings-path",
            Self::MobileMachineName => "mobile-machine-name",
            Self::PluginSearch => "plugin-search",
            Self::OrchestrationPrompt => "orchestration-prompt",
            Self::OrchestrationDepth => "orchestration-depth",
            Self::BotNewName => "bot-new-name",
            Self::BotNewPurpose => "bot-new-purpose",
            Self::BotImportName => "bot-import-name",
            Self::BotImportExport => "bot-import-export",
            Self::BotSidebarSearch => "bot-sidebar-search",
            Self::InboxSearch => "inbox-search",
            Self::InboxReply => "inbox-reply",
            Self::BotName => "bot-name",
            Self::BotInstructions => "bot-instructions",
            Self::BotMemoryAdd => "bot-memory-add",
            Self::BotTokenA => "bot-token-a",
            Self::BotTokenB => "bot-token-b",
            Self::BotTokenC => "bot-token-c",
            Self::BotAvatarPath => "bot-photo-path",
            Self::BotChats => "bot-chats",
            Self::BotUsers => "bot-users",
            Self::BotScopePath => "bot-scope-path",
            Self::BotCron => "bot-cron",
            Self::BotPrompt => "bot-prompt",
            Self::BotTemplateSearch => "bot-template-search",
            Self::BotItemAdd => "bot-item-add",
            Self::BotItemTitle => "bot-item-title",
            Self::BotItemDetail => "bot-item-detail",
            Self::BotItemComment => "bot-item-comment",
            Self::BotItemLink => "bot-item-link",
            Self::BotItemDue => "bot-item-due",
            Self::BotLookSchedule => "bot-look-schedule",
            Self::BotLookPrompt => "bot-look-prompt",
            Self::BotRoomName => "bot-room-name",
            Self::BotRoomChat => "bot-room-chat",
            Self::BotTools => "bot-tools",
            Self::BotMcpServers => "bot-mcp-servers",
            Self::BotPrRepos => "bot-pr-repos",
            Self::BotPrToken => "bot-pr-token",
            Self::BotWebhookSecret => "bot-webhook-secret",
            Self::IntegrationUrl => "integration-url",
            Self::IntegrationUser => "integration-user",
            Self::IntegrationToken => "integration-token",
            Self::IntegrationWorkspace => "integration-workspace",
            Self::IntegrationProject => "integration-project",
            Self::IntegrationClientId => "integration-client-id",
            Self::PluginSource => "plugin-source",
            Self::PluginValue => "plugin-value",
            Self::TelemetryEndpoint => "telemetry-endpoint",
            Self::CrashEndpoint => "crash-endpoint",
        }
    }

    pub const ALL: [Self; 99] = [
        Self::Search,
        Self::McpName,
        Self::McpTarget,
        Self::McpArgs,
        Self::McpExtra,
        Self::McpCatalogSearch,
        Self::TerminalShell,
        Self::TerminalScrollback,
        Self::ColorSchemePath,
        Self::ProfileImportPath,
        Self::AccountName,
        Self::AccountSearch,
        Self::AccountBaseUrl,
        Self::AccountKeys,
        Self::AccountModel,
        Self::AccountModels,
        Self::RepoBase,
        Self::RepoPrefix,
        Self::RepoScript,
        Self::RepoTimeout,
        Self::RepoGlobs,
        Self::RepoRun,
        Self::RepoEnv,
        Self::QuickLabel,
        Self::QuickCommand,
        Self::BrowserHome,
        Self::BrowserUserAgent,
        Self::BrowserCookieFile,
        Self::NotifyCustomFile,
        Self::HttpProxyUrl,
        Self::HttpProxyBypass,
        Self::GitBranchPrefix,
        Self::GitCommitHint,
        Self::GitCommitPrompt,
        Self::ShortcutSearch,
        Self::DictationEndpoint,
        Self::DictationModel,
        Self::DictationWhisperModel,
        Self::VoiceVocabulary,
        Self::GitDefaultBase,
        Self::RemoteLabel,
        Self::RemoteHost,
        Self::RemotePort,
        Self::RemoteIdentity,
        Self::RemoteJump,
        Self::WorkspaceDir,
        Self::WorktreeRoot,
        Self::OpenInLabel,
        Self::OpenInCommand,
        Self::KeybindingsPath,
        Self::MobileMachineName,
        Self::PluginSearch,
        Self::OrchestrationPrompt,
        Self::OrchestrationDepth,
        Self::BotNewName,
        Self::BotNewPurpose,
        Self::BotImportName,
        Self::BotImportExport,
        Self::BotSidebarSearch,
        Self::InboxSearch,
        Self::InboxReply,
        Self::BotName,
        Self::BotInstructions,
        Self::BotMemoryAdd,
        Self::BotTokenA,
        Self::BotTokenB,
        Self::BotTokenC,
        Self::BotAvatarPath,
        Self::BotChats,
        Self::BotUsers,
        Self::BotScopePath,
        Self::BotCron,
        Self::BotPrompt,
        Self::BotTemplateSearch,
        Self::BotItemAdd,
        Self::BotItemTitle,
        Self::BotItemDetail,
        Self::BotItemComment,
        Self::BotItemLink,
        Self::BotItemDue,
        Self::BotLookSchedule,
        Self::BotLookPrompt,
        Self::BotRoomName,
        Self::BotRoomChat,
        Self::BotTools,
        Self::BotMcpServers,
        Self::BotPrRepos,
        Self::BotPrToken,
        Self::BotWebhookSecret,
        Self::IntegrationUrl,
        Self::IntegrationUser,
        Self::IntegrationToken,
        Self::IntegrationWorkspace,
        Self::IntegrationProject,
        Self::IntegrationClientId,
        Self::PluginSource,
        Self::PluginValue,
        Self::TelemetryEndpoint,
        Self::CrashEndpoint,
    ];

    pub(crate) const REMOTE_FORM: [Self; 5] = [
        Self::RemoteLabel,
        Self::RemoteHost,
        Self::RemotePort,
        Self::RemoteIdentity,
        Self::RemoteJump,
    ];

    pub(crate) const INTEGRATION_FORM: [Self; 6] = [
        Self::IntegrationUrl,
        Self::IntegrationUser,
        Self::IntegrationToken,
        Self::IntegrationWorkspace,
        Self::IntegrationProject,
        Self::IntegrationClientId,
    ];

    pub(crate) const QUICK_FORM: [Self; 2] = [Self::QuickLabel, Self::QuickCommand];

    pub(crate) const DICTATION_FORM: [Self; 3] = [
        Self::DictationEndpoint,
        Self::DictationModel,
        Self::DictationWhisperModel,
    ];

    pub(crate) const REPO_FORM: [Self; 6] = [
        Self::RepoBase,
        Self::RepoPrefix,
        Self::RepoScript,
        Self::RepoTimeout,
        Self::RepoGlobs,
        Self::RepoRun,
    ];

    const MCP_FORM: [Self; 4] = [
        Self::McpName,
        Self::McpTarget,
        Self::McpArgs,
        Self::McpExtra,
    ];

    pub(crate) const ACCOUNT_FORM: [Self; 5] = [
        Self::AccountName,
        Self::AccountBaseUrl,
        Self::AccountKeys,
        Self::AccountModel,
        Self::AccountModels,
    ];
}

/// A destructive Settings action that needs a second press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    ForcePush,
    ClearHistory,
    ClearInbox,
    ClearRecents,
    ForgetTrust,
    McpRemove(String),
    BotRemove(String),
    /// `<bot id>/<connector slug>`.
    BotConnectorRemove(String),
    BotRoomRemove(String),
    BotItemRemove(String),
    BotScheduleRemove(String),
    VoiceModelRemove(u8),
    BotWebhookRemove(String),
    AutomationRemove(String),
    AccountRemove(String),
    /// `<cli id>/<account id>`.
    CliAccountRemove(String),
    MigrateSecrets,
    PluginRemove(String),
    DeviceRevoke(String),
    ShareRevoke(String),
    MemoryForget(String),
    /// Cookies, or all browsing data when true.
    BrowserClear(bool),
    /// Let phones on the local network reach the companion.
    MobileNetwork,
}

/// Everything the Settings page remembers between frames.
#[derive(Debug)]
pub struct SettingsUi {
    pub(crate) prefs: Prefs,
    pub(crate) workflow: super::workflow::WorkflowPrefs,
    pane: SettingsPane,
    result_index: usize,
    nav_open: bool,
    focus: Option<SettingsField>,
    fields: HashMap<SettingsField, TextField>,
    /// Row anchor the view should scroll to; the view reports its position through `anchor_at`.
    pending_anchor: Option<&'static str>,
    /// The typed API keys are shown instead of dots.
    reveal_keys: bool,
    resolved_scroll: Cell<Option<f32>>,
    nav_scroll: f32,
    /// Content and visible height of the sidebar list, reported by the view.
    nav_extent: Cell<(f32, f32)>,
    highlight: Option<(&'static str, Instant)>,
    /// Serial bumped each time a row highlight starts, so the view can restart its flash.
    highlight_serial: u64,
    pub(crate) confirm: Option<(Confirm, Instant)>,
    /// Rail control that held keyboard focus when Settings hid the rail; closing returns to it.
    pub(crate) rail_focus: Option<String>,
    pub(crate) mcp: McpUi,
    pub(crate) doctor: DoctorState,
    pub(crate) git: GitFacts,
    pub(crate) mobile: MobileUi,
    pub(crate) emulator: super::emulator::EmulatorUi,
    pub(crate) remote: RemoteHostsUi,
    pub(crate) privacy: PrivacyUi,
    pub(crate) integrations: super::integrations::IntegrationsUi,
    /// Custom colour themes read from the data dir.
    pub(crate) themes: ThemesUi,
    pub(super) transfer: super::transfer::Transfer,
    /// Cached OS Reduce Motion flag, filled on a background thread.
    pub(crate) os_reduce_motion: Arc<AtomicBool>,
    /// Cached OS High Contrast flag, filled on a background thread.
    pub(crate) os_high_contrast: Arc<AtomicBool>,
    /// Last accessibility atomics observed by `tick`; a change repaints the window.
    pub(crate) os_reduce_motion_seen: Cell<bool>,
    pub(crate) os_high_contrast_seen: Cell<bool>,
    /// Cached OS dark appearance, refreshed by a poller while `os_follow_theme` is set.
    pub(crate) os_dark: Arc<AtomicBool>,
    /// Whether the poller should read the OS appearance (mirrors `Prefs::follow_system_theme`).
    pub(crate) os_follow_theme: Arc<AtomicBool>,
    /// The OS appearance the last tick saw, to repaint on a change.
    pub(crate) os_dark_seen: Cell<bool>,
    /// Whether the view has a Shortcuts pane to show.
    shortcuts_available: bool,
    /// Row dropdown currently expanded (`settings_select_row`).
    open_select: Option<&'static str>,
    /// Highlighted choice of the open dropdown (`None`: the selected one).
    pub(super) select_cursor: Option<usize>,
    /// Choices the open dropdown drew last frame, in order (see `select.rs`).
    pub(super) select_choices: std::cell::RefCell<Vec<super::select::Choice>>,
    /// Filter chip of the Shortcuts pane (0 all, 1 modified, 2 unassigned, 3 conflicts).
    pub(super) shortcut_filter: usize,
    /// Category filter of the Shortcuts pane (0 all, else 1 + index into `ShortcutCategory::ALL`).
    pub(super) shortcut_category: usize,
    /// Scope filter of the Shortcuts pane (0 all, else 1 + index into `ShortcutScope::ALL`).
    pub(super) shortcut_scope: usize,
    /// Chords of actions the user disabled this run, for one-press Enable.
    pub(crate) shortcut_stash: HashMap<String, Vec<Chord>>,
    /// Runtime state of the General pane's tab order, auto save and confirmations.
    pub(crate) general: super::general_prefs::GeneralRuntime,
    /// The General sub-page that is open (`None`: the pane itself).
    pub(crate) sub: Option<super::SettingsSub>,
    /// `general.json`: workspace folder, worktree sources and the Open in apps.
    pub(crate) general_file: super::GeneralFile,
    pub(crate) general_pages: super::general_pages::GeneralPagesRuntime,
    /// Id of a new custom Open in app that is not saved yet.
    pub(crate) custom_draft: Option<String>,
    /// Appearance > Advanced disclosure expanded (view-only state).
    appearance_advanced: bool,
    /// Expanded "show more" sections (how-to steps, add forms), by id.
    disclosed: std::collections::BTreeSet<&'static str>,
}

impl SettingsUi {
    /// Start following the OS appearance settings. Only a windowed app does: headless snapshots
    /// and tests must not change with the host's settings or with the probe's speed.
    pub(crate) fn watch_os(&self) {
        crate::os::watch_os_settings(
            &self.os_reduce_motion,
            &self.os_high_contrast,
            &self.os_dark,
            &self.os_follow_theme,
        );
    }

    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        let os_reduce_motion = Arc::new(AtomicBool::new(false));
        let os_high_contrast = Arc::new(AtomicBool::new(false));
        let prefs = Prefs::load(data_dir);
        let os_dark = Arc::new(AtomicBool::new(false));
        let os_follow_theme = Arc::new(AtomicBool::new(prefs.follow_system_theme));
        let fields: HashMap<SettingsField, TextField> = SettingsField::ALL
            .iter()
            .map(|field| {
                (
                    *field,
                    TextField::new(Lines::Single).with_limit(FIELD_MAX_CHARS),
                )
            })
            .collect();
        let mut ui = Self {
            prefs,
            workflow: Self::load_workflow(data_dir),
            pane: SettingsPane::General,
            result_index: 0,
            nav_open: false,
            focus: None,
            fields,
            pending_anchor: None,
            reveal_keys: false,
            resolved_scroll: Cell::new(None),
            nav_scroll: 0.0,
            nav_extent: Cell::new((0.0, 0.0)),
            highlight: None,
            highlight_serial: 0,
            confirm: None,
            rail_focus: None,
            mcp: McpUi::default(),
            doctor: DoctorState::default(),
            git: GitFacts::default(),
            mobile: MobileUi::default(),
            emulator: super::emulator::EmulatorUi::default(),
            remote: RemoteHostsUi::default(),
            privacy: PrivacyUi::default(),
            integrations: super::integrations::IntegrationsUi::default(),
            themes: ThemesUi::load(data_dir),
            transfer: super::transfer::Transfer::default(),
            os_reduce_motion,
            os_reduce_motion_seen: Cell::new(false),
            os_dark_seen: Cell::new(os_dark.load(std::sync::atomic::Ordering::Relaxed)),
            os_dark,
            os_follow_theme,
            os_high_contrast,
            os_high_contrast_seen: Cell::new(false),
            shortcuts_available: true,
            open_select: None,
            select_cursor: None,
            select_choices: std::cell::RefCell::new(Vec::new()),
            shortcut_filter: 0,
            shortcut_category: 0,
            shortcut_scope: 0,
            shortcut_stash: HashMap::new(),
            general: super::general_prefs::GeneralRuntime::default(),
            sub: None,
            general_file: super::GeneralFile::load(data_dir),
            general_pages: super::general_pages::GeneralPagesRuntime::default(),
            custom_draft: None,
            appearance_advanced: true,
            disclosed: std::collections::BTreeSet::new(),
        };
        ui.general_file
            .adopt_worktree_location(&mut ui.workflow, data_dir);
        ui.prefs.adopt_voice_location();
        ui.prefill_dictation_fields();
        ui
    }

    fn prefill_dictation_fields(&mut self) {
        let endpoint = self.prefs.dictation_endpoint.clone();
        let model = self.prefs.dictation_model.clone();
        let whisper = self.prefs.dictation_whisper_model.clone();
        if let Some(field) = self.fields.get_mut(&SettingsField::DictationEndpoint) {
            field.set_text(&endpoint);
            field.move_doc_end(false);
        }
        if let Some(field) = self.fields.get_mut(&SettingsField::DictationModel) {
            field.set_text(&model);
            field.move_doc_end(false);
        }
        if let Some(field) = self.fields.get_mut(&SettingsField::DictationWhisperModel) {
            field.set_text(&whisper);
            field.move_doc_end(false);
        }
    }

    pub const fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    pub const fn pane(&self) -> SettingsPane {
        self.pane
    }

    /// The General sub-page that is open.
    pub const fn sub(&self) -> Option<super::SettingsSub> {
        self.sub
    }

    /// The row dropdown currently expanded, keyed by its id.
    pub const fn open_select(&self) -> Option<&'static str> {
        self.open_select
    }

    pub(crate) fn toggle_select(&mut self, id: &'static str) {
        self.select_cursor = None;
        self.open_select = if self.open_select == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    pub(crate) fn close_select(&mut self) {
        self.select_cursor = None;
        self.open_select = None;
    }

    pub fn query(&self) -> &str {
        self.text(SettingsField::Search)
    }

    pub const fn result_index(&self) -> usize {
        self.result_index
    }

    /// True while the navigation list replaces the page (narrow panes).
    pub const fn nav_open(&self) -> bool {
        self.nav_open
    }

    pub const fn focus(&self) -> Option<SettingsField> {
        self.focus
    }

    pub fn text(&self, field: SettingsField) -> &str {
        self.fields.get(&field).map_or("", TextField::text)
    }

    /// The editing state of `field` (caret, selection, preedit, undo).
    pub fn field(&self, field: SettingsField) -> Option<&TextField> {
        self.fields.get(&field)
    }

    pub(crate) fn field_mut(&mut self, field: SettingsField) -> Option<&mut TextField> {
        self.fields.get_mut(&field)
    }

    /// IME composition in the focused field, drawn at its caret.
    pub fn preedit(&self) -> &str {
        self.focus
            .and_then(|field| self.fields.get(&field))
            .map_or("", TextField::preedit)
    }

    pub const fn keys_revealed(&self) -> bool {
        self.reveal_keys
    }

    #[must_use]
    pub const fn pending_anchor(&self) -> Option<&'static str> {
        self.pending_anchor
    }

    /// The view found the pending anchor's row `y` pixels down the page.
    pub fn anchor_at(&self, y: f32) {
        self.resolved_scroll.set(Some(y));
    }

    pub const fn nav_scroll(&self) -> f32 {
        self.nav_scroll
    }

    /// The view reports the sidebar list's content and visible height.
    pub fn report_nav_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() {
            self.nav_extent.set((content_h, view_h));
        }
    }

    pub fn highlighted(&self, anchor: &str) -> bool {
        self.highlight.is_some_and(|(shown, _)| shown == anchor)
    }

    /// Serial of the current target highlight, stable while it lasts.
    pub const fn highlight_serial(&self) -> u64 {
        self.highlight_serial
    }

    pub fn confirm_armed(&self, action: &Confirm) -> bool {
        self.confirm
            .as_ref()
            .is_some_and(|(armed, _)| armed == action)
    }

    pub const fn mcp(&self) -> &McpUi {
        &self.mcp
    }

    pub const fn doctor(&self) -> &DoctorState {
        &self.doctor
    }

    pub const fn git(&self) -> &GitFacts {
        &self.git
    }

    pub const fn mobile(&self) -> &MobileUi {
        &self.mobile
    }

    pub const fn remote(&self) -> &RemoteHostsUi {
        &self.remote
    }

    pub const fn privacy(&self) -> &PrivacyUi {
        &self.privacy
    }

    pub fn results(&self) -> Vec<SettingsHit> {
        let mut hits = search_settings(self.query(), self.shortcuts_available);
        hits.truncate(SEARCH_RESULT_LIMIT);
        hits
    }

    /// Matches past the shown limit.
    pub fn hidden_results(&self) -> usize {
        search_settings(self.query(), self.shortcuts_available)
            .len()
            .saturating_sub(SEARCH_RESULT_LIMIT)
    }

    pub const fn shortcuts_available(&self) -> bool {
        self.shortcuts_available
    }
}

impl State {
    pub fn settings_ui(&self) -> &SettingsUi {
        &self.app.settings_ui
    }

    /// Open Settings on `pane`.
    pub fn show_settings_pane(&mut self, pane: SettingsPane) {
        self.show_settings();
        self.settings_select_pane(pane);
    }

    /// Open Settings on `pane` and scroll to the row `anchor`.
    pub fn show_settings_anchor(&mut self, pane: SettingsPane, anchor: &'static str) {
        self.show_settings_pane(pane);
        self.app.settings_ui.pending_anchor = Some(anchor);
        self.app.settings_ui.highlight = Some((anchor, self.store.clock.now()));
        self.app.settings_ui.highlight_serial =
            self.app.settings_ui.highlight_serial.wrapping_add(1);
    }

    pub fn settings_select_pane(&mut self, pane: SettingsPane) {
        if pane == SettingsPane::Plugins && !self.host.headless {
            self.plugin_catalog_ensure_loaded();
        }
        let ui = &mut self.app.settings_ui;
        ui.pane = pane;
        ui.sub = None;
        ui.general_pages.editing_app = None;
        ui.custom_draft = None;
        if let Some(query) = ui.field_mut(SettingsField::Search) {
            query.set_text("");
        }
        ui.result_index = 0;
        ui.nav_open = false;
        ui.focus = None;
        ui.pending_anchor = None;
        ui.highlight = None;
        ui.confirm = None;
        ui.mcp.form = None;
        ui.open_select = None;
        self.layout.settings_scroll = 0.0;
        self.frame.settings_glide = None;
        self.enter_settings_pane(pane);
    }

    /// Back button: leave Settings for the app.
    pub fn settings_back(&mut self) {
        self.app.settings_ui.focus = None;
        self.close_settings();
    }

    /// The pointer is over the sidebar list (the wheel scrolls it, not the page).
    pub(crate) fn settings_nav_hovered(&self) -> bool {
        self.frame.hovered.as_deref().is_some_and(|key| {
            key.contains("settings.nav.")
                || key.contains("settings.result.")
                || key.contains("settings.sidebar")
        }) && !self
            .frame
            .hovered
            .as_deref()
            .is_some_and(|key| key.contains("settings.nav.toggle"))
    }

    /// Wheel over the sidebar list: scroll it. `delta` is positive towards the top.
    pub(crate) fn scroll_settings_nav(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        let (content, view) = self.app.settings_ui.nav_extent.get();
        let max = (content - view).max(0.0);
        self.app.settings_ui.nav_scroll = (self.app.settings_ui.nav_scroll - delta).clamp(0.0, max);
    }

    /// Whether the Appearance pane's Advanced disclosure is expanded.
    #[must_use]
    pub fn appearance_advanced(&self) -> bool {
        self.app.settings_ui.appearance_advanced
    }

    /// Expand or collapse the Appearance pane's Advanced disclosure.
    pub fn toggle_appearance_advanced(&mut self) {
        self.app.settings_ui.appearance_advanced = !self.app.settings_ui.appearance_advanced;
    }

    /// Whether the collapsed section `id` of a settings pane is expanded.
    #[must_use]
    pub fn settings_disclosed(&self, id: &str) -> bool {
        self.app.settings_ui.disclosed.contains(id)
    }

    /// Expand the settings section `id`.
    pub fn settings_disclose(&mut self, id: &'static str) {
        self.app.settings_ui.disclosed.insert(id);
    }

    /// Expand or collapse the settings section `id`.
    pub fn settings_toggle_disclosure(&mut self, id: &'static str) {
        if !self.app.settings_ui.disclosed.remove(id) {
            self.app.settings_ui.disclosed.insert(id);
        }
    }

    pub fn settings_toggle_nav(&mut self) {
        self.app.settings_ui.nav_open = !self.app.settings_ui.nav_open;
    }

    /// Expand or collapse a row dropdown in Settings.
    pub fn settings_toggle_select(&mut self, id: &'static str) {
        self.app.settings_ui.toggle_select(id);
    }

    /// Collapse whichever row dropdown is expanded.
    pub fn settings_close_select(&mut self) {
        self.app.settings_ui.close_select();
    }

    pub fn settings_set_query(&mut self, query: &str) {
        if let Some(field) = self.app.settings_ui.field_mut(SettingsField::Search) {
            field.set_text(query);
        }
        self.app.settings_ui.result_index = 0;
        self.app.settings_ui.nav_scroll = 0.0;
    }

    pub fn settings_clear_query(&mut self) {
        self.settings_set_query("");
    }

    pub fn settings_activate_result(&mut self, index: usize) {
        let hits = self.app.settings_ui.results();
        let Some(hit) = hits.get(index) else {
            return;
        };
        let (pane, anchor) = (hit.entry.pane, hit.entry.anchor);
        self.settings_select_pane(pane);
        if pane == SettingsPane::General
            && let Some(sub) = super::SettingsSub::owning(anchor)
        {
            self.settings_open_sub(sub);
        }
        self.app.settings_ui.pending_anchor = Some(anchor);
        self.app.settings_ui.highlight = Some((anchor, self.store.clock.now()));
        self.app.settings_ui.highlight_serial =
            self.app.settings_ui.highlight_serial.wrapping_add(1);
        if anchor == "mcp-add" {
            self.mcp_form_open(None);
        }
        if anchor == "accounts-form" {
            self.settings_disclose("account-form");
        }
    }

    pub fn settings_toggle_keys(&mut self) {
        self.app.settings_ui.reveal_keys = !self.app.settings_ui.reveal_keys;
    }

    /// Scroll the open pane to the row anchored as `anchor` and light it up.
    pub(crate) fn settings_reveal(&mut self, anchor: &'static str) {
        self.app.settings_ui.pending_anchor = Some(anchor);
        self.app.settings_ui.highlight = Some((anchor, self.store.clock.now()));
        self.app.settings_ui.highlight_serial =
            self.app.settings_ui.highlight_serial.wrapping_add(1);
    }

    pub fn settings_focus_field(&mut self, field: SettingsField) {
        self.app.settings_ui.focus = Some(field);
        if let Some(inner) = self.app.settings_ui.field_mut(field) {
            inner.set_preedit("");
        }
    }

    /// Whatever Settings owned lets go when the route leaves it.
    pub(crate) fn settings_leave(&mut self) {
        self.settings_blur();
        self.app.settings_ui.open_select = None;
        self.app.settings_ui.nav_open = false;
        self.app.settings_ui.confirm = None;
    }

    pub fn settings_blur(&mut self) {
        let was = self.app.settings_ui.focus.take();
        if was == Some(SettingsField::WorkspaceDir) {
            self.commit_workspace_dir();
        }
        if was == Some(SettingsField::TerminalScrollback) {
            self.commit_terminal_scrollback_field();
        }
        if was == Some(SettingsField::NotifyCustomFile) {
            let path = self
                .app
                .settings_ui
                .text(SettingsField::NotifyCustomFile)
                .to_owned();
            self.set_notification_custom_file(&path);
        }
        if was == Some(SettingsField::OrchestrationDepth) {
            let text = self
                .app
                .settings_ui
                .text(SettingsField::OrchestrationDepth)
                .to_owned();
            self.orchestration_commit_depth_text(&text);
        }
    }

    /// Open a General sub-page (its breadcrumb and back button replace the pane title).
    pub fn settings_open_sub(&mut self, sub: super::SettingsSub) {
        let ui = &mut self.app.settings_ui;
        ui.pane = SettingsPane::General;
        ui.sub = Some(sub);
        ui.focus = None;
        ui.pending_anchor = None;
        ui.highlight = None;
        ui.confirm = None;
        ui.open_select = None;
        self.layout.settings_scroll = 0.0;
        self.enter_general_sub(sub);
    }

    /// Leave the open sub-page for the General pane.
    pub fn settings_close_sub(&mut self) {
        if self.app.settings_ui.sub.is_none() {
            return;
        }
        self.app.settings_ui.sub = None;
        self.app.settings_ui.focus = None;
        self.app.settings_ui.general_pages.editing_app = None;
        self.app.settings_ui.custom_draft = None;
        self.layout.settings_scroll = 0.0;
    }

    /// The editing state of a settings text field.
    pub(crate) fn settings_field(&self, field: SettingsField) -> Option<&TextField> {
        self.app.settings_ui.field(field)
    }

    pub(crate) fn settings_field_mut(&mut self, field: SettingsField) -> Option<&mut TextField> {
        self.app.settings_ui.field_mut(field)
    }

    /// Replace the text of `field` (tests and the MCP form prefill).
    pub(crate) fn settings_set_text(&mut self, field: SettingsField, text: &str) {
        if field == SettingsField::Search {
            self.settings_set_query(text);
        } else if let Some(inner) = self.app.settings_ui.field_mut(field) {
            inner.set_text(text);
            inner.move_doc_end(false);
        }
    }

    /// First press arms `action`, the second (within the window) performs it. True when it
    /// should run now.
    pub fn settings_confirm(&mut self, action: Confirm) -> bool {
        let now = self.store.clock.now();
        if self.app.settings_ui.confirm_armed(&action)
            && self
                .app
                .settings_ui
                .confirm
                .as_ref()
                .is_some_and(|(_, since)| now.saturating_duration_since(*since) < CONFIRM_WINDOW)
        {
            self.app.settings_ui.confirm = None;
            return true;
        }
        self.app.settings_ui.confirm = Some((action, now));
        false
    }

    pub fn settings_cancel_confirm(&mut self) {
        self.app.settings_ui.confirm = None;
    }

    /// Keyboard focus moved to `key` (`None`: nowhere). A text field that no longer holds focus
    /// stops taking text.
    pub(crate) fn settings_focus_key_changed(&mut self, key: Option<&str>) {
        let landed = key.and_then(|key| {
            SettingsField::ALL.into_iter().find(|field| {
                let wanted = format!("settings.field.{}", field.slug());
                key == wanted || key.ends_with(&format!(".{wanted}"))
            })
        });
        if let Some(field) = landed {
            if self.app.settings_ui.focus != Some(field) {
                self.settings_focus_field(field);
            }
            return;
        }
        if self.app.settings_ui.focus.is_some() {
            self.settings_blur();
        }
    }

    /// Settings is the route.
    pub fn settings_fullscreen(&self) -> bool {
        self.page() == Some(crate::PageKind::Settings)
    }

    /// A settings text field owns the keyboard.
    pub(crate) fn settings_field_active(&self) -> bool {
        self.app.settings_ui.focus.is_some()
            && (self.settings_fullscreen() || self.automation.bots.templates.open)
    }

    fn edit_settings_field(&mut self, edit: impl FnOnce(&mut TextField)) -> bool {
        let Some(field) = self.app.settings_ui.focus else {
            return false;
        };
        let Some(inner) = self.app.settings_ui.field_mut(field) else {
            return false;
        };
        let before = inner.revision();
        edit(inner);
        let changed = inner.revision() != before;
        if changed && field == SettingsField::Search {
            self.app.settings_ui.result_index = 0;
            self.app.settings_ui.nav_scroll = 0.0;
        }
        changed
    }

    /// Keys while a settings field has focus. True when the key was consumed (all editing and
    /// caret keys are: they must not reach the composer).
    pub(crate) fn settings_field_key(&mut self, key: &KeyInput) -> bool {
        let Some(field) = self.app.settings_ui.focus else {
            return false;
        };
        if !self.settings_field_active() {
            return false;
        }
        match key {
            KeyInput::Enter => {
                if self
                    .app
                    .settings_ui
                    .field(field)
                    .is_some_and(|inner| !inner.preedit().is_empty())
                {
                    return true;
                }
                self.settings_field_enter(field);
            }
            KeyInput::Escape => return self.settings_field_escape(field),
            KeyInput::Up | KeyInput::Down if field == SettingsField::Search => {
                let count = self.app.settings_ui.results().len();
                if count > 0 {
                    let step = if matches!(key, KeyInput::Up) {
                        count - 1
                    } else {
                        1
                    };
                    self.app.settings_ui.result_index =
                        (self.app.settings_ui.result_index + step) % count;
                }
            }
            KeyInput::Tab | KeyInput::BackTab => {
                let group = if SettingsField::MCP_FORM.contains(&field) {
                    SettingsField::MCP_FORM.as_slice()
                } else if SettingsField::ACCOUNT_FORM.contains(&field) {
                    SettingsField::ACCOUNT_FORM.as_slice()
                } else if SettingsField::REPO_FORM.contains(&field) {
                    SettingsField::REPO_FORM.as_slice()
                } else if SettingsField::QUICK_FORM.contains(&field) {
                    SettingsField::QUICK_FORM.as_slice()
                } else if SettingsField::REMOTE_FORM.contains(&field) {
                    SettingsField::REMOTE_FORM.as_slice()
                } else if SettingsField::DICTATION_FORM.contains(&field) {
                    SettingsField::DICTATION_FORM.as_slice()
                } else if SettingsField::INTEGRATION_FORM.contains(&field) {
                    SettingsField::INTEGRATION_FORM.as_slice()
                } else {
                    &[]
                };
                if let Some(at) = group.iter().position(|f| *f == field)
                    && !group.is_empty()
                {
                    let count = group.len();
                    let next = if matches!(key, KeyInput::Tab) {
                        (at + 1) % count
                    } else {
                        (at + count - 1) % count
                    };
                    self.settings_focus_field(group[next]);
                }
            }
            _ => {
                self.edit_settings_field(|inner| {
                    edit_field_key(inner, key);
                });
            }
        }
        true
    }

    fn settings_save_endpoint(&mut self, field: SettingsField) {
        let endpoint = self.app.settings_ui.text(field).to_owned();
        if field == SettingsField::TelemetryEndpoint {
            self.set_telemetry_endpoint(&endpoint);
        } else {
            self.set_crash_endpoint(&endpoint);
        }
        self.settings_blur();
    }

    fn is_bot_field(field: SettingsField) -> bool {
        matches!(
            field,
            SettingsField::BotName
                | SettingsField::BotInstructions
                | SettingsField::BotMemoryAdd
                | SettingsField::BotTokenA
                | SettingsField::BotTokenB
                | SettingsField::BotTokenC
                | SettingsField::BotAvatarPath
                | SettingsField::BotChats
                | SettingsField::BotUsers
                | SettingsField::BotScopePath
                | SettingsField::BotCron
                | SettingsField::BotPrompt
                | SettingsField::BotTemplateSearch
                | SettingsField::BotItemAdd
                | SettingsField::BotItemTitle
                | SettingsField::BotItemDetail
                | SettingsField::BotItemComment
                | SettingsField::BotItemLink
                | SettingsField::BotItemDue
                | SettingsField::BotLookSchedule
                | SettingsField::BotLookPrompt
                | SettingsField::BotRoomName
                | SettingsField::BotRoomChat
                | SettingsField::BotTools
                | SettingsField::BotMcpServers
                | SettingsField::BotPrRepos
                | SettingsField::BotPrToken
                | SettingsField::BotWebhookSecret
        )
    }

    #[allow(clippy::too_many_lines, reason = "one dispatch arm per SettingsField")]
    fn settings_field_enter(&mut self, field: SettingsField) {
        if Self::is_bot_field(field) {
            self.bots_field_enter(field);
            return;
        }
        match field {
            SettingsField::Search => {
                let index = self.app.settings_ui.result_index;
                self.settings_activate_result(index);
            }
            SettingsField::TerminalShell => {
                let shell = self.app.settings_ui.text(field).to_owned();
                self.set_terminal_shell(&shell);
                self.settings_blur();
            }
            SettingsField::TerminalScrollback => {
                self.commit_terminal_scrollback_field();
                self.settings_blur();
            }
            SettingsField::NotifyCustomFile => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.set_notification_custom_file(&path);
                self.settings_blur();
            }
            SettingsField::HttpProxyUrl => {
                let url = self.app.settings_ui.text(field).to_owned();
                self.set_http_proxy_url(&url);
                self.settings_blur();
            }
            SettingsField::HttpProxyBypass => {
                let rules = self.app.settings_ui.text(field).to_owned();
                self.set_http_proxy_bypass(&rules);
                self.settings_blur();
            }
            SettingsField::ColorSchemePath => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.import_color_scheme(&path);
                self.settings_blur();
            }
            SettingsField::ProfileImportPath => {
                self.preview_settings_import();
                self.settings_blur();
            }
            SettingsField::McpName
            | SettingsField::McpTarget
            | SettingsField::McpArgs
            | SettingsField::McpExtra => self.mcp_form_submit(),
            SettingsField::AccountName
            | SettingsField::AccountBaseUrl
            | SettingsField::AccountKeys
            | SettingsField::AccountModel
            | SettingsField::AccountModels => self.accounts_save_form(),
            SettingsField::RepoBase
            | SettingsField::RepoPrefix
            | SettingsField::RepoScript
            | SettingsField::RepoTimeout
            | SettingsField::RepoGlobs
            | SettingsField::RepoRun => self.settings_repo_save(),
            // Enter keeps a variable on this computer; sharing it is its own button.
            SettingsField::RepoEnv => self.settings_repo_env_add(false),
            SettingsField::QuickLabel | SettingsField::QuickCommand => self.settings_quick_add(),
            SettingsField::IntegrationUrl
            | SettingsField::IntegrationUser
            | SettingsField::IntegrationToken
            | SettingsField::IntegrationWorkspace
            | SettingsField::IntegrationProject
            | SettingsField::IntegrationClientId => self.integrations_submit_field(),
            SettingsField::BrowserHome => {
                self.settings_save_browser_home();
                self.settings_blur();
            }
            SettingsField::BrowserUserAgent => {
                self.settings_save_browser_custom_user_agent();
                self.settings_blur();
            }
            SettingsField::BrowserCookieFile => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.browser_import_cookies(&path);
                self.settings_blur();
            }
            SettingsField::MobileMachineName => {
                let name = self.app.settings_ui.text(field).trim().to_owned();
                self.set_mobile_machine_name(name);
                self.settings_blur();
            }
            SettingsField::PluginSearch => self.settings_blur(),
            SettingsField::PluginSource => {
                self.install_plugin_from_field();
                self.settings_blur();
            }
            SettingsField::PluginValue => self.plugin_commit_edit(),
            SettingsField::GitBranchPrefix => {
                self.settings_save_branch_prefix();
                self.settings_blur();
            }
            SettingsField::GitCommitHint => {
                self.settings_save_commit_hint();
                self.settings_blur();
            }
            SettingsField::GitCommitPrompt => {
                self.settings_save_commit_prompt();
                self.settings_blur();
            }
            SettingsField::GitDefaultBase => {
                self.settings_save_default_base();
                self.settings_blur();
            }
            SettingsField::RemoteLabel
            | SettingsField::RemoteHost
            | SettingsField::RemotePort
            | SettingsField::RemoteIdentity
            | SettingsField::RemoteJump => self.settings_remote_add(),
            SettingsField::WorkspaceDir => {
                self.commit_workspace_dir();
                self.settings_blur();
            }
            SettingsField::WorktreeRoot => self.add_worktree_source_from_field(),
            SettingsField::OpenInLabel | SettingsField::OpenInCommand => self.finish_open_in_edit(),
            SettingsField::ShortcutSearch => self.settings_blur(),
            SettingsField::KeybindingsPath => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.import_shortcuts(&path);
                self.settings_blur();
            }
            SettingsField::DictationEndpoint => {
                let endpoint = self.app.settings_ui.text(field).to_owned();
                self.set_dictation_endpoint(&endpoint);
                self.settings_blur();
            }
            SettingsField::DictationModel => {
                let model = self.app.settings_ui.text(field).to_owned();
                self.set_dictation_model(&model);
                self.settings_blur();
            }
            SettingsField::DictationWhisperModel => {
                let path = self.app.settings_ui.text(field).to_owned();
                self.set_dictation_whisper_model(&path);
                self.settings_blur();
            }
            SettingsField::TelemetryEndpoint | SettingsField::CrashEndpoint => {
                self.settings_save_endpoint(field);
            }
            SettingsField::OrchestrationPrompt => {
                let prompt = self.app.settings_ui.text(field).to_owned();
                self.orchestration_set_prompt(&prompt);
                self.settings_blur();
            }
            SettingsField::OrchestrationDepth => self.settings_blur(),
            _ => {}
        }
    }

    fn settings_field_escape(&mut self, field: SettingsField) -> bool {
        match field {
            SettingsField::Search => {
                if self.app.settings_ui.query().is_empty() {
                    self.settings_blur();
                    return false;
                }
                self.settings_clear_query();
            }
            SettingsField::MobileMachineName => {
                let name = self.app.settings_ui.text(field).trim().to_owned();
                self.set_mobile_machine_name(name);
                self.settings_blur();
            }
            SettingsField::PluginSearch
            | SettingsField::BotName
            | SettingsField::BotInstructions
            | SettingsField::BotMemoryAdd
            | SettingsField::BotTokenA
            | SettingsField::BotTokenB
            | SettingsField::BotTokenC
            | SettingsField::BotAvatarPath
            | SettingsField::BotChats
            | SettingsField::BotUsers
            | SettingsField::BotScopePath
            | SettingsField::BotCron
            | SettingsField::BotPrompt
            | SettingsField::BotItemAdd
            | SettingsField::BotItemTitle
            | SettingsField::BotItemDetail
            | SettingsField::BotItemComment
            | SettingsField::BotItemLink
            | SettingsField::BotItemDue
            | SettingsField::BotLookSchedule
            | SettingsField::BotLookPrompt
            | SettingsField::BotRoomName
            | SettingsField::BotRoomChat
            | SettingsField::BotTools
            | SettingsField::BotMcpServers
            | SettingsField::BotPrRepos
            | SettingsField::BotPrToken
            | SettingsField::BotWebhookSecret => self.settings_blur(),
            SettingsField::BotTemplateSearch => self.bots_close_templates(),
            SettingsField::PluginSource | SettingsField::PluginValue => {
                self.ext.plugin_host.editing = None;
                self.settings_blur();
            }
            SettingsField::TerminalShell
            | SettingsField::McpCatalogSearch
            | SettingsField::ColorSchemePath
            | SettingsField::ProfileImportPath
            | SettingsField::KeybindingsPath
            | SettingsField::DictationEndpoint
            | SettingsField::DictationModel
            | SettingsField::DictationWhisperModel
            | SettingsField::TelemetryEndpoint
            | SettingsField::CrashEndpoint
            | SettingsField::OrchestrationPrompt => self.settings_blur(),
            SettingsField::OrchestrationDepth => {
                self.orchestration_sync_depth_field();
                self.settings_blur();
            }
            SettingsField::AccountName
            | SettingsField::AccountBaseUrl
            | SettingsField::AccountKeys
            | SettingsField::AccountModel
            | SettingsField::AccountModels
            | SettingsField::IntegrationUrl
            | SettingsField::IntegrationUser
            | SettingsField::IntegrationToken
            | SettingsField::IntegrationWorkspace
            | SettingsField::IntegrationProject
            | SettingsField::IntegrationClientId => self.settings_blur(),
            SettingsField::RepoBase
            | SettingsField::RepoPrefix
            | SettingsField::RepoScript
            | SettingsField::RepoTimeout
            | SettingsField::RepoGlobs
            | SettingsField::RepoRun
            | SettingsField::RepoEnv
            | SettingsField::QuickLabel
            | SettingsField::QuickCommand
            | SettingsField::BrowserHome
            | SettingsField::BrowserUserAgent
            | SettingsField::BrowserCookieFile
            | SettingsField::HttpProxyUrl
            | SettingsField::HttpProxyBypass
            | SettingsField::GitBranchPrefix
            | SettingsField::GitCommitHint
            | SettingsField::GitCommitPrompt
            | SettingsField::GitDefaultBase
            | SettingsField::RemoteLabel
            | SettingsField::RemoteHost
            | SettingsField::RemotePort
            | SettingsField::RemoteIdentity
            | SettingsField::RemoteJump
            | SettingsField::WorktreeRoot => self.settings_blur(),
            SettingsField::WorkspaceDir => {
                self.prefill_workspace_dir();
                self.settings_blur();
            }
            SettingsField::OpenInLabel | SettingsField::OpenInCommand => {
                self.app.settings_ui.general_pages.editing_app = None;
                self.app.settings_ui.custom_draft = None;
                self.settings_blur();
            }
            SettingsField::ShortcutSearch => {
                if self.app.settings_ui.text(field).is_empty() {
                    self.settings_blur();
                } else {
                    self.settings_set_text(field, "");
                }
            }
            _ => self.mcp_form_close(),
        }
        true
    }

    /// Chords while a settings field has focus: paste and the delete-line/word shortcuts edit
    /// the field. Every other chord is consumed unless the app owns it.
    pub(crate) fn settings_field_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        let (shift, alt, cmd) = (mods.shift, mods.alt, mods.cmd);
        match chord.key {
            ChordKey::Char('v') if cmd => {
                if let Some(text) = self.host.clipboard.text() {
                    let line: String = text
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect();
                    self.edit_settings_field(|inner| {
                        inner.insert(&line);
                    });
                }
                true
            }
            ChordKey::Backspace if cmd => {
                self.edit_settings_field(|inner| {
                    inner.delete_to_line_start();
                });
                true
            }
            ChordKey::Backspace if alt => {
                self.edit_settings_field(|inner| {
                    inner.delete_word_back();
                });
                true
            }
            ChordKey::Delete if alt => {
                self.edit_settings_field(|inner| {
                    inner.delete_word_forward();
                });
                true
            }
            ChordKey::Left
            | ChordKey::Right
            | ChordKey::Up
            | ChordKey::Down
            | ChordKey::Home
            | ChordKey::End => {
                let right = matches!(chord.key, ChordKey::Right | ChordKey::End | ChordKey::Down);
                let line = matches!(chord.key, ChordKey::Home | ChordKey::End);
                self.edit_settings_field(|inner| {
                    inner.set_preedit("");
                    match (cmd, alt, line, right) {
                        (true, _, _, true) => inner.move_line_end(shift),
                        (true, _, _, false) => inner.move_line_start(shift),
                        (_, true, _, true) => inner.move_word_right(shift),
                        (_, true, _, false) => inner.move_word_left(shift),
                        (_, _, _, true) => inner.move_right(shift),
                        (_, _, _, false) => inner.move_left(shift),
                    }
                });
                true
            }
            ChordKey::Char('a') if cmd => {
                self.edit_settings_field(|inner| inner.select_all());
                true
            }
            ChordKey::Char('c') if cmd => {
                if let Some(text) = self
                    .app
                    .settings_ui
                    .focus
                    .and_then(|field| self.app.settings_ui.field(field))
                    .and_then(|inner| inner.copy().map(str::to_owned))
                {
                    self.clipboard_set(&text);
                }
                true
            }
            ChordKey::Char('x') if cmd => {
                if let Some(text) = self
                    .app
                    .settings_ui
                    .focus
                    .and_then(|field| self.app.settings_ui.field(field))
                    .and_then(|inner| inner.copy().map(str::to_owned))
                {
                    self.clipboard_set(&text);
                    self.edit_settings_field(|inner| {
                        inner.cut();
                    });
                }
                true
            }
            ChordKey::Char('z') if cmd => {
                if shift {
                    self.edit_settings_field(|inner| {
                        inner.redo();
                    });
                } else {
                    self.edit_settings_field(|inner| {
                        inner.undo();
                    });
                }
                true
            }
            _ => false,
        }
    }

    /// Per-frame upkeep: apply a scroll the view resolved, expire the highlight and the armed
    /// confirmation. True when something visible changed.
    pub(crate) fn poll_settings_ui(&mut self) -> bool {
        let mut changed = false;
        let now = self.store.clock.now();
        if let Some(y) = self.app.settings_ui.resolved_scroll.take()
            && self.app.settings_ui.pending_anchor.take().is_some()
        {
            let target = (y - 16.0).max(0.0).min(self.max_settings_scroll());
            if self.reduce_motion_effective() || self.host.scene_snap_scrolls {
                self.layout.settings_scroll = target;
                self.frame.settings_glide = None;
            } else {
                self.frame.settings_glide = Some(crate::ScrollGlide {
                    from: self.layout.settings_scroll,
                    to: target,
                    start: self.store.clock.now(),
                    duration: 0.2,
                });
            }
            changed = true;
        }
        if let Some(glide) = self.frame.settings_glide {
            let (value, done) = glide.step(self.store.clock.now());
            self.layout.settings_scroll = value.max(0.0).min(self.max_settings_scroll());
            if done {
                self.frame.settings_glide = None;
            }
            changed = true;
        }
        // A scene shows one instant: however long a loaded machine takes to render it, the
        // highlight and the armed confirmation it was set up with stay.
        if !self.host.scene_fixed
            && self
                .app
                .settings_ui
                .highlight
                .is_some_and(|(_, since)| now.saturating_duration_since(since) >= HIGHLIGHT)
        {
            self.app.settings_ui.highlight = None;
            changed = true;
        }
        if !self.host.scene_fixed
            && self
                .app
                .settings_ui
                .confirm
                .as_ref()
                .is_some_and(|(_, since)| now.saturating_duration_since(*since) >= CONFIRM_WINDOW)
        {
            self.app.settings_ui.confirm = None;
            changed = true;
        }
        changed |= self.poll_settings_mobile();
        changed |= self.poll_emulator();
        changed |= self.poll_emulator_screen();
        changed |= self.poll_auto_fetch();
        changed |= self.land_folder_picker();
        changed
    }

    fn enter_settings_pane(&mut self, pane: SettingsPane) {
        match pane {
            SettingsPane::Mcp => self.mcp_reload(),
            SettingsPane::Repository => self.refresh_git_facts(),
            SettingsPane::Privacy => {
                self.refresh_data_size();
                self.refresh_secret_status();
                let endpoint = self.telemetry_pane().endpoint;
                self.settings_set_text(SettingsField::TelemetryEndpoint, &endpoint);
                let crash = self.crash_endpoint();
                self.settings_set_text(SettingsField::CrashEndpoint, &crash);
            }
            SettingsPane::Integrations => self.integrations_open(),
            SettingsPane::Mobile => {
                self.mobile_refresh_devices();
                let name = self.pane_prefs().mobile_machine_name.clone();
                self.settings_set_text(SettingsField::MobileMachineName, &name);
                self.emulator_enter_pane();
            }
            SettingsPane::Plugins => self.settings_set_text(SettingsField::PluginSearch, ""),
            SettingsPane::Terminal => {
                let shell = self.app.settings_ui.prefs.terminal_shell.clone();
                self.settings_set_text(SettingsField::TerminalShell, &shell);
                let rows = self.app.settings_ui.prefs.terminal_scrollback().to_string();
                self.settings_set_text(SettingsField::TerminalScrollback, &rows);
            }
            SettingsPane::Sharing => {
                self.artifacts_refresh();
                self.refresh_skills();
            }
            SettingsPane::Usage => self.open_agent_history(),
            SettingsPane::Advanced => {
                let url = self.pane_prefs().http_proxy_url.clone();
                let bypass = self.pane_prefs().http_proxy_bypass.clone();
                self.settings_set_text(SettingsField::HttpProxyUrl, &url);
                self.settings_set_text(SettingsField::HttpProxyBypass, &bypass);
            }
            SettingsPane::Voice => {
                self.refresh_dictation_backends();
                self.app.settings_ui.prefill_dictation_fields();
            }
            SettingsPane::Agent => {
                self.accounts_reload();
            }
            SettingsPane::Orchestration => {
                self.orchestration_refresh();
                self.settings_set_text(SettingsField::OrchestrationPrompt, "");
                self.orchestration_sync_depth_field();
                self.orchestration_recheck();
            }
            SettingsPane::Accounts => {
                self.settings_set_text(SettingsField::AccountSearch, "");
                self.accounts_reload();
            }
            SettingsPane::Git => {
                self.refresh_git_facts();
                let prefix = self.app.settings_ui.workflow.branch_prefix.clone();
                let hint = self.app.settings_ui.workflow.commit_hint.clone();
                let prompt = self.app.settings_ui.workflow.commit_prompt.clone();
                self.settings_set_text(SettingsField::GitBranchPrefix, &prefix);
                self.settings_set_text(SettingsField::GitCommitHint, &hint);
                self.settings_set_text(SettingsField::GitCommitPrompt, &prompt);
                let base = self.app.settings_ui.workflow.default_base.clone();
                self.settings_set_text(SettingsField::GitDefaultBase, &base);
            }
            SettingsPane::Browser => {
                let home = self.app.settings_ui.workflow.browser_home.clone();
                self.settings_set_text(SettingsField::BrowserHome, &home);
                let agent = self.pane_prefs().browser_custom_user_agent.clone();
                self.settings_set_text(SettingsField::BrowserUserAgent, &agent);
            }
            _ => {}
        }
    }

    /// Short note for the status line.
    pub(crate) fn settings_note(&mut self, text: impl Into<String>) {
        self.status = StatusMessage::info(text.into());
    }
}

// --- settings shell: keyboard navigation of the sidebar ---
impl State {
    /// Keys over the Settings page while no field or dropdown owns the keyboard: Up and Down
    /// walk the pane list (or the search results), Enter opens the chosen result and a printable
    /// key starts a search.
    pub(crate) fn settings_nav_key(&mut self, key: &KeyInput) -> bool {
        if self.center_tab() != CenterTab::Settings
            || self.app.settings_ui.focus.is_some()
            || self.app.settings_ui.open_select.is_some()
        {
            return false;
        }
        let searching = !self.app.settings_ui.query().trim().is_empty();
        match key {
            KeyInput::Up | KeyInput::Down => {
                let forward = matches!(key, KeyInput::Down);
                if searching {
                    let count = self.app.settings_ui.results().len();
                    if count > 0 {
                        let step = if forward { 1 } else { count - 1 };
                        self.app.settings_ui.result_index =
                            (self.app.settings_ui.result_index + step) % count;
                    }
                    return true;
                }
                // The order the sidebar lists them: by group, then as declared.
                let panes: Vec<SettingsPane> = SettingsGroup::ALL
                    .into_iter()
                    .flat_map(|group| {
                        SettingsPane::ALL
                            .into_iter()
                            .filter(move |pane| pane.group() == group)
                    })
                    .filter(|p| {
                        *p != SettingsPane::Shortcuts || self.app.settings_ui.shortcuts_available
                    })
                    .collect();
                let at = panes
                    .iter()
                    .position(|p| *p == self.app.settings_ui.pane)
                    .unwrap_or(0);
                let next = if forward {
                    (at + 1) % panes.len()
                } else {
                    (at + panes.len() - 1) % panes.len()
                };
                let open = self.app.settings_ui.nav_open;
                self.settings_select_pane(panes[next]);
                self.app.settings_ui.nav_open = open;
                true
            }
            KeyInput::Enter if searching => {
                let index = self.app.settings_ui.result_index;
                self.settings_activate_result(index);
                true
            }
            KeyInput::Text(text)
                if !text.trim().is_empty() && text.chars().all(|ch| !ch.is_control()) =>
            {
                self.settings_focus_field(SettingsField::Search);
                self.settings_field_key(key);
                true
            }
            _ => false,
        }
    }
}
