//! Code actions and `WorkspaceEdit`s: what a server offers to change code and how it says to
//! change it (text edits per file plus create / rename / delete of files).

use std::path::PathBuf;

use serde_json::Value;

use super::results::{TextEdit, parse_text_edit};
use crate::editor_tools::uri_to_path;

/// Most code actions parsed from one response.
const MAX_CODE_ACTIONS: usize = 200;

/// A command the client asks the server to run (`workspace/executeCommand`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub command: String,
    pub arguments: Value,
}

/// One entry of the code action menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeAction {
    pub title: String,
    /// `quickfix`, `refactor.extract`, `source.organizeImports`, ...
    pub kind: String,
    pub preferred: bool,
    /// Why it cannot run right now (shown greyed).
    pub disabled: Option<String>,
    /// The `WorkspaceEdit`, when the server sent it with the action (otherwise resolve).
    pub edit: Option<Value>,
    pub command: Option<Command>,
    /// The raw action, sent back for `codeAction/resolve`.
    pub raw: Value,
}

impl CodeAction {
    /// Whether the action carries nothing to run until the server resolves it.
    pub fn needs_resolve(&self) -> bool {
        self.edit.is_none() && self.command.is_none() && self.disabled.is_none()
    }
}

/// `(Command | CodeAction)[]` or null; preferred quick fixes first, the rest in the server's order.
pub fn parse_code_actions(result: &Value) -> Vec<CodeAction> {
    let mut actions: Vec<CodeAction> = result
        .as_array()
        .map(|list| {
            list.iter()
                .take(MAX_CODE_ACTIONS)
                .filter_map(parse_code_action)
                .collect()
        })
        .unwrap_or_default();
    actions.sort_by_key(|action| {
        (
            std::cmp::Reverse(action.preferred && action.kind.starts_with("quickfix")),
            std::cmp::Reverse(action.kind.starts_with("quickfix")),
        )
    });
    actions
}

fn command_of(value: &Value) -> Option<Command> {
    Some(Command {
        command: value.get("command")?.as_str()?.to_owned(),
        arguments: value
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    })
}

fn parse_code_action(item: &Value) -> Option<CodeAction> {
    let title = item.get("title")?.as_str()?.to_owned();
    // A bare `Command` has a string `command`; a `CodeAction` has an object (or none).
    if item.get("command").is_some_and(Value::is_string) {
        return Some(CodeAction {
            title,
            kind: String::new(),
            preferred: false,
            disabled: None,
            edit: None,
            command: command_of(item),
            raw: item.clone(),
        });
    }
    Some(CodeAction {
        title,
        kind: item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        preferred: item
            .get("isPreferred")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        disabled: item.get("disabled").map(|d| {
            d.get("reason")
                .and_then(Value::as_str)
                .unwrap_or("unavailable")
                .to_owned()
        }),
        edit: item.get("edit").filter(|e| e.is_object()).cloned(),
        command: item.get("command").and_then(command_of),
        raw: item.clone(),
    })
}

/// One step of a `WorkspaceEdit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOp {
    Edit {
        path: PathBuf,
        edits: Vec<TextEdit>,
    },
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Delete {
        path: PathBuf,
        recursive: bool,
        ignore_if_not_exists: bool,
    },
}

