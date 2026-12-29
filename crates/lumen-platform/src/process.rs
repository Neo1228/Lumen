//! Bounded helper commands for background workers.

use std::path::PathBuf;
use std::process::{Command, Stdio};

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

/// The program `name` found on the login `PATH`, when this host may run it.
pub fn find_program(name: &str) -> Option<PathBuf> {
    lumen_core::proc::find_on_path(
        name,
        &lumen_common::proc::login_env::var_os(lumen_core::env::PATH)?,
    )
    .filter(|path| lumen_common::host::allows(path))
}

/// Spawn a short-lived launcher process and reap it off the UI thread (a dropped `Child`
/// stays a zombie on Unix until the editor exits).
pub fn spawn_reaped(mut command: Command) -> Option<u32> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let pid = child.id();
    let _ = std::thread::Builder::new()
        .name("reap-launcher".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    Some(pid)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;

    /// A dropped `Child` stays a zombie after it exits; `spawn_reaped` must collect it.
    #[cfg(unix)]
    #[test]
    fn launcher_children_are_reaped_not_left_zombies() {
        let pid = spawn_reaped(lumen_common::proc::command("true")).expect("spawn true");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let output = lumen_common::proc::command("ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output();
            let stat = output
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                .unwrap_or_default();
            if stat.is_empty() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "child {pid} was not reaped: {stat}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
