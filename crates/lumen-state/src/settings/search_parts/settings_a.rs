//! SettingsA: searchable settings rows. See [`super`] for the format.
//!
//! Only the SettingsA owner edits this file. Add rows such as
//! `entry(P::General, "my-row", "My setting", "extra search words"),`.

use super::super::nav::{SettingsEntry, SettingsPane as P, entry};

pub(super) const ENTRIES: &[SettingsEntry] = &[
    entry(
        P::General,
        "confirm-close-pinned",
        "Closing a pinned tab",
        "confirm ask warn unpin",
    ),
    entry(
        P::General,
        "preview-tabs",
        "Preview tabs",
        "single click italic reuse tab",
    ),
    entry(
        P::General,
        "open-in",
        "Open in",
        "apps editor finder ide menu",
    ),
    entry(
        P::General,
        "worktree-sources",
        "Worktrees from other tools",
        "claude code gsd locations external hidden",
    ),
    entry(
        P::Notifications,
        "notify-focused",
        "Mute while focused",
        "banner window focus silent",
    ),
    entry(
        P::Appearance,
        "sidebar-width",
        "Sidebar width",
        "resize narrow wide pixels",
    ),
    entry(
        P::Appearance,
        "titlebar-app-name",
        "App name in title bar",
        "titlebar window header lumen",
    ),
    entry(
        P::Appearance,
        "status-bar",
        "Status bar",
        "bottom footer window bar hide show",
    ),
    entry(
        P::Appearance,
        "terminal-follows-theme",
        "Match terminal palette to app theme",
        "paper midnight light dark",
    ),
    entry(
        P::Editor,
        "auto-save-delay",
        "Auto save delay",
        "debounce pause milliseconds",
    ),
    entry(
        P::Editor,
        "diff-authorship",
        "Line authorship in diffs",
        "agent human written by attribution provenance",
    ),
    entry(
        P::Editor,
        "diff-collapse",
        "Collapse unchanged lines",
        "fold context diff",
    ),
    entry(
        P::Editor,
        "diff-default-view",
        "Default diff view",
        "inline side by side split",
    ),
    entry(
        P::Editor,
        "diff-wrap",
        "Wrap lines in diffs",
        "soft wrap long lines",
    ),
    entry(
        P::Editor,
        "editor-font-family",
        "Editor font family",
        "typeface monospace",
    ),
    entry(
        P::Editor,
        "editor-font-weight",
        "Editor font weight",
        "bold thin 400",
    ),
    entry(
        P::Editor,
        "editor-inline-blame",
        "Inline git blame",
        "author commit annotate",
    ),
    entry(
        P::Editor,
        "editor-ligatures",
        "Editor font ligatures",
        "arrows fira code",
    ),
    entry(
        P::Editor,
        "editor-line-height",
        "Editor line height",
        "spacing leading",
    ),
    entry(
        P::Editor,
        "editor-minimap",
        "Show minimap",
        "overview scrollbar",
    ),
    entry(
        P::Editor,
        "final-newline",
        "Insert final newline",
        "eof end of file save",
    ),
    entry(
        P::Editor,
        "line-endings",
        "Line endings",
        "lf crlf windows eol",
    ),
    entry(
        P::Editor,
        "markdown-default-view",
        "Default Markdown view",
        "preview source split rich",
    ),
    entry(
        P::Editor,
        "trim-trailing",
        "Trim trailing whitespace",
        "spaces tabs save",
    ),
    entry(
        P::Editor,
        "turn-diffs",
        "Changed-files summary",
        "review restore turn files",
    ),
    entry(
        P::Agent,
        "dictation-fillers",
        "Remove filler words",
        "um uh er speech cleanup",
    ),
    entry(
        P::Agent,
        "agents-default",
        "Default agent",
        "claude codex cli auto",
    ),
    entry(
        P::Agent,
        "agents-permission",
        "Terminal agent permissions",
        "ask auto full yolo approve",
    ),
    entry(
        P::Agent,
        "agents-surface",
        "Open agents as",
        "chat terminal tab acp",
    ),
    entry(
        P::Agent,
        "agents-trust",
        "Automatically trust folders",
        "trust prompt claude codex",
    ),
    entry(
        P::Agent,
        "agents-hibernate",
        "Put idle agents to sleep",
        "hibernate suspend idle",
    ),
    entry(
        P::Agent,
        "agents-hibernate-after",
        "Sleep after",
        "hibernate idle minutes",
    ),
    entry(
        P::Agent,
        "agents-update-check",
        "Check for agent updates",
        "release version upgrade",
    ),
    entry(
        P::Agent,
        "agents-status-hooks",
        "Agent status hooks",
        "hook osc dots attention",
    ),
    entry(
        P::Agent,
        "chats-resume",
        "Resume running chats on restart",
        "interrupted cut off retry",
    ),
    entry(
        P::Agent,
        "chats-limit",
        "Continue when usage limits reset",
        "rate limit quota continue",
    ),
    entry(
        P::Accounts,
        "accounts",
        "Provider accounts",
        "profile api key switch",
    ),
    entry(
        P::Accounts,
        "accounts-form",
        "Profile name",
        "new edit save profile base url",
    ),
    entry(
        P::Accounts,
        "accounts-auto-switch",
        "Switch profile when a limit is hit",
        "fallback rate limit",
    ),
];
