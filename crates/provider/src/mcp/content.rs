//! MCP resources and prompts: shared shapes, list parsing and bounded result extraction.

use super::error::McpError;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) const MAX_RESOURCES: usize = 256;
pub(super) const MAX_PROMPTS: usize = 256;
pub(super) const MAX_ARGUMENTS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpResource {
    pub(super) uri: String,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) mime_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpPromptArgument {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpPrompt {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) arguments: Vec<McpPromptArgument>,
}

pub(super) fn parse_resource(value: &Value) -> Option<McpResource> {
    let uri = value
        .get("uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|uri| !uri.is_empty())?;
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(uri);
    Some(McpResource {
        uri: uri.to_string(),
        name: name.to_string(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(|text| crate::config::truncate_chars(text, 512))
            .unwrap_or_default(),
        mime_type: value
            .get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

pub(super) fn parse_prompt(value: &Value) -> Option<McpPrompt> {
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())?;
    let mut arguments = Vec::new();
    for argument in value
        .get("arguments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if arguments.len() >= MAX_ARGUMENTS {
            break;
        }
        let Some(arg_name) = argument
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        arguments.push(McpPromptArgument {
            name: arg_name.to_string(),
            description: argument
                .get("description")
                .and_then(Value::as_str)
                .map(|text| crate::config::truncate_chars(text, 240))
                .unwrap_or_default(),
            required: argument
                .get("required")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        });
    }
    Some(McpPrompt {
        name: name.to_string(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(|text| crate::config::truncate_chars(text, 512))
            .unwrap_or_default(),
        arguments,
    })
}

/// Text of a `resources/read` result (`contents[]` entries with `text`; blobs are noted, not decoded).
pub(super) fn extract_resource_contents(result: &Value) -> Result<String, McpError> {
    let Some(contents) = result.get("contents").and_then(Value::as_array) else {
        return Err(McpError::Message(
            "MCP resources/read result missing contents array".to_string(),
        ));
    };
    let mut parts: Vec<String> = Vec::new();
    for entry in contents {
        if let Some(text) = entry.get("text").and_then(Value::as_str) {
            parts.push(text.to_string());
        } else if let Some(blob) = entry.get("blob").and_then(Value::as_str) {
            let mime = entry
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("binary");
            parts.push(format!(
                "[binary resource omitted: {mime}, {} base64 bytes]",
                blob.len()
            ));
        }
        if parts.len() >= 64 {
            break;
        }
    }
    let text = parts.join("\n\n");
    if text.trim().is_empty() {
        return Err(McpError::Message(
            "MCP resource has no text content".to_string(),
        ));
    }
    Ok(bounded_text(&text))
}

/// Text capped at [`super::jsonrpc::MAX_TOOL_OUTPUT_BYTES`] on a character boundary without
/// growing past the cap.
fn bounded_text(text: &str) -> String {
    let max = super::jsonrpc::MAX_TOOL_OUTPUT_BYTES;
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// Text of a `prompts/get` result: each message's text content, with its role when not user.
pub(super) fn extract_prompt_messages(result: &Value) -> Result<String, McpError> {
    let Some(messages) = result.get("messages").and_then(Value::as_array) else {
        return Err(McpError::Message(
            "MCP prompts/get result missing messages array".to_string(),
        ));
    };
    let mut parts: Vec<String> = Vec::new();
    for message in messages {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        let content = message.get("content").cloned().unwrap_or(Value::Null);
        let text = content
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                content
                    .get("resource")
                    .and_then(|resource| resource.get("text"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        if role == "assistant" {
            parts.push(format!("Assistant: {text}"));
        } else {
            parts.push(text);
        }
        if parts.len() >= 64 {
            break;
        }
    }
    let text = parts.join("\n\n");
    if text.trim().is_empty() {
        return Err(McpError::Message(
            "MCP prompt has no text messages".to_string(),
        ));
    }
    Ok(bounded_text(&text))
}

pub(super) fn resources_read_params(uri: &str) -> Value {
    json!({"uri": uri})
}

pub(super) fn prompts_get_params(name: &str, arguments: &BTreeMap<String, String>) -> Value {
    let mut params = json!({"name": name});
    if !arguments.is_empty() {
        params["arguments"] = Value::Object(
            arguments
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        );
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_entries_and_results_are_parsed_and_bounded() {
        let resource = parse_resource(&json!({
            "uri": "file:///readme.md", "name": "readme", "mimeType": "text/markdown"
        }))
        .unwrap();
        assert_eq!(resource.uri, "file:///readme.md");
        assert_eq!(resource.mime_type, "text/markdown");

        let prompt = parse_prompt(&json!({
            "name": "review",
            "description": "Review a file",
            "arguments": [{"name": "path", "required": true}]
        }))
        .unwrap();
        assert_eq!(prompt.name, "review");
        assert!(prompt.arguments[0].required);

        let read = extract_resource_contents(&json!({
            "contents": [{"uri": "a", "text": "hello"}]
        }))
        .unwrap();
        assert_eq!(read, "hello");
        let prompt_text = extract_prompt_messages(&json!({
            "messages": [
                {"role": "user", "content": {"type": "text", "text": "first"}},
                {"role": "assistant", "content": {"type": "text", "text": "second"}}
            ]
        }))
        .unwrap();
        assert_eq!(prompt_text, "first\n\nAssistant: second");

        let huge = "x".repeat(super::super::jsonrpc::MAX_TOOL_OUTPUT_BYTES + 1000);
        let bounded = extract_resource_contents(&json!({"contents": [{"text": huge}]})).unwrap();
        assert!(bounded.len() <= super::super::jsonrpc::MAX_TOOL_OUTPUT_BYTES);
    }
}
