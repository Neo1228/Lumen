//! The command table: one place that says which commands and flags exist. `--help`, the shell
//! completions and the argument parser all read it, so they cannot drift apart (a test walks every flag of
//! the table through the real parser).

use std::sync::LazyLock;

use super::invalid_argument;
use crate::error::CliError;

/// A flag of a command. `value` is the placeholder of its argument (`None` for a plain switch).
#[derive(Debug, Clone, Copy)]
pub(super) struct Flag {
    pub(super) long: &'static str,
    pub(super) short: Option<&'static str>,
    pub(super) value: Option<&'static str>,
    pub(super) help: &'static str,
}

/// A (sub)command: `path` is `["ask"]` or `["worktree", "create"]`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Command {
    pub(super) path: &'static [&'static str],
    pub(super) aliases: &'static [&'static str],
    /// Positional arguments as shown in usage (`<prompt>`), empty for none.
    pub(super) positional: &'static str,
    pub(super) flags: &'static [Flag],
    pub(super) summary: &'static str,
}

pub(super) const fn switch(
    long: &'static str,
    short: Option<&'static str>,
    help: &'static str,
) -> Flag {
    Flag {
        long,
        short,
        value: None,
        help,
    }
}

pub(super) const fn valued(
    long: &'static str,
    short: Option<&'static str>,
    value: &'static str,
    help: &'static str,
) -> Flag {
    Flag {
        long,
        short,
        value: Some(value),
        help,
    }
}

const JSON: Flag = switch("--json", None, "Machine-readable output on stdout");
const GLOBAL_JSON: Flag = switch("--json", None, "Machine-readable output on stdout");
const GLOBAL_HELP: Flag = switch("--help", Some("-h"), "Show help for this command");
const WORKSPACE: Flag = valued("--workspace", Some("-w"), "DIR", "Workspace directory");
const REPO: Flag = valued("--repo", None, "PATH", "Repository root");

