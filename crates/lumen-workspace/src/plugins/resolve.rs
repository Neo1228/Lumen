//! Commands, hooks and MCP servers contributed by trusted, enabled plugins.

use super::manifest::normalize_alias;
use super::{Plugin, PluginMcpServer};
use std::collections::HashSet;

/// Resolve a slash alias (user typed "/foo" or "foo") to its command for
/// trusted and enabled plugins only. Unknown aliases return `None`.
pub fn resolve_alias(plugins: &[Plugin], input: &str) -> Option<String> {
    let trimmed = input.trim().trim_start_matches('/').trim();
    let (alias, args) = match trimmed.split_once(char::is_whitespace) {
        Some((alias, rest)) => (normalize_alias(alias), rest.trim()),
        None => (normalize_alias(trimmed), ""),
    };
    if alias.is_empty() {
        return None;
    }
    let mut resolved: Option<&str> = None;
    for plugin in plugins {
        if !plugin.is_active() {
            continue;
        }
        for command in &plugin.manifest.commands {
            if command.alias == alias {
                if resolved.is_some() {
                    return None;
                }
                resolved = Some(command.command.as_str());
            }
        }
    }
    resolved.map(|command| {
        if args.is_empty() {
            command.to_owned()
        } else {
            format!("{command} {args}")
        }
    })
}

/// Hook commands for `event` from trusted and enabled plugins only, in
/// discovery order.
pub fn hook_commands(plugins: &[Plugin], event: &str) -> Vec<String> {
    let event = event.trim();
    let mut commands = Vec::new();
    for plugin in plugins {
        if !plugin.is_active() {
            continue;
        }
        for (name, list) in &plugin.manifest.hooks {
            if name == event {
                commands.extend(list.iter().cloned());
            }
        }
    }
    commands
}

/// Environment variable naming the plugin's own directory for the MCP servers it declares.
const PLUGIN_DIR_ENV: &str = "LUMEN_PLUGIN_DIR";

/// `token` as an absolute path when it names an existing file or directory inside `dir`
/// (a script the plugin ships); `None` for flags, bare program names, missing files and
/// anything that resolves outside `dir`.
fn inside_plugin_dir(dir: &std::path::Path, token: &str) -> Option<String> {
    if token.is_empty() || token.starts_with('-') || std::path::Path::new(token).is_absolute() {
        return None;
    }
    let candidate = std::fs::canonicalize(dir.join(token)).ok()?;
    candidate
        .starts_with(dir)
        .then(|| candidate.to_string_lossy().into_owned())
}

/// Servers run in the workspace, so a plugin's `python3 server.py` would look for the script
/// there: point the command and arguments at the plugin's own files and export its directory.
fn anchor_to_plugin_dir(plugin: &Plugin, server: &mut PluginMcpServer) {
    if server.url.is_some() {
        return;
    }
    let Ok(dir) = std::fs::canonicalize(&plugin.dir) else {
        return;
    };
    // A bare program name (`python3`) is looked up on PATH; only `./run.sh`-style paths move.
    if server.command.contains('/')
        && let Some(resolved) = inside_plugin_dir(&dir, &server.command)
    {
        server.command = resolved;
    }
    for arg in &mut server.args {
        if let Some(resolved) = inside_plugin_dir(&dir, arg) {
            *arg = resolved;
        }
    }
    server.env.push((
        PLUGIN_DIR_ENV.to_owned(),
        dir.to_string_lossy().into_owned(),
    ));
}

