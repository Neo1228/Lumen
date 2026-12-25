//! Shared todo list model for the `todo` tool and the chat todo panel.
//!
//! The tool stores the list in `<workspace>/.lumen/todos.json`, capped in item count and text
//! length, so the desktop app can show the same plan the model is working through without a
//! second channel between the provider thread and the UI.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::native::ToolOutcome;

/// Workspace-relative path of the todo list file.
pub const TODO_FILE: &str = ".lumen/todos.json";
/// Most items a todo list may hold.
pub const MAX_TODO_ITEMS: usize = 50;
/// Longest item text kept, in characters.
pub const MAX_TODO_CHARS: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
    Skipped,
    Failed,
}

impl TodoStatus {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "pending" | "todo" | "open" => Some(Self::Pending),
            "in_progress" | "inprogress" | "doing" | "active" => Some(Self::InProgress),
            "completed" | "complete" | "done" => Some(Self::Completed),
            "skipped" | "skip" | "cancelled" | "canceled" => Some(Self::Skipped),
            "failed" | "fail" | "error" => Some(Self::Failed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub content: String,
    pub status: TodoStatus,
}

/// Read the workspace's todo list. Missing, unreadable or malformed files yield an empty list.
pub fn read_todos(root: &Path) -> Vec<TodoItem> {
    let path = root.join(TODO_FILE);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return Vec::new();
    };
    if !metadata.file_type().is_file() || metadata.len() > 256 * 1024 {
        return Vec::new();
    }
    let Ok(content) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&content) else {
        return Vec::new();
    };
    parse_items(&parsed).unwrap_or_default()
}