fn flag(options: Option<&Value>, key: &str) -> bool {
    options
        .and_then(|o| o.get(key))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn edits_of(value: Option<&Value>) -> Vec<TextEdit> {
    value
        .and_then(Value::as_array)
        .map(|edits| edits.iter().filter_map(parse_text_edit).collect())
        .unwrap_or_default()
}

/// The steps of a `WorkspaceEdit` in the order to run them. `documentChanges` wins over
/// `changes` when both are present (the spec says so). Unknown kinds are an error: skipping a
/// step could leave the code half changed.
pub fn parse_workspace_edit(edit: &Value) -> Result<Vec<FileOp>, String> {
    let mut ops = Vec::new();
    if let Some(changes) = edit.get("documentChanges").and_then(Value::as_array) {
        for change in changes {
            let path_of = |key: &str| {
                change
                    .get(key)
                    .and_then(Value::as_str)
                    .and_then(uri_to_path)
                    .ok_or_else(|| format!("a file operation has no usable `{key}`"))
            };
            let options = change.get("options");
            match change.get("kind").and_then(Value::as_str) {
                None => {
                    let uri = change
                        .get("textDocument")
                        .and_then(|d| d.get("uri"))
                        .and_then(Value::as_str)
                        .and_then(uri_to_path)
                        .ok_or("a text edit has no file")?;
                    ops.push(FileOp::Edit {
                        path: uri,
                        edits: edits_of(change.get("edits")),
                    });
                }
                Some("create") => ops.push(FileOp::Create {
                    path: path_of("uri")?,
                    overwrite: flag(options, "overwrite"),
                    ignore_if_exists: flag(options, "ignoreIfExists"),
                }),
                Some("rename") => ops.push(FileOp::Rename {
                    from: path_of("oldUri")?,
                    to: path_of("newUri")?,
                    overwrite: flag(options, "overwrite"),
                    ignore_if_exists: flag(options, "ignoreIfExists"),
                }),
                Some("delete") => ops.push(FileOp::Delete {
                    path: path_of("uri")?,
                    recursive: flag(options, "recursive"),
                    ignore_if_not_exists: flag(options, "ignoreIfNotExists"),
                }),
                Some(other) => return Err(format!("unknown file operation `{other}`")),
            }
        }
    } else if let Some(changes) = edit.get("changes").and_then(Value::as_object) {
        for (uri, edits) in changes {
            if let Some(path) = uri_to_path(uri) {
                ops.push(FileOp::Edit {
                    path,
                    edits: edits_of(Some(edits)),
                });
            }
        }
    }
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn actions_split_commands_from_actions_and_put_preferred_fixes_first() {
        let actions = parse_code_actions(&json!([
            {"title": "Extract function", "kind": "refactor.extract", "data": 1},
            {"title": "Run it", "command": "x.run", "arguments": [1]},
            {"title": "Fix it", "kind": "quickfix", "isPreferred": true, "edit": {"changes": {}}},
            {"title": "Other fix", "kind": "quickfix", "command": {"title": "c", "command": "y"}},
            {"title": "Nope", "kind": "refactor", "disabled": {"reason": "no selection"}},
            {"kind": "quickfix"}
        ]));
        assert_eq!(
            actions.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(),
            ["Fix it", "Other fix", "Extract function", "Run it", "Nope"]
        );
        assert!(actions[2].needs_resolve());
        assert!(!actions[0].needs_resolve());
        assert_eq!(
            actions[3].command,
            Some(Command {
                command: "x.run".into(),
                arguments: json!([1])
            })
        );
        assert_eq!(actions[4].disabled.as_deref(), Some("no selection"));
        assert!(parse_code_actions(&Value::Null).is_empty());
    }

    #[test]
    fn workspace_edits_keep_every_step_in_order_and_refuse_unknown_kinds() {
        let ops = parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "create", "uri": "file:///w/new.rs", "options": {"ignoreIfExists": true}},
            {"textDocument": {"uri": "file:///w/new.rs", "version": null},
             "edits": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "x"}]},
            {"kind": "rename", "oldUri": "file:///w/a.rs", "newUri": "file:///w/b.rs", "options": {"overwrite": true}},
            {"kind": "delete", "uri": "file:///w/old", "options": {"recursive": true}}
        ], "changes": {"file:///w/ignored.rs": []}}))
        .expect("ops");
        assert_eq!(ops.len(), 4, "documentChanges wins over changes");
        assert!(matches!(
            &ops[0],
            FileOp::Create {
                ignore_if_exists: true,
                overwrite: false,
                ..
            }
        ));
        assert!(matches!(&ops[1], FileOp::Edit { edits, .. } if edits.len() == 1));
        assert!(matches!(
            &ops[2],
            FileOp::Rename {
                overwrite: true,
                ..
            }
        ));
        assert!(matches!(
            &ops[3],
            FileOp::Delete {
                recursive: true,
                ..
            }
        ));
        let legacy = parse_workspace_edit(&json!({"changes": {
            "file:///w/a.rs": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "y"}]
        }}))
        .expect("ops");
        assert_eq!(legacy.len(), 1);
        assert!(parse_workspace_edit(&json!({"documentChanges": [{"kind": "teleport"}]})).is_err());
        assert!(parse_workspace_edit(&json!({"documentChanges": [{"kind": "delete"}]})).is_err());
        assert_eq!(parse_workspace_edit(&Value::Null), Ok(Vec::new()));
    }
}
