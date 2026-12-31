//! What a task's work came to in git.

use serde::{Deserialize, Serialize};

/// Most paths of a result that are kept by name.
pub const MAX_RESULT_FILES: usize = 200;

/// The commit a task produced and what a person should know about it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskResult {
    /// The commit the agent started from.
    pub start: String,
    pub commit: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default)]
    pub file_count: u64,
    /// Lines of text files the commit adds and removes.
    #[serde(default)]
    pub lines_added: u64,
    #[serde(default)]
    pub lines_removed: u64,
    /// New files that are in the worktree and not in the commit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    /// Ignored files the worktree holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
    /// Why the commit may not be all of the work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete: Vec<String>,
    /// Existing tests changed or removed, and changed files that decide what a check runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks_changed: Vec<String>,
    /// Test files the task added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_tests: Vec<String>,
    /// The added tests pass on the code from before the task too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tests_prove_nothing: bool,
    /// Files that conflict when the result is merged into the run's base branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts_with_base: Vec<String>,
    /// Other tasks of the run whose results conflict with this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts_with: Vec<String>,
    /// Merges git could not try, each with its reason: whether they conflict is not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts_unknown: Vec<String>,
    /// A person has looked and lets the tasks that depend on this one start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accepted: bool,
}

impl TaskResult {
    /// Why tasks that depend on this one wait for a person; `None` when they do not.
    #[must_use]
    pub fn holds(&self) -> Option<String> {
        if self.accepted {
            return None;
        }
        let mut why = Vec::new();
        for (what, list) in [
            ("changed tests or check files", &self.checks_changed),
            ("files left out", &self.left_out),
            ("incomplete", &self.incomplete),
        ] {
            if !list.is_empty() {
                let shown: Vec<&str> = list.iter().take(5).map(String::as_str).collect();
                why.push(format!("{what}: {}", shown.join(", ")));
            }
        }
        (!why.is_empty()).then(|| why.join("; "))
    }
}

/// What the results of a run come to together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combined {
    /// The tasks whose results are in it.
    pub tasks: Vec<String>,
    /// The commit that holds all of them; `None` when two of them conflict.
    pub commit: Option<String>,
    /// The first task that does not merge with those before it, and the files.
    pub conflict: Option<(String, Vec<String>)>,
    /// Its gates ran on exactly this commit: only true for a single result.
    pub tested: bool,
}