/// MCP servers from trusted and enabled plugins only, in discovery order.
pub fn mcp_servers(plugins: &[Plugin]) -> Vec<PluginMcpServer> {
    let mut servers = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    for plugin in plugins {
        if !plugin.is_active() {
            continue;
        }
        let declared = plugin
            .manifest
            .mcp
            .iter()
            .cloned()
            .chain(plugin.v2.iter().flat_map(|v2| {
                v2.manifest
                    .contributes
                    .mcp_servers
                    .iter()
                    .map(super::v2::contrib::McpServer::to_legacy)
            }));
        for mut server in declared {
            anchor_to_plugin_dir(plugin, &mut server);
            if !used.insert(server.name.clone()) {
                let base = format!("{}:{}", plugin.id, server.name);
                let mut candidate = base.clone();
                let mut suffix = 2u32;
                while !used.insert(candidate.clone()) {
                    candidate = format!("{base}-{suffix}");
                    suffix = suffix.saturating_add(1);
                }
                server.name = candidate;
            }
            servers.push(server);
        }
    }
    servers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::discover::discover;
    use crate::plugins::test_support::{test_dir, trust_current, write_manifest};
    use std::fs;

    #[test]
    fn hook_and_mcp_preserve_discovery_order() {
        let root = test_dir("order");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(
            &base,
            "zeta",
            r#"{
                "name": "Zeta",
                "version": "1",
                "hooks": {"on_turn_complete": ["z-hook"]},
                "mcp": [{"name": "zm", "command": "z"}]
            }"#,
        );
        write_manifest(
            &base,
            "alpha",
            r#"{
                "name": "Alpha",
                "version": "1",
                "hooks": {"on_turn_complete": ["a-hook"]},
                "mcp": [{"name": "am", "command": "a"}]
            }"#,
        );
        let mut plugins = discover(&cwd, &data);
        for plugin in &mut plugins {
            plugin.trusted = true;
        }
        assert_eq!(
            hook_commands(&plugins, "on_turn_complete"),
            vec!["a-hook".to_string(), "z-hook".to_string()]
        );
        let servers = mcp_servers(&plugins);
        assert_eq!(servers.len(), 2);
        let Some(first) = servers.first() else {
            return;
        };
        assert_eq!(first.name, "am");
        let Some(second) = servers.get(1) else {
            return;
        };
        assert_eq!(second.name, "zm");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mcp_name_and_alias_collisions_are_deterministic() {
        let root = test_dir("collisions");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(
            &base,
            "alpha",
            r#"{"name":"Alpha","version":"1","commands":["go=a"],"mcp":[{"name":"fs","command":"a"}]}"#,
        );
        write_manifest(
            &base,
            "beta",
            r#"{"name":"Beta","version":"1","commands":["go=b"],"mcp":[{"name":"fs","command":"b"}]}"#,
        );
        let mut plugins = discover(&cwd, &data);
        for plugin in &mut plugins {
            plugin.trusted = true;
        }
        assert_eq!(resolve_alias(&plugins, "go"), None);
        let servers = mcp_servers(&plugins);
        assert_eq!(servers.len(), 2);
        let names: Vec<&str> = servers.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, vec!["fs", "beta:fs"]);

        write_manifest(
            &base,
            "bad-env",
            r#"{"name":"Bad","version":"1","mcp":[{"name":"s","command":"c","env":{"BAD=KEY":"x"}}]}"#,
        );
        let plugins = discover(&cwd, &data);
        assert!(!plugins.iter().any(|plugin| plugin.id == "bad-env"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mcp_servers_find_scripts_shipped_inside_the_plugin_directory() {
        let root = test_dir("mcp-paths");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(
            &base,
            "shipped",
            r#"{"name":"S","version":"1","permissions":["mcp"],"mcp":[
                {"name":"py","command":"python3","args":["server.py","--flag","missing.py","../escape.py","bin/tool"]},
                {"name":"rel","command":"./run.sh"}
            ]}"#,
        );
        let plugin_dir = base.join("shipped");
        assert!(fs::write(plugin_dir.join("server.py"), "").is_ok());
        assert!(fs::create_dir_all(plugin_dir.join("bin")).is_ok());
        assert!(fs::write(plugin_dir.join("bin/tool"), "").is_ok());
        assert!(fs::write(plugin_dir.join("run.sh"), "").is_ok());
        assert!(fs::write(base.join("escape.py"), "").is_ok());
        assert!(trust_current(&cwd, &data, "shipped"));
        let servers = mcp_servers(&discover(&cwd, &data));
        let dir = fs::canonicalize(&plugin_dir).unwrap_or(plugin_dir);
        let [py, rel] = servers.as_slice() else {
            panic!("two servers expected: {servers:?}");
        };
        assert_eq!(py.command, "python3", "bare program names stay on PATH");
        assert_eq!(py.args[0], dir.join("server.py").to_string_lossy());
        assert_eq!(py.args[1], "--flag");
        assert_eq!(
            py.args[2], "missing.py",
            "files that do not exist stay as written"
        );
        assert_eq!(
            py.args[3], "../escape.py",
            "nothing outside the plugin directory"
        );
        assert_eq!(py.args[4], dir.join("bin/tool").to_string_lossy());
        assert_eq!(rel.command, dir.join("run.sh").to_string_lossy());
        assert!(
            py.env
                .iter()
                .any(|(key, value)| key == "LUMEN_PLUGIN_DIR" && *value == dir.to_string_lossy()),
            "{:?}",
            py.env
        );
    }

    #[test]
    fn alias_resolution_preserves_trailing_arguments() {
        let root = test_dir("alias-args");
        let cwd = root.join("repo");
        let data = root.join("data");
        write_manifest(
            &cwd.join(".lumen").join("plugins"),
            "tools",
            r#"{"name":"Tools","version":"1","commands":[{"alias":"go","command":"/help"}],"permissions":["commands"]}"#,
        );
        assert!(trust_current(&cwd, &data, "tools"));
        let plugins = discover(&cwd, &data);
        assert_eq!(
            resolve_alias(&plugins, "/go open file"),
            Some("/help open file".to_string())
        );
        assert_eq!(
            resolve_alias(&plugins, "  /GO  "),
            Some("/help".to_string())
        );
        let _ = fs::remove_dir_all(&root);
    }
}