fn parse_items(value: &Value) -> Option<Vec<TodoItem>> {
    let array = value
        .as_array()
        .or_else(|| value.get("todos").and_then(Value::as_array))
        .or_else(|| value.get("items").and_then(Value::as_array))?;
    let mut items = Vec::new();
    for entry in array {
        if items.len() >= MAX_TODO_ITEMS {
            break;
        }
        let content = entry
            .get("content")
            .or_else(|| entry.get("text"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())?;
        let status = entry
            .get("status")
            .and_then(Value::as_str)
            .and_then(TodoStatus::parse)
            .unwrap_or(TodoStatus::Pending);
        items.push(TodoItem {
            content: content.chars().take(MAX_TODO_CHARS).collect(),
            status,
        });
    }
    Some(items)
}

/// Replace `path` without following a link: a repository can ship its `.lumen` directory or the
/// temporary file as a symlink that points outside the workspace.
fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        if !fs::symlink_metadata(parent)?.is_dir() {
            return Err(std::io::Error::other(
                "the .lumen folder is a link; refusing to write through it",
            ));
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let tmp = path.with_extension(format!("{}-{nanos}.tmp", std::process::id()));
    // `create_new` never opens an existing file or link.
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| file.write_all(contents.as_bytes()))
        .and_then(|()| fs::rename(&tmp, path));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Save `items` to the workspace's todo file (creating `.lumen/` when needed).
pub fn save_todos(root: &Path, items: &[TodoItem]) -> Result<(), String> {
    let payload = serde_json::json!({ "todos": items });
    let contents =
        serde_json::to_string_pretty(&payload).map_err(|err| format!("encode failed: {err}"))?;
    write_atomic(&root.join(TODO_FILE), &contents).map_err(|err| err.to_string())
}

/// Execute the `todo` tool: replace the workspace todo list and return a concise summary.
pub(crate) fn tool_todo(root: &Path, args: &Value) -> ToolOutcome {
    let Some(items) = parse_items(args) else {
        return ToolOutcome::Error(
            "todo requires a todos array of {content, status} objects (status: pending, in_progress, completed, skipped, failed)"
                .to_string(),
        );
    };
    let summary = summarize(&items);
    match save_todos(root, &items) {
        Ok(()) => ToolOutcome::Done(summary),
        Err(err) => ToolOutcome::Error(format!("could not save todo list: {err}")),
    }
}

/// Human-readable list and counts for the tool result.
fn summarize(items: &[TodoItem]) -> String {
    let done = items
        .iter()
        .filter(|item| item.status == TodoStatus::Completed)
        .count();
    let active = items
        .iter()
        .filter(|item| item.status == TodoStatus::InProgress)
        .count();
    let mut out = format!(
        "Todo list saved: {} items ({done} completed, {active} in progress, {} pending)",
        items.len(),
        items.len().saturating_sub(done + active)
    );
    for item in items {
        let mark = match item.status {
            TodoStatus::Pending => "[ ]",
            TodoStatus::InProgress => "[~]",
            TodoStatus::Completed => "[x]",
            TodoStatus::Skipped => "[-]",
            TodoStatus::Failed => "[!]",
        };
        out.push_str(&format!("\n{mark} {}", item.content));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-todo-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn todo_tool_saves_validated_items_and_panel_reader_roundtrips() {
        let root = temp_root("roundtrip");
        let args = json!({
            "todos": [
                {"content": "Inspect provider", "status": "completed"},
                {"content": "Add wire tests", "status": "in_progress"},
                {"content": "Document keys", "status": "pending"}
            ]
        });
        let ToolOutcome::Done(summary) = tool_todo(&root, &args) else {
            panic!("expected Done");
        };
        assert!(summary.contains("3 items"), "{summary}");
        assert!(summary.contains("1 completed"), "{summary}");
        let items = read_todos(&root);
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].status, TodoStatus::InProgress);
        assert_eq!(items[2].content, "Document keys");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn todo_tool_rejects_malformed_arguments_and_caps_items_and_text() {
        let root = temp_root("limits");
        let ToolOutcome::Error(message) = tool_todo(&root, &json!({"todos": "nope"})) else {
            panic!("expected Error");
        };
        assert!(message.contains("todos array"), "{message}");
        let long = "x".repeat(1000);
        let items: Vec<Value> = (0..80)
            .map(|i| json!({"content": format!("{long}-{i}"), "status": "pending"}))
            .collect();
        let ToolOutcome::Done(_) = tool_todo(&root, &json!({"todos": items})) else {
            panic!("expected Done");
        };
        let saved = read_todos(&root);
        assert_eq!(saved.len(), MAX_TODO_ITEMS);
        assert!(saved[0].content.chars().count() <= MAX_TODO_CHARS);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn saving_never_writes_through_a_committed_link() {
        use std::os::unix::fs::symlink;
        let root = temp_root("links");
        let outside = temp_root("links-outside");
        let victim = outside.join("victim");
        let _ = fs::write(&victim, "keep");
        let item = [TodoItem {
            content: "x".to_string(),
            status: TodoStatus::Pending,
        }];
        let _ = fs::create_dir_all(root.join(".lumen"));
        symlink(&victim, root.join(".lumen/todos.json.tmp")).expect("link");
        symlink(&victim, root.join(TODO_FILE)).expect("link");
        save_todos(&root, &item).expect("saved");
        assert_eq!(fs::read_to_string(&victim).expect("victim"), "keep");
        assert_eq!(read_todos(&root).len(), 1);

        let _ = fs::remove_dir_all(root.join(".lumen"));
        symlink(&outside, root.join(".lumen")).expect("link");
        assert!(save_todos(&root, &item).is_err());
        assert!(!outside.join("todos.json").exists());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn malformed_or_oversized_files_are_ignored() {
        let root = temp_root("badfile");
        let path = root.join(TODO_FILE);
        let _ = fs::create_dir_all(path.parent().unwrap_or(&root));
        let _ = fs::write(&path, "not json");
        assert!(read_todos(&root).is_empty());
        let _ = fs::write(
            &path,
            serde_json::json!({"todos": [{"content": "", "status": "pending"}]}).to_string(),
        );
        assert!(read_todos(&root).is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