const BASE_COMMANDS: &[Command] = &[
    Command {
        path: &["status"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "Show provider, model and session summary",
    },
    Command {
        path: &["sessions"],
        aliases: &["ls"],
        positional: "",
        flags: &[JSON],
        summary: "List saved sessions",
    },
    Command {
        path: &["agent"],
        aliases: &[],
        positional: "hooks <on|off|status> | status",
        flags: &[
            JSON,
            valued(
                "--home",
                None,
                "DIR",
                "Home directory holding agent configs",
            ),
        ],
        summary: "Manage agent status hooks and show last agent status",
    },
    Command {
        path: &["sessions", "show"],
        aliases: &[],
        positional: "<id>",
        flags: &[
            valued("--limit", None, "N", "Most recent messages to read"),
            JSON,
        ],
        summary: "Read one session's messages from the running app",
    },
    Command {
        path: &["ask"],
        aliases: &["run", "send"],
        positional: "<prompt>",
        flags: &[
            WORKSPACE,
            switch("--new", None, "Start a new session for this prompt"),
            valued(
                "--approvals",
                None,
                "auto|deny",
                "Tool approvals: deny (default; nothing is asked headlessly) or auto (allow every tool call)",
            ),
            JSON,
        ],
        summary: "Run one prompt headlessly and print the answer",
    },
    Command {
        path: &["session", "send"],
        aliases: &[],
        positional: "<prompt>",
        flags: &[WORKSPACE, JSON],
        summary: "Queue a prompt for the running desktop app",
    },
    Command {
        path: &["file", "open"],
        aliases: &[],
        positional: "<path>",
        flags: &[
            WORKSPACE,
            valued("--line", None, "N", "Line to reveal"),
            valued("--column", None, "N", "Column to reveal"),
            valued("--worktree", None, "REF", "Worktree selector"),
            switch("--focus", None, "Focus the opened tab"),
            JSON,
        ],
        summary: "Open a workspace file as a tab in the desktop app",
    },
    Command {
        path: &["worktree", "list"],
        aliases: &[],
        positional: "",
        flags: &[REPO, JSON],
        summary: "List git worktrees",
    },
    Command {
        path: &["worktree", "create"],
        aliases: &[],
        positional: "",
        flags: &[
            REPO,
            valued("--name", None, "NAME", "Worktree name"),
            valued(
                "--branch",
                None,
                "B",
                "Branch to create (default: the name)",
            ),
            valued("--base", None, "REF", "Start point"),
            switch("--fetch", None, "Fetch the base ref from the remote first"),
            valued(
                "--sparse",
                None,
                "PRESET|PATHS",
                "Sparse-checkout preset name or comma-separated paths",
            ),
            valued("--link", None, "ITEM", "Link an issue or PR (#42 or URL)"),
            valued(
                "--prompt",
                None,
                "TEXT",
                "Prompt to run after creation in order (repeatable)",
            ),
            valued("--setup-script", None, "CMD", "Setup script to run"),
            valued("--setup-timeout", None, "SECONDS", "Setup timeout"),
            switch("--no-setup", None, "Skip hooks and the setup script"),
            JSON,
        ],
        summary: "Create a git worktree next to the repository",
    },
    Command {
        path: &["worktree", "remove"],
        aliases: &[],
        positional: "",
        flags: &[
            REPO,
            valued("--name", None, "NAME", "Worktree name"),
            valued("--path", None, "DIR", "Worktree directory"),
            switch("--delete-branch", None, "Also delete its branch"),
            switch("--force", Some("-f"), "Remove even with local changes"),
            JSON,
        ],
        summary: "Remove a linked git worktree",
    },
    Command {
        path: &["worktree", "sleep"],
        aliases: &[],
        positional: "",
        flags: &[
            REPO,
            valued("--name", None, "NAME", "Worktree name"),
            valued("--path", None, "DIR", "Worktree directory"),
            switch("--wake", None, "Wake a sleeping worktree"),
            JSON,
        ],
        summary: "Sleep a worktree or wake it",
    },
    Command {
        path: &["worktree", "archive"],
        aliases: &[],
        positional: "",
        flags: &[
            REPO,
            valued("--name", None, "NAME", "Worktree name"),
            valued("--path", None, "DIR", "Worktree directory"),
            switch("--restore", None, "Restore an archived worktree"),
            JSON,
        ],
        summary: "Archive a worktree or restore it",
    },
    Command {
        path: &["worktree", "settings"],
        aliases: &[],
        positional: "",
        flags: &[
            REPO,
            valued("--base", None, "REF", "Default base branch"),
            valued("--setup-script", None, "CMD", "Repository setup script"),
            valued("--setup-timeout", None, "SECONDS", "Setup script timeout"),
            valued(
                "--include-globs",
                None,
                "GLOBS",
                "Comma-separated include globs",
            ),
            JSON,
        ],
        summary: "Read or change repository settings in .lumen/repo.json",
    },
    Command {
        path: &["worktree", "trust"],
        aliases: &[],
        positional: "",
        flags: &[
            REPO,
            switch("--hooks", None, "Trust .lumen/hooks.json instead"),
            switch("--untrust", None, "Withdraw the trust grant"),
            JSON,
        ],
        summary: "Trust or untrust repository setup settings",
    },
    Command {
        path: &["remote"],
        aliases: &[],
        positional: "",
        flags: &[
            valued(
                "--bind",
                Some("-b"),
                "ADDR",
                "Listen address (default 127.0.0.1:2222)",
            ),
            WORKSPACE,
            switch(
                "--show-password",
                None,
                "Print the generated login password",
            ),
        ],
        summary: "Serve an SSH session REPL for mobile and server use",
    },
    Command {
        path: &["companion"],
        aliases: &[],
        positional: "",
        flags: &[
            valued(
                "--bind",
                Some("-b"),
                "ADDR",
                "Listen address (default 127.0.0.1:7341)",
            ),
            WORKSPACE,
            switch(
                "--insecure-http",
                None,
                "Force plain HTTP on a non-loopback address (unencrypted; prints a warning)",
            ),
            switch(
                "--tls-proxy",
                None,
                "An HTTPS reverse proxy on loopback ends TLS; the device cookie is Secure",
            ),
        ],
        summary: "Serve the companion web app over HTTP or HTTPS",
    },
    Command {
        path: &["serve"],
        aliases: &[],
        positional: "",
        flags: &[
            valued(
                "--bind",
                Some("-b"),
                "ADDR",
                "Listen address (default 127.0.0.1:7341)",
            ),
            WORKSPACE,
            valued(
                "--approvals",
                None,
                "ask|auto|deny",
                "Tool approvals (default ask: a paired device answers)",
            ),
            switch(
                "--insecure-http",
                None,
                "Force plain HTTP on a non-loopback address (unencrypted; prints a warning)",
            ),
            switch(
                "--tls-proxy",
                None,
                "An HTTPS reverse proxy on loopback ends TLS; the device cookie is Secure",
            ),
            valued(
                "--port",
                None,
                "PORT",
                "Listen port (shorthand for --bind 127.0.0.1:PORT)",
            ),
            valued(
                "--pairing-address",
                None,
                "HOST",
                "Address printed in the pair URL",
            ),
            switch("--allow-public", None, "Allow a public listen address"),
            switch("--refuse-public", None, "Refuse a public listen address"),
            switch("--mobile-pairing", None, "Enable mobile pairing"),
            switch("--no-pairing", None, "Do not print a pairing code"),
            switch(
                "--grant-desktop-control",
                None,
                "Allow paired devices to control the desktop",
            ),
            valued("--project-root", None, "DIR", "Project root directory"),
            valued("--recipe-json", None, "JSON", "Serve recipe JSON"),
            switch(
                "--supervise",
                None,
                "Restart the daemon with backoff after failures",
            ),
            switch("--force", None, "Force a service action"),
            switch("--reclaim-stale-lock", None, "Reclaim a stale serve lock"),
            JSON,
        ],
        summary: "Run the headless daemon: agent runs, queues and the companion web app",
    },
    Command {
        path: &["orchestrate"],
        aliases: &[],
        positional: "<start|run|status|send|inbox|done|...>",
        flags: &[
            JSON,
            valued("--run", None, "ID", "Run id (default: latest)"),
            valued(
                "--goal",
                None,
                "TEXT",
                "Goal to decompose into a task graph",
            ),
            valued("--repo", None, "PATH", "Repository for per-task worktrees"),
            valued("--plan", None, "FILE", "Task-graph JSON file"),
            valued("--agent", None, "ID", "Agent for inbox or task override"),
            valued(
                "--to",
                None,
                "ID",
                "Message recipient task id, coordinator or *",
            ),
            valued("--from", None, "ID", "Message sender"),
            valued("--task", None, "ID", "Task id"),
            valued("--status", None, "ok|failed", "Task result status"),
            valued("--summary", None, "TEXT", "Task result summary"),
            valued("--subject", None, "TEXT", "Message subject"),
            valued("--body", None, "TEXT", "Message or task body"),
            switch("--approve", None, "Approve a review gate"),
            switch("--reject", None, "Reject a review gate"),
            switch("--peek", None, "Read inbox without marking messages read"),
            switch("--wait", None, "Drive until the run finishes"),
            valued("--timeout", None, "SECONDS", "Wait timeout"),
        ],
        summary: "Run and coordinate multi-agent task graphs",
    },
    Command {
        path: &["plugin", "new"],
        aliases: &[],
        positional: "<id>",
        flags: &[
            valued(
                "--profile",
                None,
                "data|declarative|mcp|command",
                "Execution profile (default declarative)",
            ),
            valued(
                "--dir",
                None,
                "DIR",
                "Parent folder (default the current folder)",
            ),
            JSON,
        ],
        summary: "Create a plugin folder from a template",
    },
    Command {
        path: &["plugin", "validate"],
        aliases: &[],
        positional: "[folder]",
        flags: &[JSON],
        summary: "Check a plugin's manifest and every file it names",
    },
    Command {
        path: &["plugin", "pack"],
        aliases: &[],
        positional: "[folder]",
        flags: &[
            valued(
                "--out",
                None,
                "DIR",
                "Output folder (default <folder>/dist)",
            ),
            JSON,
        ],
        summary: "Pack a plugin into a deterministic .lumenplugin archive",
    },
    Command {
        path: &["plugin", "install"],
        aliases: &[],
        positional: "<git URL|folder|zip>",
        flags: &[JSON],
        summary: "Install a plugin from a git URL, a folder or an archive",
    },
    Command {
        path: &["plugin", "list"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List plugins and their state",
    },
    Command {
        path: &["plugin", "inspect"],
        aliases: &[],
        positional: "<id>",
        flags: &[JSON],
        summary: "Show a plugin's permissions, contributions and origin",
    },
    Command {
        path: &["plugin", "trust"],
        aliases: &[],
        positional: "<id>",
        flags: &[switch(
            "--yes",
            None,
            "Consent to everything the plugin asks for",
        )],
        summary: "Review and grant a plugin's permissions",
    },
    Command {
        path: &["plugin", "untrust"],
        aliases: &[],
        positional: "<id>",
        flags: &[],
        summary: "Withdraw consent from a plugin",
    },
    Command {
        path: &["plugin", "enable"],
        aliases: &[],
        positional: "<id>",
        flags: &[],
        summary: "Enable a plugin",
    },
    Command {
        path: &["plugin", "disable"],
        aliases: &[],
        positional: "<id>",
        flags: &[],
        summary: "Disable a plugin",
    },
    Command {
        path: &["plugin", "update"],
        aliases: &[],
        positional: "[id]",
        flags: &[
            switch("--check", None, "Only report whether an update exists"),
            JSON,
        ],
        summary: "Update installed plugins from where they came from",
    },
    Command {
        path: &["plugin", "uninstall"],
        aliases: &[],
        positional: "<id>",
        flags: &[switch(
            "--keep-data",
            None,
            "Keep the plugin's stored data and secrets",
        )],
        summary: "Remove an installed plugin",
    },
    Command {
        path: &["plugin", "audit"],
        aliases: &[],
        positional: "[id]",
        flags: &[
            valued("--limit", None, "N", "Entries to show (default 50)"),
            JSON,
        ],
        summary: "Show the plugin capability audit log",
    },
    Command {
        path: &["plugin", "logs"],
        aliases: &[],
        positional: "<id>",
        flags: &[],
        summary: "Show a plugin's log",
    },
    Command {
        path: &["plugin", "catalog"],
        aliases: &[],
        positional: "<list|add|remove|search|install|sign> [args]",
        flags: &[
            valued(
                "--key",
                None,
                "HEX",
                "Ed25519 public key the catalog must be signed with",
            ),
            valued("--catalog", None, "NAME", "Use one catalog only"),
            valued(
                "--seed",
                None,
                "HEX",
                "Signing seed (sign): 64 hex characters",
            ),
            valued(
                "--out",
                None,
                "FILE",
                "Output file (sign; default replaces the index)",
            ),
            JSON,
        ],
        summary: "Browse, search and install from plugin catalogs; sign an index",
    },
    Command {
        path: &["plugin", "schema"],
        aliases: &[],
        positional: "",
        flags: &[],
        summary: "Print the manifest JSON Schema",
    },
    Command {
        path: &["plugin", "api"],
        aliases: &[],
        positional: "",
        flags: &[],
        summary: "Print the host API methods, capabilities and versions",
    },
    Command {
        path: &["ipc", "status"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "Show whether the app's control endpoint is running",
    },
    Command {
        path: &["ipc", "issue"],
        aliases: &[],
        positional: "",
        flags: &[
            valued("--label", None, "NAME", "What the token is for"),
            valued(
                "--caps",
                None,
                "LIST",
                "Comma-separated capabilities: read, open, prompt, approve, workspaces, notes, browser, orchestrate, admin",
            ),
            valued("--ttl", None, "SECONDS", "Expire the token after this long"),
            JSON,
        ],
        summary: "Issue a scoped control token (secret shown once)",
    },
    Command {
        path: &["ipc", "tokens"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List scoped control tokens",
    },
    Command {
        path: &["ipc", "revoke"],
        aliases: &[],
        positional: "<token-id>",
        flags: &[JSON],
        summary: "Revoke a scoped control token",
    },
    Command {
        path: &["ipc", "rotate"],
        aliases: &[],
        positional: "",
        flags: &[],
        summary: "Replace the master control token",
    },
    Command {
        path: &["workspaces"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List workspaces of the running app",
    },
    Command {
        path: &["approvals"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List tool requests waiting for approval",
    },
    Command {
        path: &["approvals", "approve"],
        aliases: &[],
        positional: "<id>",
        flags: &[JSON],
        summary: "Approve one pending tool request",
    },
    Command {
        path: &["approvals", "deny"],
        aliases: &[],
        positional: "<id>",
        flags: &[JSON],
        summary: "Deny one pending tool request",
    },
    Command {
        path: &["open"],
        aliases: &[],
        positional: "<path>...",
        flags: &[JSON],
        summary: "Open files or folders in the running app",
    },
    Command {
        path: &["window", "list"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List open Lumen windows",
    },
    Command {
        path: &["window", "focus"],
        aliases: &[],
        positional: "<window>",
        flags: &[JSON],
        summary: "Focus an open window by id, workspace path or title",
    },
    Command {
        path: &["project", "list"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List durable projects and their member repos",
    },
    Command {
        path: &["notes", "list"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List the current workspace's notes",
    },
    Command {
        path: &["notes", "add"],
        aliases: &[],
        positional: "<text>",
        flags: &[JSON],
        summary: "Append a note to the current workspace",
    },
    Command {
        path: &["runs"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "Show running agents, queued prompts and busy state",
    },
    Command {
        path: &["browser", "tabs"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "List tabs of the in-app browser",
    },
    Command {
        path: &["browser", "navigate"],
        aliases: &[],
        positional: "<url>",
        flags: &[JSON],
        summary: "Navigate the in-app browser to an http(s) URL",
    },
    Command {
        path: &["open-url"],
        aliases: &[],
        positional: "<url>",
        flags: &[
            valued(
                "--url",
                None,
                "URL",
                "http(s) URL to open in the in-app browser",
            ),
            JSON,
        ],
        summary: "Open an http(s) URL in the running app's browser",
    },
    Command {
        path: &["quit"],
        aliases: &[],
        positional: "",
        flags: &[JSON],
        summary: "Ask the running app to quit",
    },
    Command {
        path: &["mcp", "serve"],
        aliases: &[],
        positional: "",
        flags: &[valued(
            "--caps",
            None,
            "LIST",
            "Capabilities to expose as tools (default: read)",
        )],
        summary: "Serve Lumen to other agents as an MCP server on stdio",
    },
    Command {
        path: &["update", "check"],
        aliases: &[],
        positional: "",
        flags: &[
            valued("--channel", None, "stable|beta", "Release channel to check"),
            valued("--url", None, "URL", "Release feed to check"),
            JSON,
        ],
        summary: "Check for a newer Lumen release",
    },
    Command {
        path: &["update", "keygen"],
        aliases: &[],
        positional: "",
        flags: &[valued(
            "--out",
            None,
            "DIR",
            "Directory for the new signing key",
        )],
        summary: "Create a release-signing key pair",
    },
    Command {
        path: &["update", "sign"],
        aliases: &[],
        positional: "<file>",
        flags: &[
            valued("--key", None, "FILE", "Signing key file"),
            valued("--comment", None, "TEXT", "Trusted comment"),
        ],
        summary: "Sign a release file (writes <file>.minisig)",
    },
    Command {
        path: &["update", "verify"],
        aliases: &[],
        positional: "<file>",
        flags: &[
            valued("--pub", None, "FILE", "Public key file"),
            valued("--sig", None, "FILE", "Signature file"),
        ],
        summary: "Verify a release file's signature",
    },
    Command {
        path: &["telemetry"],
        aliases: &[],
        positional: "[status|log|preview|delete|endpoint <url>]",
        flags: &[JSON],
        summary: "Inspect or delete the local telemetry log",
    },
    Command {
        path: &["crash"],
        aliases: &[],
        positional: "[list|show <id>|delete [id]|endpoint <url>]",
        flags: &[JSON],
        summary: "Inspect, delete or configure local crash reports",
    },
    Command {
        path: &["completions"],
        aliases: &[],
        positional: "<bash|zsh|fish>",
        flags: &[],
        summary: "Print a shell completion script",
    },
    Command {
        path: &["version"],
        aliases: &["--version", "-V"],
        positional: "",
        flags: &[],
        summary: "Show the version",
    },
    Command {
        path: &["help"],
        aliases: &["--help", "-h"],
        positional: "",
        flags: &[],
        summary: "Show this help",
    },
];

/// The full table: the base rows plus the additional reference-compatible command groups.
pub(super) static COMMANDS: LazyLock<Vec<Command>> = LazyLock::new(|| {
    let mut all = BASE_COMMANDS.to_vec();
    all.extend_from_slice(super::spec_more::EXTRA_COMMANDS);
    all
});

impl Command {
    pub(super) fn name(&self) -> String {
        self.path.join(" ")
    }

    pub(super) fn usage(&self) -> String {
        let mut out = self.name();
        for flag in self.flags {
            let spelling = flag.long;
            match flag.value {
                Some(value) => out.push_str(&format!(" [{spelling} {value}]")),
                None => out.push_str(&format!(" [{spelling}]")),
            }
        }
        if !self.positional.is_empty() {
            out.push(' ');
            out.push_str(self.positional);
        }
        out
    }

    fn flag(&self, spelling: &str) -> Option<&Flag> {
        self.flags
            .iter()
            .find(|flag| flag.long == spelling || flag.short == Some(spelling))
    }
}

/// The command whose path starts `args` (longest match), and how many words it used.
pub(super) fn find(args: &[String]) -> Option<(&'static Command, usize)> {
    COMMANDS
        .iter()
        .filter_map(|command| {
            let words = command.path.len();
            let names_it =
                args.len() >= words && command.path.iter().zip(args).all(|(want, got)| want == got);
            let alias = words == 1
                && args
                    .first()
                    .is_some_and(|got| command.aliases.contains(&got.as_str()));
            (names_it || alias).then_some((command, if alias { 1 } else { words }))
        })
        .max_by_key(|(_, used)| *used)
}

/// Result of [`parse`].
#[derive(Debug, Default)]
pub(super) struct Parsed {
    switches: Vec<&'static str>,
    values: Vec<(&'static str, String)>,
    pub(super) positionals: Vec<String>,
}

impl Parsed {
    pub(super) fn has(&self, long: &str) -> bool {
        self.switches.contains(&long)
    }

    pub(super) fn value(&self, long: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(name, _)| *name == long)
            .map(|(_, value)| value.as_str())
    }

    /// Every value given for a repeatable flag, in order.
    pub(super) fn values(&self, long: &str) -> Vec<&str> {
        self.values
            .iter()
            .filter(|(name, _)| *name == long)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

/// Parse `args` against `command`. `--flag value`, `--flag=value`, short forms, and `--` (everything after
/// it is positional, even when it starts with `-`). `--json` and `--help`/`-h` are global flags accepted by
/// every command. An unknown flag, a flag missing its value and a switch given a value are usage errors
/// (`error: invalid_argument: ...`, exit code 1).
pub(super) fn parse(command: &Command, args: &[String]) -> Result<Parsed, CliError> {
    let mut parsed = Parsed::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        index += 1;
        if arg == "--" {
            parsed.positionals.extend(args[index..].iter().cloned());
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            parsed.positionals.push(arg.to_owned());
            continue;
        }
        let (spelling, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg, None),
        };
        let flag = command.flag(spelling).or(match spelling {
            "--json" => Some(&GLOBAL_JSON),
            "--help" | "-h" => Some(&GLOBAL_HELP),
            _ => None,
        });
        let Some(flag) = flag else {
            let mut valid: Vec<&str> = command
                .flags
                .iter()
                .map(|flag| flag.long)
                .chain(["--json", "--help"])
                .collect();
            valid.sort_unstable();
            valid.dedup();
            let suggestion = nearest(spelling, valid.iter().copied())
                .map(|candidate| format!("; did you mean '{candidate}'?"))
                .unwrap_or_default();
            return Err(invalid_argument(format!(
                "unknown flag '{spelling}' for {} (valid: {}){suggestion} (use `--` before a prompt that starts with '-')",
                command.name(),
                valid.join(", ")
            )));
        };
        match (flag.value, inline) {
            (None, None) => parsed.switches.push(flag.long),
            (None, Some("false")) => {}
            (None, Some(_)) => {
                return Err(invalid_argument(format!("{} takes no value", flag.long)));
            }
            (Some(_), Some(value)) => parsed.values.push((flag.long, value.to_owned())),
            (Some(placeholder), None) => {
                let Some(value) = args.get(index).filter(|next| !next.starts_with("--")) else {
                    return Err(invalid_argument(format!(
                        "{flag} requires {placeholder}",
                        flag = flag.long
                    )));
                };
                index += 1;
                parsed.values.push((flag.long, value.clone()));
            }
        }
    }
    Ok(parsed)
}

/// Closest candidate within edit distance 2, or a unique prefix match.
fn nearest<'a>(input: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    for candidate in candidates {
        let distance = edit_distance(input, candidate);
        let prefix = candidate.starts_with(input) || input.starts_with(candidate);
        let same_initial = input
            .chars()
            .next()
            .is_some_and(|first| candidate.chars().next().is_some_and(|other| other == first));
        let limit = if same_initial && input.chars().count() > 2 {
            2
        } else {
            1
        };
        if distance > limit && !prefix {
            continue;
        }
        let score = distance.min(if prefix { 2 } else { 3 });
        if best.is_none_or(|(_, current)| score < current) {
            best = Some((candidate, score));
        }
    }
    best.map(|(candidate, _)| candidate)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let saved = row[j + 1];
            row[j + 1] = if ca == cb {
                previous
            } else {
                1 + previous.min(row[j]).min(row[j + 1])
            };
            previous = saved;
        }
    }
    row[b.len()]
}

/// Suggestions for an unknown command word or path.
pub(super) fn command_suggestion(words: &[String]) -> Option<String> {
    let joined = words.join(" ");
    let names: Vec<String> = COMMANDS
        .iter()
        .filter(|command| command.path.len() >= words.len())
        .map(|command| command.path[..words.len()].join(" "))
        .collect();
    nearest(&joined, names.iter().map(String::as_str)).map(str::to_owned)
}

/// True when `args` asks for help (`--help`/`-h` anywhere after the command).
pub(super) fn wants_help(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--help" || arg == "-h")
}

/// Detailed help for one command (`lumen <cmd> --help`).
pub(super) fn command_help(command: &Command) -> String {
    let mut out = format!(
        "lumen {}\n\nUsage: lumen {}\n\n{}\n",
        command.name(),
        command.usage(),
        command.summary
    );
    out.push_str("\nOptions:\n");
    for flag in command.flags {
        let mut left = String::from(flag.long);
        if let Some(short) = flag.short {
            left = format!("{short}, {left}");
        }
        if let Some(value) = flag.value {
            left.push(' ');
            left.push_str(value);
        }
        out.push_str(&format!("  {left:<28}  {}\n", flag.help));
    }
    if command.flags.iter().all(|flag| flag.long != "--help") {
        out.push_str("  -h, --help                    Show help for this command\n");
    }
    if command.flags.iter().all(|flag| flag.long != "--json") {
        out.push_str("  --json                        Machine-readable output on stdout\n");
    }
    out.push_str("\nNotes:\n  Exit codes: 0 success, 1 failure; `lumen plugin` adds 2 invalid and 3 approval needed.\n");
    out.push_str(&format!("\nExamples:\n  $ lumen {}\n", command.usage()));
    out
}

/// Help for a command group (`lumen mcp --help`): its direct child commands.
pub(super) fn group_help(group: &[String]) -> Option<String> {
    let prefix = group.join(" ");
    let members: Vec<&Command> = COMMANDS
        .iter()
        .filter(|command| {
            command.path.len() > group.len()
                && command
                    .path
                    .iter()
                    .zip(group.iter().map(String::as_str))
                    .all(|(want, got)| *want == got)
        })
        .collect();
    if members.is_empty() {
        return None;
    }
    let mut out =
        format!("lumen {prefix}\n\nUsage: lumen {prefix} <command> [options]\n\nCommands:\n");
    let width = members
        .iter()
        .map(|command| command.path[group.len()..].join(" ").len())
        .max()
        .unwrap_or(0)
        .max(18);
    for command in &members {
        let rest = command.path[group.len()..].join(" ");
        out.push_str(&format!("  {rest:<width$}  {}\n", command.summary));
    }
    out.push_str(&format!(
        "\nRun `lumen {prefix} <command> --help` for command-specific usage.\n"
    ));
    Some(out)
}

/// Resolve `lumen help ...` or `lumen <command...> --help` to the right help text.
pub(super) fn resolve_help(words: &[String]) -> Result<String, CliError> {
    if words.is_empty() {
        return Ok(help_text());
    }
    if let Some((command, used)) = find(words) {
        if used == words.len() {
            return Ok(command_help(command));
        }
        if let Some(help) = group_help(&words[..used]) {
            return Ok(help);
        }
        return Ok(command_help(command));
    }
    if let Some(help) = group_help(words) {
        return Ok(help);
    }
    // A group prefix that names a valid group with children but no exact command.
    let prefix: Vec<&str> = words.iter().map(String::as_str).collect();
    let known = COMMANDS
        .iter()
        .any(|command| command.path.starts_with(&prefix));
    if known {
        return Ok(help_text_for_unknown(&words.join(" ")));
    }
    let suggestion = command_suggestion(words)
        .map(|name| format!(" Did you mean '{name}'?"))
        .unwrap_or_default();
    Err(invalid_argument(format!(
        "unknown command '{joined}'.{suggestion} Try: lumen help",
        joined = words.join(" ")
    )))
}

fn help_text_for_unknown(path: &str) -> String {
    format!(
        "Unknown command: {path}. Try: lumen help\n\n{}",
        help_text()
    )
}

/// Categories used by the root help, matching the reference's Startup/Diagnostics/Agent/Common layout.
fn category(top: &str) -> &'static str {
    match top {
        "status" | "sessions" | "ls" | "open" | "open-url" | "quit" | "window" | "tab"
        | "project" | "workspaces" | "notes" | "runs" | "version" | "help" | "completions" => {
            "Startup"
        }
        "ipc" | "mcp" | "telemetry" | "crash" | "diagnostics" | "terminal-daemon" | "serve"
        | "remote" | "companion" | "environment" | "host" | "vm" | "update" => "Diagnostics",
        "ask" | "run" | "send" | "agent" | "session" | "orchestrate" | "orchestration" | "bot"
        | "automations" | "skills" | "artifacts" | "computer" | "emulator" | "linear" | "jira"
        | "slack" | "google" | "gmail" | "calendar" | "drive" | "docs" | "sheets" | "contacts"
        | "repo" | "worktree" | "reference" | "webhooks" | "account" | "auth" | "pair"
        | "profile" => "Agent Discovery",
        _ => "Common Commands",
    }
}

/// Usage text for `lumen help`: categorized, every command name listed once.
pub(super) fn help_text() -> String {
    let mut out = String::from("Usage: lumen [command] [flags]\n");
    let sections = [
        "Startup",
        "Diagnostics",
        "Agent Discovery",
        "Common Commands",
    ];
    for section in sections {
        out.push_str(&format!("\n{section}:\n"));
        for command in COMMANDS.iter() {
            if category(command.path[0]) != section {
                continue;
            }
            let summary: String = command.summary.chars().take(88).collect();
            out.push_str(&format!(
                "  lumen {:<34}  {}\n",
                command.name(),
                summary.trim_end_matches('.')
            ));
        }
    }
    out.push_str("\nGlobal flags:\n  -h, --help   Show help for a command or group\n  --json       Machine-readable output on stdout\n");
    out.push_str("Aliases: ls = sessions; run, send = ask; -v, --version = version\n");
    out.push_str("Exit codes: 0 success, 1 failure (or the answer was an error); `lumen plugin` uses 2 for invalid and 3 for approval needed\n");
    out.push_str("With --json, output is one document {id, ok, result, _meta}; errors are {id, ok:false, error}\n");
    out.push_str("Without a command, Lumen opens the desktop app\n");
    out.push_str(
        "  lumen <path|folder> opens it in the desktop window (folders become workspaces)\n",
    );
    out.push_str("  lumen \"lumen://open?path=...&line=N\" opens a file at a line; forwards to a running window\n");
    out
}

/// A completion script for `shell` (`bash`, `zsh` or `fish`), generated from [`COMMANDS`].
pub(super) fn completions(shell: &str) -> Result<String, CliError> {
    let top: Vec<&str> = {
        let mut words: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| !command.path.is_empty())
            .flat_map(|command| {
                let rest: &[&str] = if command.path.len() == 1 {
                    command.aliases
                } else {
                    &[]
                };
                std::iter::once(command.path[0]).chain(rest.iter().copied())
            })
            .filter(|word| !word.starts_with('-'))
            .collect();
        words.sort_unstable();
        words.dedup();
        words
    };
    let parents: Vec<&str> = {
        let mut list: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| command.path.len() >= 2)
            .map(|command| command.path[0])
            .collect();
        list.sort_unstable();
        list.dedup();
        list
    };
    let subs = |parent: &str| -> Vec<&'static str> {
        let mut list: Vec<&'static str> = COMMANDS
            .iter()
            .filter(|command| command.path.len() == 2 && command.path[0] == parent)
            .map(|command| command.path[1])
            .collect();
        list.sort_unstable();
        list.dedup();
        list
    };
    let flags_of = |command: &Command| -> Vec<String> {
        let mut out: Vec<String> = command
            .flags
            .iter()
            .flat_map(|flag| std::iter::once(flag.long).chain(flag.short))
            .map(str::to_owned)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    match shell {
        "bash" => {
            let mut out = String::from(
                "# bash completion for lumen (generated: lumen completions bash)\n_lumen() {\n    local cur=\"${COMP_WORDS[COMP_CWORD]}\" cmd=\"${COMP_WORDS[1]}\" sub=\"${COMP_WORDS[2]}\"\n    if [ \"$COMP_CWORD\" -eq 1 ]; then\n",
            );
            out.push_str(&format!(
                "        COMPREPLY=($(compgen -W \"{}\" -- \"$cur\"))\n        return\n    fi\n",
                top.join(" ")
            ));
            out.push_str("    case \"$cmd $sub\" in\n");
            for command in COMMANDS.iter().filter(|c| c.path.len() == 2) {
                out.push_str(&format!(
                    "        \"{} {}\") COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;\n",
                    command.path[0],
                    command.path[1],
                    flags_of(command).join(" ")
                ));
            }
            out.push_str("    esac\n    case \"$cmd\" in\n");
            for command in COMMANDS.iter().filter(|c| c.path.len() == 1) {
                let mut names: Vec<&str> = command
                    .path
                    .iter()
                    .chain(command.aliases)
                    .copied()
                    .collect();
                names.sort_unstable();
                names.dedup();
                let words = if command.path[0] == "completions" {
                    "bash zsh fish".to_owned()
                } else {
                    flags_of(command).join(" ")
                };
                out.push_str(&format!(
                    "        {}) COMPREPLY=($(compgen -W \"{words}\" -- \"$cur\")) ;;\n",
                    names.join("|")
                ));
            }
            for parent in &parents {
                if subs(parent).is_empty() {
                    continue;
                }
                out.push_str(&format!(
                    "        {parent}) [ \"$COMP_CWORD\" -eq 2 ] && COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;\n",
                    subs(parent).join(" ")
                ));
            }
            out.push_str("    esac\n    case \"$cmd $sub\" in\n");
            for command in COMMANDS.iter().filter(|c| c.path.len() > 2) {
                out.push_str(&format!(
                    "        \"{}\") COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;\n",
                    command.name(),
                    flags_of(command).join(" ")
                ));
            }
            out.push_str("    esac\n}\ncomplete -F _lumen lumen\n");
            Ok(out)
        }
        "zsh" => {
            let mut out = String::from(
                "#compdef lumen\n# zsh completion for lumen (generated: lumen completions zsh)\n_lumen() {\n    local -a commands\n    commands=(\n",
            );
            for command in COMMANDS.iter().filter(|c| c.path.len() == 1) {
                out.push_str(&format!(
                    "        '{}:{}'\n",
                    command.path[0],
                    command.summary.replace('\'', "")
                ));
            }
            for parent in &parents {
                out.push_str(&format!("        '{parent}:{parent} commands'\n"));
            }
            out.push_str("    )\n    if (( CURRENT == 2 )); then _describe 'command' commands; return; fi\n    case \"${words[2]}${words[3]:+ ${words[3]}}\" in\n");
            for command in COMMANDS.iter().filter(|c| !c.flags.is_empty()) {
                out.push_str(&format!(
                    "        \"{}\"*) compadd -- {} ;;\n",
                    command.name(),
                    flags_of(command).join(" ")
                ));
            }
            for parent in &parents {
                out.push_str(&format!(
                    "        {parent}) compadd -- {} ;;\n",
                    subs(parent).join(" ")
                ));
            }
            out.push_str("    esac\n}\n_lumen \"$@\"\n");
            Ok(out)
        }
        "fish" => {
            let mut out = String::from(
                "# fish completion for lumen (generated: lumen completions fish)\ncomplete -c lumen -f\n",
            );
            for command in COMMANDS.iter().filter(|c| c.path.len() == 1) {
                out.push_str(&format!(
                    "complete -c lumen -n '__fish_use_subcommand' -a '{}' -d '{}'\n",
                    command.path[0],
                    command.summary.replace('\'', "")
                ));
            }
            for parent in &parents {
                if !COMMANDS
                    .iter()
                    .any(|c| c.path.len() == 1 && c.path[0] == *parent)
                {
                    out.push_str(&format!(
                        "complete -c lumen -n '__fish_use_subcommand' -a '{parent}' -d '{parent} commands'\n"
                    ));
                }
                for sub in subs(parent) {
                    out.push_str(&format!("complete -c lumen -n '__fish_seen_subcommand_from {parent}; and not __fish_seen_subcommand_from {}' -a '{sub}'\n", subs(parent).join(" ")));
                }
            }
            for command in COMMANDS.iter().filter(|c| !c.flags.is_empty()) {
                let seen = command.path.join("; and __fish_seen_subcommand_from ");
                for flag in command.flags {
                    let long = flag.long.trim_start_matches("--");
                    let short = flag
                        .short
                        .map(|s| format!(" -s {}", s.trim_start_matches('-')))
                        .unwrap_or_default();
                    let takes = if flag.value.is_some() { " -r" } else { "" };
                    out.push_str(&format!(
                        "complete -c lumen -n '__fish_seen_subcommand_from {seen}' -l {long}{short}{takes} -d '{}'\n",
                        flag.help.replace('\'', "")
                    ));
                }
            }
            Ok(out)
        }
        other => Err(invalid_argument(format!(
            "unknown shell '{other}' (expected bash, zsh or fish)"
        ))),
    }
}
