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
pub fn tools_hint(bot: &Bot) -> Option<String> {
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
pub fn mcp_hint(bot: &Bot) -> Option<String> {
    if bot.mcp_servers.is_empty() {
        return None;
    }
    Some(format!(
        "MCP servers available to you: {}.",
        bot.mcp_servers.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::BotStore;
    use lumen_core::testutil::TestDir;

    #[test]
    fn home_servers_are_filtered_by_selection_and_workspace_adds_more() {
        let dir = TestDir::new("bot-mcp");
        let store = BotStore::new(dir.join("bots"));
        let mut bots = Vec::new();
        let mut bot = store.create(&mut bots, "Ada", None, 1).expect("create");
        let home = store.home_dir(&bot);
        std::fs::write(
            home.join(home::MCP_FILE),
            r#"{"mcpServers":{"docs":{"command":"docs-mcp","args":["--stdio"]},"db":{"command":"db-mcp"}}}"#,
        )
        .expect("write");
        let cwd = dir.join("proj");
        std::fs::create_dir_all(cwd.join(".lumen")).expect("dir");
        std::fs::write(
            cwd.join(".lumen/mcp.json"),
            r#"{"mcpServers":{"repo":{"command":"repo-mcp"},"docs":{"command":"ignored"}}}"#,
        )
        .expect("write");
        let all = servers_for(&store, &bot, &cwd);
        let mut names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, vec!["db", "docs", "repo"]);
        let docs = all.iter().find(|s| s.name == "docs").expect("docs");
        assert_eq!(docs.command, "docs-mcp");
        bot.mcp_servers = vec!["repo".into()];
        let picked = servers_for(&store, &bot, &cwd);
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].name, "repo");
        bot.tools = vec!["read_file".into(), "run_tests".into()];
        assert!(
            tools_hint(&bot)
                .expect("hint")
                .contains("read_file, run_tests")
        );
        assert!(mcp_hint(&bot).expect("hint").contains("repo"));
    }
}
