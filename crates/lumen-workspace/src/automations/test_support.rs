//! Shared fixtures for the automation module tests.

use super::{Automation, AutomationStore, store};
use lumen_common::testutil::TestDir;

pub(super) fn temp_dir(label: &str) -> TestDir {
    TestDir::new(label)
}

pub(super) fn dummy() -> Automation {
    Automation {
        id: String::new(),
        name: String::new(),
        schedule: "0 0 * * *".to_string(),
        workspace: "/tmp".to_string(),
        prompt: "prompt".to_string(),
        precheck: String::new(),
        enabled: false,
        last_run_unix: None,
        fresh_worktree: false,
        agent: String::new(),
    }
}

pub(super) fn must_add(
    store: &mut AutomationStore,
    name: &str,
    schedule: &str,
    workspace: &str,
    prompt: &str,
    precheck: &str,
) -> Automation {
    let result = store::add(store, name, schedule, workspace, prompt, precheck);
    assert!(result.is_ok(), "add failed: {result:?}");
    result.unwrap_or_else(|_| dummy())
}
