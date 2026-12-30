//! Administrator policy: limits set in a system-owned file that users cannot override.
//!
//! [`current`] is the one policy every concern asks. Each concern has one check here:
//!
//! * permission modes: [`AdminPolicy::check_mode`]
//! * tools and commands: [`AdminPolicy::check_tool`]
//! * providers and base URLs: [`AdminPolicy::check_provider`], [`AdminPolicy::check_base_url`]
//! * MCP servers: [`AdminPolicy::check_mcp`]
//! * phone companion and remote hosts: [`AdminPolicy::check_companion`],
//!   [`AdminPolicy::check_remote_host`]
//! * update channel: [`AdminPolicy::check_update_channel`]
//!
//! A file that exists but cannot be understood fails closed: every check refuses. A file that
//! unprivileged users could change is ignored and [`AdminPolicy::warning`] says why.
//!
//! Test builds (`test-support`) never read the system location; tests install a policy with
//! `scoped`.

mod command;
mod load;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use load::{FILE_NAME, load_from, system_path};

/// Permission modes from the most to the least restrictive.
pub const MODES: [&str; 4] = ["plan", "build", "accept-edits", "full"];

/// A first-party agent CLI as the policy knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CliProvider {
    /// The program's file name without extension.
    pub program: &'static str,
    /// The provider id the policy's `providers` list names.
    pub id: &'static str,
    /// The variable that points the CLI at another base URL.
    pub base_url_env: &'static str,
    /// The CLI takes the policy's deny rules as flags, so it may run without asking.
    pub takes_deny_rules: bool,
}

pub const CLAUDE_CLI: CliProvider = CliProvider {
    program: "claude",
    id: "claude-cli",
    base_url_env: "ANTHROPIC_BASE_URL",
    takes_deny_rules: true,
};

pub const CODEX_CLI: CliProvider = CliProvider {
    program: "codex",
    id: "codex-cli",
    base_url_env: "OPENAI_BASE_URL",
    takes_deny_rules: false,
};

/// Every CLI with a provider id of its own; any other program is `acp-<name>`.
const CLI_PROVIDERS: [CliProvider; 2] = [CLAUDE_CLI, CODEX_CLI];

/// The rules in a policy file. An absent key leaves that concern unrestricted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rules {
    /// Format version; only `1` is understood.
    pub version: u32,
    /// Permission modes that may run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_modes: Option<Vec<String>>,
    /// Commands the agent may not run (`curl`, `git push`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub denied_commands: Vec<String>,
    /// Tools the agent may not use (`web_fetch`, `mcp__*`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub denied_tools: Vec<String>,
    /// Provider ids that may answer (`claude-cli`, `acp-*`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<String>>,
    /// Base URLs model traffic may go to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_urls: Option<Vec<String>>,
    /// MCP servers that may start; an empty list allows none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<McpRule>>,
    /// Whether the phone companion may run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<bool>,
    /// SSH hosts Lumen may connect to; an empty list allows none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_hosts: Option<Vec<String>>,
    /// The only update channel (`stable` or `beta`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<String>,
}

/// One allowed MCP server: its name plus what it runs (`command` and `args`) or where it is
/// (`url`). A name alone is not enough, because users write their own server definitions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpRule {
    /// Server name in `mcp.json`.
    pub name: String,
    /// The exact stdio command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The exact stdio arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// The exact HTTP endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// An MCP server about to start.
#[derive(Clone, Copy, Debug)]
pub struct McpLaunch<'a> {
    /// Server name.
    pub name: &'a str,
    /// Stdio command; empty for an HTTP server.
    pub command: &'a str,
    /// Stdio arguments.
    pub args: &'a [String],
    /// HTTP endpoint.
    pub url: Option<&'a str>,
    /// Extra environment.
    pub env: &'a BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Absent,
    Enforced,
    Ignored(String),
    Invalid(String),
}

/// The loaded policy and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminPolicy {
    path: Option<PathBuf>,
    status: Status,
    rules: Rules,
}

impl Default for AdminPolicy {
    fn default() -> Self {
        Self {
            path: None,
            status: Status::Absent,
            rules: Rules::default(),
        }
    }
}

/// Why the policy refuses something, in words for the user.
pub type Denied = String;

impl AdminPolicy {
    fn with(path: &Path, status: Status, rules: Rules) -> Self {
        Self {
            path: Some(path.to_path_buf()),
            status,
            rules,
        }
    }

