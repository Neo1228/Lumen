//! The shell tool of a provider's agent starts its commands through the launcher.

use std::path::Path;

use lumen_common::testutil::{TestDir, write_script};
use serde_json::json;

use super::approval::execute_tool;
use crate::types::HarnessMode;

#[test]
fn a_command_of_a_providers_agent_starts_through_the_launcher() {
    let dir = TestDir::with_prefix("lumen-provider", "launcher");
    let log = dir.join("launched");
    let stand_in = dir.join("launcher");
    // As the launcher: a flag and a token, then the command.
    write_script(
        &stand_in,
        &format!(
            "#!/bin/sh\necho \"$1 $3\" >> '{}'\nshift 2\nexec \"$@\"\n",
            log.display()
        ),
    );
    lumen_common::proc::use_launcher_for_tests(Some(&stand_in));
    let root: &Path = &dir;
    execute_tool(
        root,
        HarnessMode::Full,
        "run_command",
        &json!({"command": "true"}),
    );
    lumen_common::proc::use_launcher_for_tests(None);
    let launched = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(launched.starts_with("__lumen-detach "), "{launched}");
}
