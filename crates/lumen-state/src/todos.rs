//! Workspace todo list mirrored from `<workspace>/.lumen/todos.json` for the chat todo panel.

use lumen_provider::todo::{TodoItem, read_todos};

use crate::State;

impl State {
    /// Current workspace todo list (empty when none has been written).
    pub fn todos(&self) -> &[TodoItem] {
        &self.todos
    }

    /// Re-read the todo file when the workspace or file modification time changed.
    pub(crate) fn sync_todos(&mut self) -> bool {
        let path = self.cwd.join(lumen_provider::todo::TODO_FILE);
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some((loaded_path, loaded_stamp)) = &self.todos_stamp
            && loaded_path == &self.cwd
            && loaded_stamp == &stamp
        {
            return false;
        }
        let items = if path.is_file() {
            read_todos(&self.cwd)
        } else {
            Vec::new()
        };
        let changed = items != self.todos;
        self.todos = items;
        self.todos_stamp = Some((self.cwd.clone(), stamp));
        changed
    }

    /// Force a todo reload on the next tick (after a `todo` tool event or a workspace switch).
    pub(crate) fn invalidate_todos(&mut self) {
        self.todos_stamp = None;
    }

    /// True when the workspace has a non-empty todo list.
    pub fn has_todos(&self) -> bool {
        !self.todos.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;
    use lumen_provider::todo::TodoStatus;

    #[test]
    fn todo_file_changes_appear_in_state_and_clear_on_workspace_switch() {
        let dir = TestDir::with_prefix("lumen-todos", "sync").canonical();
        let workspace = dir.join("workspace");
        let other = dir.join("other");
        let _ = std::fs::create_dir_all(&workspace);
        let _ = std::fs::create_dir_all(&other);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&workspace);
        assert!(state.todos().is_empty());
        assert!(!state.has_todos());

        let items = vec![
            TodoItem {
                content: "Write tests".into(),
                status: TodoStatus::Completed,
            },
            TodoItem {
                content: "Ship".into(),
                status: TodoStatus::InProgress,
            },
        ];
        lumen_provider::todo::save_todos(&workspace, &items).expect("save todos");
        state.invalidate_todos();
        assert!(state.sync_todos());
        assert!(state.has_todos());
        assert_eq!(state.todos().len(), 2);
        assert_eq!(state.todos()[1].status, TodoStatus::InProgress);

        // A second sync with no file change reports nothing new.
        assert!(!state.sync_todos());

        state.set_workspace(&other);
        assert!(state.sync_todos());
        assert!(state.todos().is_empty());
    }
}