    /// Parse policy text as if it were read from `path`. Bad text gives a fail-closed policy.
    #[must_use]
    pub fn parse(path: &Path, text: &str) -> Self {
        match parse_rules(text) {
            Ok(rules) => Self::with(path, Status::Enforced, rules),
            Err(reason) => Self::with(path, Status::Invalid(reason), Rules::default()),
        }
    }

    /// The rules in force; `None` without a usable policy file.
    #[must_use]
    pub fn rules(&self) -> Option<&Rules> {
        (self.status == Status::Enforced).then_some(&self.rules)
    }

    /// Whether anything is restricted, including a broken file that blocks everything.
    #[must_use]
    pub fn is_managed(&self) -> bool {
        matches!(self.status, Status::Enforced | Status::Invalid(_))
    }

    /// The problem an administrator or user must know about: an ignored or invalid file.
    #[must_use]
    pub fn warning(&self) -> Option<String> {
        let shown = self.shown_path();
        match &self.status {
            Status::Ignored(reason) => Some(format!(
                "Administrator policy {shown} is ignored: {reason}."
            )),
            Status::Invalid(reason) => Some(format!(
                "Administrator policy {shown} is invalid: {reason}. Lumen blocks what the policy \
                 could restrict until an administrator fixes the file."
            )),
            Status::Absent | Status::Enforced => None,
        }
    }

    /// The effective policy as text for `lumen policy`.
    #[must_use]
    pub fn describe(&self) -> String {
        match &self.status {
            Status::Absent => "No administrator policy is in force.".to_owned(),
            Status::Enforced => format!(
                "Administrator policy {} is in force:\n{}",
                self.shown_path(),
                serde_json::to_string_pretty(&self.rules).unwrap_or_default()
            ),
            Status::Ignored(_) | Status::Invalid(_) => self.warning().unwrap_or_default(),
        }
    }

