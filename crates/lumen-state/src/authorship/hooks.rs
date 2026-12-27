//! File writes reported by the tool hooks of agent command-line tools running in a terminal.
//!
//! Only a successful post-tool event that carries the file's content before the write counts:
//! without it, lines the agent kept could not be told from lines it wrote.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// One write an agent tool made.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct HookWrite {
    pub(super) base: PathBuf,
    pub(super) path: PathBuf,
    pub(super) before: Option<String>,
    pub(super) after: String,
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn replace(content: &str, edit: &Value) -> Option<String> {
    let old = text(edit, "old_string").filter(|old| !old.is_empty())?;
    let new = text(edit, "new_string")?;
    let all = edit
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let found = content.matches(old).count();
    if found == 0 || (!all && found > 1) {
        return None;
    }
    Some(if all {
        content.replace(old, new)
    } else {
        content.replacen(old, new, 1)
    })
}

/// The write described by a hook body, when it is exact enough to attribute.
pub(super) fn parse(body: &Value) -> Option<HookWrite> {
    if text(body, "hook_event_name")? != "PostToolUse" {
        return None;
    }
    let tool = text(body, "tool_name")?;
    let input = body.get("tool_input")?;
    let response = body.get("tool_response")?;
    // The user changed what the agent proposed: the lines are not only the agent's.
    if response.get("userModified").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let path = Path::new(text(input, "file_path")?);
    let base = text(body, "cwd").map(PathBuf::from).unwrap_or_default();
    if !path.is_absolute() && !base.is_absolute() {
        return None;
    }
    let original = text(response, "originalFile");
    let (before, after) = match tool {
        "Write" => {
            let after = text(input, "content")?.to_owned();
            let created = text(response, "type") == Some("create");
            let before = match original {
                Some(original) => Some(original.to_owned()),
                None if created => None,
                None => return None,
            };
            (before, after)
        }
        "Edit" => {
            let original = original?;
            (Some(original.to_owned()), replace(original, input)?)
        }
        "MultiEdit" => {
            let original = original?;
            let mut after = original.to_owned();
            for edit in input.get("edits")?.as_array()? {
                after = replace(&after, edit)?;
            }
            (Some(original.to_owned()), after)
        }
        _ => return None,
    };
    Some(HookWrite {
        base,
        path: path.to_path_buf(),
        before,
        after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(tool: &str, input: Value, response: Value) -> Value {
        json!({
            "hook_event_name": "PostToolUse",
            "cwd": if cfg!(windows) { "C:\\w" } else { "/w" },
            "tool_name": tool,
            "tool_input": input,
            "tool_response": response,
        })
    }

    #[test]
    fn an_edit_is_replayed_on_the_original_file() {
        let write = parse(&body(
            "Edit",
            json!({"file_path": "a.txt", "old_string": "two", "new_string": "2"}),
            json!({"originalFile": "one\ntwo\n"}),
        ))
        .expect("edit");
        assert_eq!(write.after, "one\n2\n");
    }

    #[test]
    fn a_write_without_the_original_of_an_existing_file_is_ignored() {
        let input = json!({"file_path": "a.txt", "content": "x\n"});
        assert!(parse(&body("Write", input.clone(), json!({"type": "update"}))).is_none());
        assert!(parse(&body("Write", input.clone(), json!({"type": "create"}))).is_some());
        let changed = json!({"type": "create", "userModified": true});
        assert!(parse(&body("Write", input, changed)).is_none());
    }

    #[test]
    fn an_ambiguous_edit_is_ignored() {
        let write = parse(&body(
            "Edit",
            json!({"file_path": "a.txt", "old_string": "x", "new_string": "y"}),
            json!({"originalFile": "x\nx\n"}),
        ));
        assert!(write.is_none());
    }
}
