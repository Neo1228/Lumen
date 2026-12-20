//! SettingsB: searchable settings rows. See [`super`] for the format.
//!
//! Only the SettingsB owner edits this file. Add rows such as
//! `entry(P::General, "my-row", "My setting", "extra search words"),`.

use super::super::nav::{SettingsEntry, SettingsPane as P, entry};

pub(super) const ENTRIES: &[SettingsEntry] = &[
    entry(
        P::Git,
        "git-update-local-base",
        "Update the local base branch",
        "base branch fast forward local main",
    ),
    entry(
        P::Git,
        "git-branch-prefix-mode",
        "Branch prefix",
        "branch naming git username custom prefix",
    ),
    entry(
        P::Git,
        "git-jira-case",
        "Jira issue key case",
        "jira issue key uppercase lowercase branch naming",
    ),
    entry(
        P::Git,
        "git-auto-rename",
        "Automatically rename branches and worktrees",
        "rename branch worktree auto llm",
    ),
    entry(
        P::Git,
        "git-branch-template",
        "Branch name pattern",
        "branch naming template pattern",
    ),
    entry(
        P::Git,
        "git-group-order",
        "Source control group order",
        "source control changes staged order",
    ),
    entry(
        P::Git,
        "git-compare-base",
        "Default comparison base",
        "compare base upstream default branch",
    ),
    entry(
        P::Git,
        "git-delete-branch",
        "Delete branch on workspace removal",
        "delete branch worktree removal git",
    ),
    entry(
        P::Git,
        "git-pr-draft",
        "Draft by default",
        "pull request pr draft",
    ),
    entry(
        P::Git,
        "git-commit-prompt",
        "Commit message prompt",
        "commit message prompt template",
    ),
    entry(
        P::Browser,
        "browser-agent-use",
        "Agent browser use",
        "browser agent use skill cookies",
    ),
    entry(
        P::Browser,
        "browser-zoom",
        "Default zoom",
        "zoom scale browser page",
    ),
    entry(
        P::Browser,
        "browser-memory-saver",
        "Memory Saver",
        "memory saver tabs unload",
    ),
    entry(
        P::Browser,
        "computer-use",
        "Computer use",
        "computer use desktop screenshot control",
    ),
    entry(
        P::Mobile,
        "mobile-connection-mode",
        "Connection mode",
        "mobile anywhere local relay",
    ),
    entry(
        P::Mobile,
        "mobile-network-interface",
        "Network interface",
        "mobile network interface address wifi lan tailscale",
    ),
    entry(
        P::Mobile,
        "mobile-machine-name",
        "Machine name",
        "mobile machine name hostname",
    ),
    entry(
        P::Mobile,
        "mobile-pair",
        "Pair a phone",
        "mobile pair qr code phone",
    ),
    entry(
        P::Remote,
        "remote-ssh-config",
        "Import from SSH config",
        "ssh config sync hosts",
    ),
    entry(
        P::Privacy,
        "privacy-diagnostics",
        "Diagnostics",
        "diagnostics report bundle create",
    ),
    entry(
        P::Privacy,
        "privacy-details",
        "Show details",
        "privacy secrets paths environment variables details",
    ),
    entry(
        P::Experimental,
        "flag-pet",
        "Pet",
        "experimental pet mascot sidekick",
    ),
    entry(
        P::Experimental,
        "flag-hibernate",
        "Put idle agents to sleep",
        "experimental hibernate idle agents sleep",
    ),
    entry(
        P::Experimental,
        "flag-app-rail",
        "App rail",
        "experimental app rail navigation",
    ),
    entry(
        P::Experimental,
        "flag-activity-center",
        "Activity Center",
        "experimental activity center inbox",
    ),
    entry(
        P::Experimental,
        "flag-orchestration-panel",
        "Orchestration panel",
        "experimental orchestration panel",
    ),
    entry(
        P::Skills,
        "share-allow",
        "Allow agents and the Lumen CLI to publish skill links",
        "skills share publish unlisted link",
    ),
    entry(
        P::Artifacts,
        "share-artifact-show-button",
        "Show artifacts button",
        "artifacts show button sidebar",
    ),
    entry(
        P::Orchestration,
        "orchestration-depth",
        "Worker nesting limit",
        "orchestration worker nesting depth limit",
    ),
    entry(
        P::About,
        "update-check",
        "Check for updates",
        "update channel version about",
    ),
];