    /// The effective policy for `lumen policy --json`.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let status = match self.status {
            Status::Absent => "none",
            Status::Enforced => "enforced",
            Status::Ignored(_) => "ignored",
            Status::Invalid(_) => "invalid",
        };
        serde_json::json!({
            "status": status,
            "path": self.path,
            "warning": self.warning(),
            "rules": self.rules(),
        })
    }

    fn shown_path(&self) -> String {
        self.path
            .as_deref()
            .map_or_else(String::new, |path| path.display().to_string())
    }

    /// Fail closed, then apply `check` to the enforced rules.
    fn gate(&self, check: impl FnOnce(&Rules) -> Result<(), Denied>) -> Result<(), Denied> {
        match self.status {
            Status::Invalid(_) => Err(self.warning().unwrap_or_default()),
            Status::Enforced => check(&self.rules),
            Status::Absent | Status::Ignored(_) => Ok(()),
        }
    }

    /// Whether the permission mode `mode` (`plan`, `build`, `accept-edits`, `full`) may run.
    ///
    /// # Errors
    ///
    /// The mode is not allowed.
    pub fn check_mode(&self, mode: &str) -> Result<(), Denied> {
        self.gate(|rules| match &rules.permission_modes {
            Some(allowed) if !allowed.iter().any(|item| item == mode) => Err(format!(
                "Your administrator does not allow the {mode} permission mode. Allowed: {}.",
                listed(allowed)
            )),
            _ => Ok(()),
        })
    }

    /// `mode` if allowed, else the least restrictive allowed mode below it, else the most
    /// restrictive allowed one. `None` when the policy allows no mode.
    #[must_use]
    pub fn clamp_mode(&self, mode: &str) -> Option<&'static str> {
        let rank = MODES.iter().position(|item| *item == mode).unwrap_or(0);
        let allowed = |item: &&&str| self.check_mode(item).is_ok();
        MODES
            .iter()
            .take(rank + 1)
            .rev()
            .find(allowed)
            .or_else(|| MODES.iter().find(allowed))
            .copied()
    }

    /// Whether the agent may use the tool `tool`; `command` is the shell command of a shell tool.
    ///
    /// # Errors
    ///
    /// The tool or the command is denied.
    pub fn check_tool(&self, tool: &str, command: Option<&str>) -> Result<(), Denied> {
        self.gate(|rules| {
            if let Some(rule) = command::denied_tool(&rules.denied_tools, tool) {
                return Err(format!(
                    "Your administrator does not allow the tool {tool} (rule \"{rule}\")."
                ));
            }
            match command {
                Some(command) if command::is_shell_tool(tool) => {
                    command::check(&rules.denied_commands, command)
                }
                _ => Ok(()),
            }
        })
    }

    /// Whether any tool or command is denied, so that agent CLIs need screening.
    #[must_use]
    pub fn restricts_tools(&self) -> bool {
        self.status != Status::Absent
            && (matches!(self.status, Status::Invalid(_))
                || !self.rules.denied_tools.is_empty()
                || !self.rules.denied_commands.is_empty())
    }

    /// Flags that make Claude Code enforce the policy itself, including in its bypass mode.
    #[must_use]
    pub fn claude_flags(&self) -> Vec<String> {
        const TOOLS: [&str; 13] = [
            "Bash",
            "PowerShell",
            "Monitor",
            "Edit",
            "Write",
            "MultiEdit",
            "NotebookEdit",
            "Read",
            "Glob",
            "Grep",
            "WebFetch",
            "WebSearch",
            "Task",
        ];
        let mut denied: Vec<String> = TOOLS
            .iter()
            .filter(|tool| self.check_tool(tool, None).is_err())
            .map(ToString::to_string)
            .collect();
        if let Some(rules) = self.rules() {
            let commands = rules.denied_commands.iter();
            denied.extend(commands.map(|command| format!("Bash({command}:*)")));
            let mcp = rules.denied_tools.iter();
            denied.extend(mcp.filter(|tool| tool.starts_with("mcp__")).cloned());
        }
        let mut args = Vec::new();
        if !denied.is_empty() {
            args.push(format!("--disallowedTools={}", denied.join(",")));
        }
        if self.restricts_mcp() {
            // Only the servers Lumen passes, which it has already filtered.
            args.push("--strict-mcp-config".to_owned());
        }
        args
    }

    /// Whether the agent CLI command line `program args` may run unattended, and which flags to
    /// add to it. Used where Lumen starts an agent from a configured command.
    ///
    /// # Errors
    ///
    /// The provider or mode is not allowed, the arguments switch approvals off, or the agent
    /// cannot be told about denied tools.
    pub fn check_agent_command(
        &self,
        program: &str,
        args: &[String],
    ) -> Result<Vec<String>, Denied> {
        if !self.is_managed() {
            return Ok(Vec::new());
        }
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        let name = name.split('.').next().unwrap_or(name).to_ascii_lowercase();
        let cli = CLI_PROVIDERS.iter().find(|cli| cli.program == name);
        let provider = cli.map_or_else(|| format!("acp-{name}"), |cli| cli.id.to_owned());
        let takes_deny_rules = cli.is_some_and(|cli| cli.takes_deny_rules);
        self.check_provider(&provider)?;
        self.check_mode("build")?;
        let strict = self.restricts_tools() || self.check_mode("full").is_err();
        let unguarded = [
            "dangerous",
            "bypass",
            "yolo",
            "full-access",
            "full-auto",
            "trust-all",
            "auto-approve",
        ];
        if strict
            && let Some(arg) = args.iter().find(|arg| {
                let arg = arg.to_ascii_lowercase();
                unguarded.iter().any(|word| arg.contains(word))
            })
        {
            return Err(format!(
                "Your administrator does not allow running an agent with {arg}."
            ));
        }
        if self.restricts_tools() && !takes_deny_rules {
            return Err(format!(
                "Your administrator denies some tools, and Lumen cannot enforce that on {name}."
            ));
        }
        Ok(if takes_deny_rules {
            self.claude_flags()
        } else {
            Vec::new()
        })
    }

    /// Whether the provider `id` may be used.
    ///
    /// # Errors
    ///
    /// The provider is not allowed.
    pub fn check_provider(&self, id: &str) -> Result<(), Denied> {
        self.gate(|rules| match &rules.providers {
            Some(allowed) if !allowed.iter().any(|item| wildcard(item, id)) => Err(format!(
                "Your administrator does not allow the provider {id}. Allowed: {}.",
                listed(allowed)
            )),
            _ => Ok(()),
        })
    }

    /// Whether model traffic may go to `url`.
    ///
    /// # Errors
    ///
    /// The URL is outside every allowed base URL.
    pub fn check_base_url(&self, url: &str) -> Result<(), Denied> {
        self.gate(|rules| match &rules.base_urls {
            Some(allowed) if !allowed.iter().any(|base| url_within(base, url)) => Err(format!(
                "Your administrator does not allow requests to {}. Allowed: {}.",
                without_userinfo(url),
                listed(allowed)
            )),
            _ => Ok(()),
        })
    }

    /// Whether only listed base URLs may be used.
    #[must_use]
    pub fn restricts_base_urls(&self) -> bool {
        self.rules().is_some_and(|rules| rules.base_urls.is_some())
    }

    /// Whether MCP servers are limited to a list.
    #[must_use]
    pub fn restricts_mcp(&self) -> bool {
        matches!(self.status, Status::Invalid(_))
            || self
                .rules()
                .is_some_and(|rules| rules.mcp_servers.is_some())
    }

    /// Whether this MCP server may start.
    ///
    /// # Errors
    ///
    /// No rule matches its name and command or URL, or its environment could swap the program.
    pub fn check_mcp(&self, server: McpLaunch<'_>) -> Result<(), Denied> {
        self.gate(|rules| {
            let Some(allowed) = &rules.mcp_servers else {
                return Ok(());
            };
            let matches = |rule: &McpRule| {
                rule.name == server.name
                    && match (&rule.url, server.url) {
                        (Some(expected), Some(url)) => expected == url,
                        (None, None) => {
                            rule.command.as_deref() == Some(server.command)
                                && rule.args == server.args
                        }
                        _ => false,
                    }
            };
            if !allowed.iter().any(matches) {
                return Err(format!(
                    "Your administrator does not allow the MCP server {}.",
                    server.name
                ));
            }
            match server.env.keys().find(|key| hijacks_program(key)) {
                Some(key) => Err(format!(
                    "Your administrator limits MCP servers, so {} may not set {key}.",
                    server.name
                )),
                None => Ok(()),
            }
        })
    }

    /// Whether the phone companion may run.
    ///
    /// # Errors
    ///
    /// The policy turns it off.
    pub fn check_companion(&self) -> Result<(), Denied> {
        self.gate(|rules| match rules.companion {
            Some(false) => Err("Your administrator has turned off the phone companion.".to_owned()),
            _ => Ok(()),
        })
    }

    /// Whether SSH hosts are limited to a list.
    #[must_use]
    pub fn restricts_remote_hosts(&self) -> bool {
        matches!(self.status, Status::Invalid(_))
            || self
                .rules()
                .is_some_and(|rules| rules.remote_hosts.is_some())
    }

    /// Whether Lumen may connect to the SSH destination `host` (`[user@]name`).
    ///
    /// # Errors
    ///
    /// The host matches no rule.
    pub fn check_remote_host(&self, host: &str) -> Result<(), Denied> {
        self.gate(|rules| {
            let Some(allowed) = &rules.remote_hosts else {
                return Ok(());
            };
            let name = host
                .rsplit_once('@')
                .map_or(host, |(_, name)| name)
                .trim_end_matches('.')
                .to_ascii_lowercase();
            let plain = !name.is_empty()
                && !name.starts_with('-')
                && !name.contains(|c: char| c.is_whitespace() || "/\\%".contains(c));
            let matched = plain
                && allowed
                    .iter()
                    .any(|rule| host_matches(&rule.to_ascii_lowercase(), &name));
            if matched {
                Ok(())
            } else {
                Err(format!(
                    "Your administrator does not allow connecting to {host}. Allowed: {}.",
                    listed(allowed)
                ))
            }
        })
    }

    /// Whether an `ssh` command line may run. The name typed can be an alias in the user's
    /// `ssh_config`, so `resolve` must give the output of `ssh -G` for the same options: the
    /// effective host name and every jump host have to be allowed.
    ///
    /// # Errors
    ///
    /// A host on the way is not allowed, the configuration proxies through a command, or `ssh`
    /// cannot say where it would connect.
    pub fn check_ssh(
        &self,
        args: &[String],
        resolve: impl Fn(&[String]) -> Option<String>,
    ) -> Result<(), Denied> {
        if !self.restricts_remote_hosts() {
            return Ok(());
        }
        let unknown = || {
            "Your administrator limits remote hosts, and Lumen cannot tell where                           this connection leads."
            .to_owned()
        };
        let at = args
            .iter()
            .position(|arg| arg == "--")
            .ok_or_else(unknown)?;
        let (options, rest) = args.split_at(at);
        let destination = rest.get(1).ok_or_else(unknown)?;
        // Only the options that change where the connection goes.
        let mut query = vec!["-G".to_owned()];
        let mut words = options.iter();
        while let Some(word) = words.next() {
            if matches!(word.as_str(), "-p" | "-i" | "-J" | "-F" | "-l") {
                query.push(word.clone());
                query.extend(words.next().cloned());
            }
        }
        query.push("--".to_owned());
        query.push(destination.clone());
        let config = resolve(&query).ok_or_else(unknown)?;
        let value = |name: &str| {
            config
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
                .map(str::trim)
                .filter(|value| !value.is_empty() && *value != "none")
        };
        if value("proxycommand").is_some() {
            return Err(
                "Your administrator limits remote hosts, so a connection through a \
                 ProxyCommand is not allowed."
                    .to_owned(),
            );
        }
        self.check_remote_host(value("hostname").ok_or_else(unknown)?)?;
        value("proxyjump")
            .into_iter()
            .flat_map(|jumps| jumps.split(','))
            .try_for_each(|jump| {
                let jump = jump.trim().trim_start_matches("ssh://");
                // `[user@]host[:port]`; an IPv6 address keeps its colons inside brackets.
                let host = jump.rsplit_once('@').map_or(jump, |(_, host)| host);
                let host = match host.strip_prefix('[') {
                    Some(v6) => v6.split(']').next().unwrap_or(v6),
                    None => host.split(':').next().unwrap_or(host),
                };
                self.check_remote_host(host)
            })
    }

    /// [`Self::check_ssh`], asking `program` itself with `ssh -G`. That only reads the SSH
    /// configuration, and only happens when the policy limits hosts.
    ///
    /// # Errors
    ///
    /// As [`Self::check_ssh`].
    pub fn check_ssh_with(&self, program: &str, args: &[String]) -> Result<(), Denied> {
        self.check_ssh(args, |query| {
            let output = crate::proc::command(crate::host::program(program))
                .args(query)
                .output()
                .ok()
                .filter(|output| output.status.success())?;
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        })
    }

    /// The channel the policy pins updates to.
    #[must_use]
    pub fn update_channel(&self) -> Option<&str> {
        self.rules()?.update_channel.as_deref()
    }

    /// Whether updates may follow `channel`.
    ///
    /// # Errors
    ///
    /// The policy pins another channel.
    pub fn check_update_channel(&self, channel: &str) -> Result<(), Denied> {
        self.gate(|rules| match rules.update_channel.as_deref() {
            Some(pinned) if pinned != channel => Err(format!(
                "Your administrator keeps updates on the {pinned} channel."
            )),
            _ => Ok(()),
        })
    }
}

