use std::collections::BTreeSet;

pub(super) const MAX_TOOL_NAME_CHARS: usize = 64;
/// Prefix that marks a tool as coming from an MCP server.
const MCP_PREFIX: &str = "mcp__";
/// Longest server component kept in an MCP tool name.
const MAX_SERVER_CHARS: usize = 20;
/// Longest tool component kept in an MCP tool name.
const MAX_TOOL_CHARS: usize = 32;
/// Highest numeric suffix tried when making a duplicate tool name unique.
const MAX_UNIQUE_SUFFIX: u32 = 99;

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

pub(super) fn unique_tool_name(base: &str, used: &BTreeSet<String>) -> Option<String> {
    if !used.contains(base) {
        return Some(base.to_string());
    }
    for suffix_number in 2..=MAX_UNIQUE_SUFFIX {
        let suffix = format!("_{suffix_number}");
        let keep = MAX_TOOL_NAME_CHARS.saturating_sub(suffix.chars().count());
        let prefix: String = base.chars().take(keep).collect();
        let candidate = format!("{prefix}{suffix}");
        if !used.contains(&candidate) {
            return Some(candidate);
        }
    }
    None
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
        let suffix = format!("_{MAX_UNIQUE_SUFFIX}");
        assert!(suffix.len() < MAX_TOOL_NAME_CHARS);
    }
}
