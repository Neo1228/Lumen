//! Public MCP resources and prompts facade used by the app's slash commands.

use std::collections::BTreeMap;
use std::path::Path;

use super::manager::McpManager;
use super::{McpConfig, McpServerConfig};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpResourceInfo {
    pub server: String,
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpPromptArgumentInfo {
    pub name: String,
    pub description: String,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpPromptInfo {
    pub server: String,
    pub name: String,
    pub description: String,
    pub arguments: Vec<McpPromptArgumentInfo>,
}

fn manager(cwd: &Path, extra: &[McpServerConfig]) -> McpManager {
    let mut config = McpConfig::load(cwd);
    for server in extra {
        if !config
            .servers
            .iter()
            .any(|existing| existing.name == server.name)
        {
            config.servers.push(server.clone());
        }
    }
    McpManager::start_with_config(cwd, config)
}

/// Resources exposed by the workspace's configured MCP servers.
pub fn list_mcp_resources(cwd: &Path, extra: &[McpServerConfig]) -> Vec<McpResourceInfo> {
    let mut manager = manager(cwd, extra);
    manager
        .list_all_resources()
        .into_iter()
        .map(|(server, resource)| McpResourceInfo {
            server,
            uri: resource.uri,
            name: resource.name,
            description: resource.description,
            mime_type: resource.mime_type,
        })
        .collect()
}

/// Read one MCP resource (`server = None` searches every server that exposes the URI).
pub fn read_mcp_resource(
    cwd: &Path,
    extra: &[McpServerConfig],
    server: Option<&str>,
    uri: &str,
) -> Result<String, String> {
    let mut manager = manager(cwd, extra);
    manager
        .read_resource(server, uri)
        .map_err(|err| err.to_string())
}

/// Prompts exposed by the workspace's configured MCP servers.
pub fn list_mcp_prompts(cwd: &Path, extra: &[McpServerConfig]) -> Vec<McpPromptInfo> {
    let mut manager = manager(cwd, extra);
    manager
        .list_all_prompts()
        .into_iter()
        .map(|(server, prompt)| McpPromptInfo {
            server,
            name: prompt.name,
            description: prompt.description,
            arguments: prompt
                .arguments
                .into_iter()
                .map(|argument| McpPromptArgumentInfo {
                    name: argument.name,
                    description: argument.description,
                    required: argument.required,
                })
                .collect(),
        })
        .collect()
}

/// Expand an MCP prompt with `arguments` into the text sent as a user prompt.
pub fn get_mcp_prompt(
    cwd: &Path,
    extra: &[McpServerConfig],
    server: &str,
    name: &str,
    arguments: &BTreeMap<String, String>,
) -> Result<String, String> {
    let mut manager = manager(cwd, extra);
    manager
        .get_prompt(server, name, arguments)
        .map_err(|err| err.to_string())
}

/// Map slash-command text onto a prompt's declared arguments. A single argument receives the
/// whole text; several arguments accept `key=value` pairs (with optional quotes) or positional
/// values in declaration order.
pub fn map_prompt_arguments(prompt: &McpPromptInfo, raw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let raw = raw.trim();
    if prompt.arguments.is_empty() || raw.is_empty() {
        return out;
    }
    if prompt.arguments.len() == 1 {
        out.insert(prompt.arguments[0].name.clone(), raw.to_string());
        return out;
    }
    if raw.contains('=') {
        for token in split_arguments(raw) {
            if let Some((key, value)) = token.split_once('=') {
                let key = key.trim();
                if let Some(argument) = prompt.arguments.iter().find(|arg| arg.name == key) {
                    out.insert(argument.name.clone(), value.trim().to_string());
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    for (argument, value) in prompt.arguments.iter().zip(split_arguments(raw)) {
        out.insert(argument.name.clone(), value);
    }
    out
}

fn split_arguments(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(arguments: &[(&str, bool)]) -> McpPromptInfo {
        McpPromptInfo {
            server: "s".to_string(),
            name: "p".to_string(),
            description: String::new(),
            arguments: arguments
                .iter()
                .map(|(name, required)| McpPromptArgumentInfo {
                    name: (*name).to_string(),
                    description: String::new(),
                    required: *required,
                })
                .collect(),
        }
    }

    #[test]
    fn prompt_arguments_map_positionally_and_by_key_value() {
        let single = prompt(&[("topic", true)]);
        let mapped = map_prompt_arguments(&single, "release checklist");
        assert_eq!(
            mapped.get("topic").map(String::as_str),
            Some("release checklist")
        );

        let multi = prompt(&[("path", true), ("focus", false)]);
        let positional = map_prompt_arguments(&multi, "src/lib.rs parser");
        assert_eq!(
            positional.get("path").map(String::as_str),
            Some("src/lib.rs")
        );
        assert_eq!(positional.get("focus").map(String::as_str), Some("parser"));
        let keyed = map_prompt_arguments(&multi, "focus=\"error handling\" path=src/lib.rs");
        assert_eq!(
            keyed.get("focus").map(String::as_str),
            Some("error handling")
        );
        assert_eq!(keyed.get("path").map(String::as_str), Some("src/lib.rs"));
    }
}