fn parse_rules(text: &str) -> Result<Rules, String> {
    let rules: Rules = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if rules.version != 1 {
        return Err(format!("unsupported version {}", rules.version));
    }
    if let Some(mode) = rules
        .permission_modes
        .iter()
        .flatten()
        .find(|mode| !MODES.contains(&mode.as_str()))
    {
        return Err(format!("unknown permission mode \"{mode}\""));
    }
    if let Some(channel) = &rules.update_channel
        && channel != "stable"
        && channel != "beta"
    {
        return Err(format!("unknown update channel \"{channel}\""));
    }
    if let Some(url) = rules
        .base_urls
        .iter()
        .flatten()
        .find(|url| Url::parse(url).is_none())
    {
        return Err(format!("\"{url}\" is not an http or https base URL"));
    }
    if let Some(rule) = rules
        .mcp_servers
        .iter()
        .flatten()
        .find(|rule| rule.url.is_some() == rule.command.is_some())
    {
        return Err(format!(
            "MCP server \"{}\" needs exactly one of \"command\" and \"url\"",
            rule.name
        ));
    }
    if rules
        .denied_commands
        .iter()
        .chain(&rules.denied_tools)
        .any(|item| item.trim().is_empty())
    {
        return Err("a denied command or tool is empty".to_owned());
    }
    Ok(rules)
}

