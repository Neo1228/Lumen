//! Bounded helper commands for background workers.

use std::process::Stdio;

/// Run `program` with no input and no error output, returning what it wrote to stdout. Blocks until
/// the child exits: call only from a worker thread. `None` when the program cannot be started.
#[must_use]
pub fn stdout_of(program: &str, args: &[&str]) -> Option<String> {
    let output = lumen_common::proc::command(lumen_common::host::program(program))
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}
