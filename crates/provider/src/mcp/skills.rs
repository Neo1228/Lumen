//! The host side of the `io.modelcontextprotocol/skills` extension, as far as a person's own
//! choice goes: a server's skills are listed with its prompts, and picking one loads its
//! `SKILL.md`, checked against the digest and size the listing gave.
//!
//! The model does not activate skills by itself and supporting files are not fetched, so nothing
//! a server publishes reaches a request unless the user asked for that skill.

use lumen_common::hash::sha256_hex;
use serde_json::{Value, json};

use crate::mcp::content::McpPrompt;
use crate::mcp::error::McpError;

const EXTENSION: &str = "io.modelcontextprotocol/skills";
/// Largest `SKILL.md` loaded into a prompt.
const MAX_SKILL_BYTES: u64 = 256 * 1024;

/// A listed skill that can be verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Skill {
    /// The prompt name it is offered under.
    pub(super) name: String,
    description: String,
    pub(super) uri: String,
    digest: String,
    size: u64,
}

impl Skill {
    pub(super) fn prompt(&self) -> McpPrompt {
        McpPrompt {
            name: self.name.clone(),
            description: self.description.clone(),
            arguments: Vec::new(),
        }
    }
}

/// Whether a discovery or initialize result declares the extension.
pub(super) fn declared(result: &Value) -> bool {
    result
        .pointer("/capabilities/extensions")
        .and_then(|extensions| extensions.get(EXTENSION))
        .is_some_and(Value::is_object)
}

/// One `skills/list` entry. Entries without digests (`"dynamic"`) or that break the
/// extension's naming rules are not offered.
pub(super) fn parse(entry: &Value) -> Option<Skill> {
    let uri = entry.get("uri")?.as_str()?;
    let frontmatter = entry.get("frontmatter")?;
    let name = frontmatter.get("name")?.as_str()?;
    let description = frontmatter.get("description")?.as_str()?;
    let path = uri.split_once("://")?.1.strip_suffix("/SKILL.md")?;
    if path.rsplit('/').next() != Some(name)
        || !path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
    {
        return None;
    }
    let file = entry
        .get("resources")?
        .as_array()?
        .iter()
        .find(|file| file.get("uri").and_then(Value::as_str) == Some(uri))?;
    let size = file.get("size")?.as_u64()?;
    (size <= MAX_SKILL_BYTES).then(|| {
        Some(Skill {
            // The whole path keeps two skills of the same name apart.
            name: format!("skill-{}", path.replace('/', "-")),
            description: description.chars().take(240).collect(),
            uri: uri.to_owned(),
            digest: file.get("digest")?.as_str()?.to_owned(),
            size,
        })
    })?
}

pub(super) fn read_params(skill: &Skill) -> Value {
    json!({ "uri": skill.uri })
}

/// The text of `skill` from a `resources/read` result, when it is what the listing described.
pub(super) fn verified(skill: &Skill, result: &Value) -> Result<String, McpError> {
    let text = result
        .pointer("/contents/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Message(format!("{} has no text", skill.uri)))?;
    let digest = format!("sha256:{}", sha256_hex(text.as_bytes()));
    if text.len() as u64 != skill.size || digest != skill.digest {
        return Err(McpError::Message(format!(
            "{} is not what the server listed; it was not loaded",
            skill.uri
        )));
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(uri: &str, resources: Value) -> Value {
        json!({"uri": uri, "frontmatter": {"name": "refunds", "description": "Refund."}, "resources": resources})
    }

    #[test]
    fn a_skill_loads_only_as_listed() {
        let uri = "skill://acme/refunds/SKILL.md";
        let file = json!([{"uri": uri, "size": 3, "digest":
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}]);
        let skill = parse(&entry(uri, file.clone())).expect("a valid entry");
        assert_eq!(skill.name, "skill-acme-refunds");
        let read = |text: &str| verified(&skill, &json!({"contents": [{"text": text}]}));
        assert_eq!(read("abc").ok().as_deref(), Some("abc"));
        assert!(read("abd").is_err());
        assert!(parse(&entry(uri, json!("dynamic"))).is_none());
        assert!(parse(&entry("skill://acme/other/SKILL.md", file)).is_none());
        assert!(declared(
            &json!({"capabilities": {"extensions": {EXTENSION: {}}}})
        ));
    }
}
