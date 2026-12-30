//! What a request carries besides its messages, estimated for the host's history budget.

use serde_json::Value;

use crate::native::{ToolScope, tool_definitions_for, user_input_definitions};
use crate::registry::table::{BuiltinTools, lookup};

/// Estimated tokens of the built-in tool definitions a turn of `provider`/`model` sends; `0` for
/// providers that offer none. MCP tools, and the browser and computer tools a turn may not be
/// offered, are not included.
#[must_use]
pub fn tool_definition_tokens(provider: &str, model: &str, plan: bool) -> usize {
    let scope = ToolScope {
        plan,
        browser: false,
        computer: false,
    };
    let tools = lookup(provider).map_or(BuiltinTools::None, |row| row.tools);
    let definitions = match tools {
        BuiltinTools::Native => tool_definitions_for(&[], true, scope),
        BuiltinTools::Direct => match tool_definitions_for(&[], false, scope) {
            Value::Array(mut items) => {
                items.extend(user_input_definitions());
                Value::Array(items)
            }
            other => other,
        },
        BuiltinTools::None => return 0,
    };
    crate::estimate_tokens(provider, model, &definitions.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_with_built_in_tools_report_what_their_definitions_cost() {
        for provider in ["lumen-native", "openai", "anthropic", "gemini"] {
            assert!(
                tool_definition_tokens(provider, "any", false) > 500,
                "{provider}"
            );
        }
        assert_eq!(tool_definition_tokens("claude-cli", "opus", false), 0);
        assert!(
            tool_definition_tokens("openai", "any", true)
                < tool_definition_tokens("openai", "any", false)
        );
    }
}
