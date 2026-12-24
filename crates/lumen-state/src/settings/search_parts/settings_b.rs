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
        P::Repository,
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
        P::Repository,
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
        "git-pr-use-template",
        "Use review template when available",
        "pull request template hosted review",
    ),
    entry(
        P::Git,
        "git-pr-open-after",
        "Open hosted review after creation",
        "pull request open browser hosted review",
    ),
    entry(
        P::Git,
        "git-ai-enabled",
        "Show Source Control AI actions",
        "source control ai recipes commit pull request",
    ),
    entry(
        P::Git,
        "git-pr-refresh",
        "PR Updates",
        "pull request refresh cadence automatic manual",
    ),
    entry(
        P::Git,
        "git-github-budget",
        "GitHub API budget",
        "github rate limit rest graphql search",
    ),
    entry(
        P::Git,
        "git-gitlab-budget",
        "GitLab API budget",
        "gitlab rate limit rest",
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
        "browser-session-cookies",
        "Session & cookies",
        "browser profiles cookies import session",
    ),
    entry(
        P::Browser,
        "computer-use",
        "Computer use",
        "computer use desktop screenshot control",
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
        P::Mobile,
        "mobile-emulator-default",
        "Default emulator device",
        "emulator device default simulator udid",
    ),
    entry(
        P::Mobile,
        "mobile-emulator-availability",
        "Emulator availability",
        "emulator availability xcode simctl serve-sim",
    ),
    entry(
        P::Mobile,
        "mobile-emulator-agent",
        "Agent CLI control",
        "emulator cli control agent commands",
    ),
    entry(
        P::Remote,
        "remote-ssh-config",
        "Import from SSH config",
        "ssh config sync hosts",
    ),
    entry(
        P::Repository,
        "repo-hidden",
        "Hide from sidebar",
        "hide project sidebar repository",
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
        P::Advanced,
        "flag-pet",
        "Pet",
        "experimental pet mascot sidekick",
    ),
    entry(
        P::Advanced,
        "flag-hibernate",
        "Put idle agents to sleep",
        "experimental hibernate idle agents sleep",
    ),
    entry(
        P::Advanced,
        "flag-app-rail",
        "App rail",
        "experimental app rail navigation",
    ),
    entry(
        P::Advanced,
        "flag-activity-center",
        "Activity Center",
        "experimental activity center inbox",
    ),
    entry(
        P::Sharing,
        "share-allow",
        "Allow agents and the Lumen CLI to publish skill links",
        "skills share publish unlisted link",
    ),
    entry(
        P::Sharing,
        "share-show-button",
        "Show artifacts button",
        "artifacts show button sidebar",
    ),
    entry(
        P::Agent,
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