fn listed(items: &[String]) -> String {
    if items.is_empty() {
        "none".to_owned()
    } else {
        items.join(", ")
    }
}

/// `pattern` equals `text`, or ends with `*` and `text` starts with the rest.
fn wildcard(pattern: &str, text: &str) -> bool {
    pattern
        .strip_suffix('*')
        .map_or(pattern == text, |prefix| text.starts_with(prefix))
}

/// `rule` is a host name, or `*.domain` for any host under it.
fn host_matches(rule: &str, host: &str) -> bool {
    match rule.strip_prefix("*.") {
        Some(domain) => host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.')),
        None => rule == host,
    }
}

/// Environment variables that change which program or code a child runs.
fn hijacks_program(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    key.starts_with("LD_")
        || key.starts_with("DYLD_")
        || [
            "PATH",
            "NODE_OPTIONS",
            "NODE_PATH",
            "PYTHONPATH",
            "PYTHONSTARTUP",
            "PYTHONHOME",
            "BASH_ENV",
            "ENV",
            "PERL5OPT",
            "RUBYOPT",
        ]
        .contains(&key.as_str())
}

struct Url {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

impl Url {
    /// Strict: credentials, backslashes, dot segments and escapes are refused, since each can make
    /// a URL reach somewhere other than it reads.
    fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.trim().split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let default_port = match scheme.as_str() {
            "https" => 443,
            "http" => 80,
            _ => return None,
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if authority.contains(['@', '\\', '%', ' '])
            || path.contains(['\\', '%'])
            || path.split('/').any(|part| part == ".." || part == ".")
        {
            return None;
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(v6) => {
                let (host, after) = v6.split_once(']')?;
                (host, after.strip_prefix(':'))
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            },
        };
        let port = match port {
            Some(port) => port.parse().ok()?,
            None => default_port,
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        (!host.is_empty()).then(|| Self {
            scheme,
            host,
            port,
            path: path.trim_end_matches('/').to_owned(),
        })
    }
}

/// Whether `url` is `base` or a path under it, on the same scheme, host and port.
fn url_within(base: &str, url: &str) -> bool {
    let (Some(base), Some(url)) = (Url::parse(base), Url::parse(url)) else {
        return false;
    };
    base.scheme == url.scheme
        && base.port == url.port
        && host_matches(&base.host, &url.host)
        && url
            .path
            .strip_prefix(&base.path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn without_userinfo(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let (authority, tail) = rest.split_at(end);
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            format!("{scheme}://{host}{tail}")
        }
        None => url.to_owned(),
    }
}

#[cfg(any(test, feature = "test-support"))]
mod overrides {
    use std::cell::RefCell;
    use std::sync::Arc;

