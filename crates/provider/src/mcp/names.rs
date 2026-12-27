pub(super) const MAX_TOOL_NAME_CHARS: usize = 64;
/// Prefix that marks a tool as coming from an MCP server.
const MCP_PREFIX: &str = "mcp__";
/// Longest server component kept in an MCP tool name.
const MAX_SERVER_CHARS: usize = 20;
/// Longest tool component kept in an MCP tool name.
const MAX_TOOL_CHARS: usize = 32;
/// Hex digits that tell apart tools whose names would otherwise be the same.
const SUFFIX_CHARS: usize = 6;

/// Sanitize one component of an OpenAI-style tool name.
pub(crate) fn sanitize_tool_component(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut last_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
            last_underscore = false;
        } else if !out.is_empty() && !last_underscore {
            out.push('_');
            last_underscore = true;
        }
    }
    let trimmed = out.trim_matches(|ch| ch == '_' || ch == '-');
    let truncated: String = trimmed.chars().take(max_chars.max(1)).collect();
    let truncated = truncated.trim_end_matches(['_', '-']);
    if truncated.is_empty() {
        "tool".to_string()
    } else {
        truncated.to_string()
    }
}

pub(crate) fn mcp_tool_name(server: &str, tool: &str) -> String {
    let server_part = sanitize_tool_component(server, MAX_SERVER_CHARS);
    let tool_part = sanitize_tool_component(tool, MAX_TOOL_CHARS);
    let name = format!("{MCP_PREFIX}{server_part}__{tool_part}");
    if name.chars().count() > MAX_TOOL_NAME_CHARS {
        name.chars().take(MAX_TOOL_NAME_CHARS).collect()
    } else {
        name
    }
}

pub(crate) fn is_mcp_tool_name(name: &str) -> bool {
    name.starts_with(MCP_PREFIX) && name.len() > MCP_PREFIX.len()
}

/// Best-effort split of a sanitized MCP tool name into server/tool components.
pub(crate) fn parse_mcp_tool_name(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix(MCP_PREFIX)?;
    let (server, tool) = rest.split_once("__")?;
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    Some((server, tool))
}

/// The name of one of several tools that share `base`. It depends only on which server and tool it
/// stands for, never on their order, so none of them quietly gets the plain name.
pub(super) fn disambiguated_name(base: &str, server: &str, tool: &str) -> String {
    let hash = lumen_common::hash::sha256_hex(format!("{server}\0{tool}").as_bytes());
    let suffix: String = hash.chars().take(SUFFIX_CHARS).collect();
    let prefix: String = base
        .chars()
        .take(MAX_TOOL_NAME_CHARS - SUFFIX_CHARS - 1)
        .collect();
    format!("{prefix}_{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_caps_leave_room_for_prefix_and_separator() {
        let base = MCP_PREFIX.len() + MAX_SERVER_CHARS + "__".len() + MAX_TOOL_CHARS;
        assert!(
            base <= MAX_TOOL_NAME_CHARS,
            "component caps ({base}) must fit within {MAX_TOOL_NAME_CHARS} characters"
        );
        let longest = mcp_tool_name(&"s".repeat(200), &"t".repeat(200));
        assert!(longest.chars().count() <= MAX_TOOL_NAME_CHARS);
        assert!(disambiguated_name(&longest, "s", "t").chars().count() <= MAX_TOOL_NAME_CHARS);
    }
}
