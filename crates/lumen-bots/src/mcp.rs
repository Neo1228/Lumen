//! Per-bot tools and MCP servers: the bot's home `mcp.json` and the workspace file are read,
//! selected servers are passed to the provider, and the allowed tool names shape the prompt.

use std::path::Path;

use lumen_provider::{McpServerConfig, parse_mcp_config};

use crate::home;
use crate::model::Bot;
use crate::store::BotStore;

fn servers_in_file(path: &Path) -> Vec<McpServerConfig> {
    std::fs::read_to_string(path)
        .map(|text| parse_mcp_config(&text).servers)
        .unwrap_or_default()
}

/// MCP servers available to `bot`: the home `mcp.json` first, then the workspace files. When
/// `bot.mcp_servers` names servers, only those are kept; an empty list keeps every configured
/// server.
#[must_use]
pub fn servers_for(store: &BotStore, bot: &Bot, cwd: &Path) -> Vec<McpServerConfig> {
    let home_file = store.home_dir(bot).join(home::MCP_FILE);
    let mut servers: Vec<McpServerConfig> = Vec::new();
    let mut push = |list: Vec<McpServerConfig>| {
        for server in list {
            if !servers.iter().any(|known| known.name == server.name) {
                servers.push(server);
            }
        }
    };
    push(servers_in_file(&home_file));
    if cwd != store.home_dir(bot) {
        push(servers_in_file(&cwd.join(".lumen").join("mcp.json")));
        push(servers_in_file(&cwd.join("mcp.json")));
    }
    if bot.mcp_servers.is_empty() {
        return servers;
    }
    servers
        .into_iter()
        .filter(|server| bot.mcp_servers.iter().any(|name| name == &server.name))
        .collect()
}

/// The tools line added to the bot's system prompt when it allows only some tools.
#[must_use]
pub(crate) fn tools_hint(bot: &Bot) -> Option<String> {
    if bot.tools.is_empty() {
        return None;
    }
    Some(format!(
        "Use only these tools: {}. If a task needs another tool, say so instead of using it.",
        bot.tools.join(", ")
    ))
}

/// The MCP line added to the system prompt when servers are selected.
#[must_use]
pub(crate) fn mcp_hint(bot: &Bot) -> Option<String> {
    if bot.mcp_servers.is_empty() {
        return None;
    }
    Some(format!(
        "MCP servers available to you: {}.",
        bot.mcp_servers.join(", ")
    ))
}

#[cfg(test)]
mod tests {}