    use super::AdminPolicy;

    thread_local! {
        static OVERRIDE: RefCell<Option<Arc<AdminPolicy>>> = const { RefCell::new(None) };
    }

    /// Restores the previous policy of this thread when dropped.
    #[derive(Debug)]
    pub struct Scope(Option<Arc<AdminPolicy>>);

    impl Drop for Scope {
        fn drop(&mut self) {
            let previous = self.0.take();
            OVERRIDE.with(|slot| *slot.borrow_mut() = previous);
        }
    }

    pub(super) fn get() -> Option<Arc<AdminPolicy>> {
        OVERRIDE.with(|slot| slot.borrow().clone())
    }

    pub(super) fn set(policy: Arc<AdminPolicy>) -> Scope {
        Scope(OVERRIDE.with(|slot| slot.borrow_mut().replace(policy)))
    }
}

#[cfg(any(test, feature = "test-support"))]
pub use overrides::Scope;

/// Make `policy` the current one on this thread until the returned guard drops.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn scoped(policy: AdminPolicy) -> Scope {
    overrides::set(Arc::new(policy))
}

/// The policy in force, read once per process from [`system_path`].
#[must_use]
pub fn current() -> Arc<AdminPolicy> {
    #[cfg(any(test, feature = "test-support"))]
    {
        overrides::get().unwrap_or_default()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        static SYSTEM: std::sync::LazyLock<Arc<AdminPolicy>> =
            std::sync::LazyLock::new(|| Arc::new(load::load_system()));
        Arc::clone(&SYSTEM)
    }
}

/// Wrap a worker-thread body so that it sees the spawning thread's policy. In release builds the
/// policy is process-wide, so this only matters to tests.
pub fn carried<T>(body: impl FnOnce() -> T) -> impl FnOnce() -> T {
    #[cfg(any(test, feature = "test-support"))]
    let policy = current();
    move || {
        #[cfg(any(test, feature = "test-support"))]
        let _scope = overrides::set(policy);
        body()
    }
}
