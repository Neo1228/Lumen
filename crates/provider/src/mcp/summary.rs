//! One-line `/mcp` status text.

use std::path::Path;

use super::McpConfig;
use super::config::discover_mcp_config_paths_with;
use crate::config::lumen_data_dir;

/// Human-readable MCP configuration summary for the Lumen `/mcp` command.
///
/// One line of `·`-separated facts with no trailing period, matching Lumen's status messages.
///
/// Workspace files count only once trusted; an untrusted one is named in the warnings.
pub fn mcp_config_summary(cwd: &Path) -> String {
    summary_in(&lumen_data_dir(), cwd)
}

pub(super) fn summary_in(data_dir: &Path, cwd: &Path) -> String {
    let paths = discover_mcp_config_paths_with(cwd, Some(data_dir));
    let config = McpConfig::load_in(data_dir, cwd);
    let found: Vec<String> = paths
        .iter()
        .filter(|path| path.is_file())
        .map(|path| path.display().to_string())
        .collect();
    let mut parts: Vec<String> = Vec::new();
    if config.servers.is_empty() {
        parts.push("No servers configured".to_owned());
        if !found.is_empty() {
            parts.push(format!("read config: {}", found.join(", ")));
        }
    } else {
        let servers: Vec<String> = config
            .servers
            .iter()
            .map(|server| {
                if server.args.is_empty() {
                    server.name.clone()
                } else {
                    format!(
                        "{} ({})",
                        server.name,
                        count_noun(server.args.len(), "arg", "args")
                    )
                }
            })
            .collect();
        parts.push(format!(
            "{}: {}",
            count_noun(config.servers.len(), "server", "servers"),
            servers.join(", ")
        ));
        if !found.is_empty() {
            parts.push(format!("config: {}", found.join(", ")));
        }
    }
    if !config.warnings.is_empty() {
        parts.push(format!("warnings: {}", config.warnings.join("; ")));
    }
    if config.servers.is_empty() {
        parts.push(
            "add mcpServers to .lumen/mcp.json, mcp.json, or $LUMEN_HOME/mcp.json".to_owned(),
        );
    } else {
        parts.push(
            "tools are exposed to Lumen Native as mcp__<server>__<tool> and require approval outside Full mode"
                .to_owned(),
        );
    }
    parts.join(" · ")
}

/// "1 server" / "2 servers": natural pluralization without `(s)` hacks.
pub fn count_noun(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}
