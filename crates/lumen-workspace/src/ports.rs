//! Listening TCP ports owned by processes that run inside a workspace.
//!
//! `lsof` finds the listeners (macOS, and Linux where it is installed); `ss` is the Linux
//! fallback. A listener belongs to the workspace its process runs in (its current directory),
//! so a dev server started in a worktree shows up under that worktree. Everything here blocks on
//! child processes: call it from a worker.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

const TOOL_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_BYTES: usize = 512 * 1024;
const GRACE: Duration = Duration::from_millis(300);
/// Most listeners reported from one scan.
const MAX_PORTS: usize = 64;

/// One listening socket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
    /// Executable name.
    pub process: String,
    /// Bound address (`127.0.0.1`, `*`, `::1`).
    pub address: String,
}

/// A listener that runs inside one of the workspaces handed to [`scan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePort {
    pub listener: Listener,
    /// The workspace (one of the paths given to [`scan`]) the process runs in.
    pub workspace: PathBuf,
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = proc::spawn_group(&mut command).ok()?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: TOOL_TIMEOUT,
            max_bytes: MAX_BYTES,
            grace: GRACE,
            timeout_grace: GRACE,
        },
    );
    match captured.outcome {
        // `lsof` exits 1 when nothing matches; its output is still the answer.
        WaitOutcome::Exited(_) => Some(String::from_utf8_lossy(&captured.stdout).into_owned()),
        WaitOutcome::TimedOut | WaitOutcome::Failed(_) => None,
    }
}

/// Split `127.0.0.1:3000`, `*:3000`, `[::1]:3000` and `::1.3000` into address and port.
fn split_address(text: &str) -> Option<(String, u16)> {
    let text = text.trim();
    let text = text.split("->").next().unwrap_or(text);
    let (address, port) = text.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    Some((address.trim_matches(['[', ']']).to_owned(), port))
}

/// Parse `lsof -nP -iTCP -sTCP:LISTEN -Fpcn`.
#[must_use]
pub fn parse_lsof_listeners(text: &str) -> Vec<Listener> {
    let mut out = Vec::new();
    let (mut pid, mut process) = (0u32, String::new());
    for line in text.lines() {
        let Some(tag) = line.chars().next() else {
            continue;
        };
        let value = &line[tag.len_utf8()..];
        match tag {
            'p' => {
                pid = value.parse().unwrap_or(0);
                process.clear();
            }
            'c' => value.clone_into(&mut process),
            'n' if pid != 0 => {
                if let Some((address, port)) = split_address(value) {
                    out.push(Listener {
                        port,
                        pid,
                        process: process.clone(),
                        address,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Parse `ss -ltnpH` (Linux).
#[must_use]
pub fn parse_ss_listeners(text: &str) -> Vec<Listener> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(local) = fields.nth(3) else {
            continue;
        };
        let Some((address, port)) = split_address(local) else {
            continue;
        };
        let Some(users) = line.split("users:").nth(1) else {
            continue;
        };
        let process = users.split('"').nth(1).unwrap_or_default().to_owned();
        let pid = users
            .split("pid=")
            .nth(1)
            .and_then(|rest| rest.split([',', ')']).next())
            .and_then(|digits| digits.parse().ok());
        if let Some(pid) = pid {
            out.push(Listener {
                port,
                pid,
                process,
                address,
            });
        }
    }
    out
}

/// Parse `lsof -a -d cwd -Fpn`: pid to current directory.
#[must_use]
pub fn parse_lsof_cwds(text: &str) -> HashMap<u32, PathBuf> {
    let mut out = HashMap::new();
    let mut pid = 0u32;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse().unwrap_or(0);
        } else if let Some(path) = line.strip_prefix('n')
            && pid != 0
        {
            out.insert(pid, PathBuf::from(path));
        }
    }
    out
}

fn listeners() -> Vec<Listener> {
    let from_lsof = run("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"])
        .map(|text| parse_lsof_listeners(&text))
        .unwrap_or_default();
    if !from_lsof.is_empty() {
        return from_lsof;
    }
    run("ss", &["-ltnpH"])
        .map(|text| parse_ss_listeners(&text))
        .unwrap_or_default()
}

fn cwds(pids: &BTreeSet<u32>) -> HashMap<u32, PathBuf> {
    let mut out = HashMap::new();
    #[cfg(target_os = "linux")]
    for pid in pids {
        if let Ok(path) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
            out.insert(*pid, path);
        }
    }
    if out.is_empty() && !pids.is_empty() {
        let list = pids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if let Some(text) = run("lsof", &["-nP", "-a", "-d", "cwd", "-p", &list, "-Fpn"]) {
            out = parse_lsof_cwds(&text);
        }
    }
    out
}

/// The deepest of `workspaces` that contains `cwd`.
fn owner<'a>(workspaces: &'a [PathBuf], cwd: &Path) -> Option<&'a PathBuf> {
    workspaces
        .iter()
        .filter(|workspace| cwd.starts_with(workspace))
        .max_by_key(|workspace| workspace.as_os_str().len())
}

/// Listening ports of processes that run inside one of `workspaces`, lowest port first.
#[must_use]
pub fn scan(workspaces: &[PathBuf]) -> Vec<WorkspacePort> {
    let found = listeners();
    let pids: BTreeSet<u32> = found.iter().map(|listener| listener.pid).collect();
    let cwds = cwds(&pids);
    let mut seen = BTreeSet::new();
    let mut out: Vec<WorkspacePort> = found
        .into_iter()
        .filter_map(|listener| {
            let cwd = cwds.get(&listener.pid)?;
            let workspace = owner(workspaces, cwd)?.clone();
            seen.insert((listener.port, listener.pid))
                .then_some(WorkspacePort {
                    listener,
                    workspace,
                })
        })
        .collect();
    out.sort_by_key(|entry| (entry.listener.port, entry.listener.pid));
    out.truncate(MAX_PORTS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsof_output_lists_each_bound_address() {
        let text = "p123\ncnode\nn*:3000\nn127.0.0.1:3001\np456\ncpostgres\nn[::1]:5432\n";
        let found = parse_lsof_listeners(text);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].process, "node");
        assert_eq!((found[0].port, found[0].address.as_str()), (3000, "*"));
        assert_eq!(found[2].address, "::1");
        assert_eq!(found[2].pid, 456);
    }

    #[test]
    fn ss_output_reads_pid_and_name() {
        let text = "LISTEN 0 511 127.0.0.1:3000 0.0.0.0:* users:((\"node\",pid=1234,fd=19))\nLISTEN 0 4096 [::]:22 [::]:*\n";
        let found = parse_ss_listeners(text);
        assert_eq!(
            found,
            vec![Listener {
                port: 3000,
                pid: 1234,
                process: "node".to_owned(),
                address: "127.0.0.1".to_owned()
            }]
        );
    }

    #[test]
    fn cwd_lines_map_pids_to_directories() {
        let cwds = parse_lsof_cwds("p10\nn/work/app\np11\nn/\n");
        assert_eq!(cwds.get(&10), Some(&PathBuf::from("/work/app")));
        assert_eq!(cwds.get(&11), Some(&PathBuf::from("/")));
    }

    #[test]
    fn the_deepest_workspace_owns_a_process() {
        let spaces = vec![PathBuf::from("/w/repo"), PathBuf::from("/w/repo/wt")];
        assert_eq!(
            owner(&spaces, Path::new("/w/repo/wt/src")),
            Some(&PathBuf::from("/w/repo/wt"))
        );
        assert_eq!(owner(&spaces, Path::new("/elsewhere")), None);
    }

    #[test]
    fn a_real_listener_is_found_in_its_workspace() {
        let Ok(socket) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let Ok(addr) = socket.local_addr() else {
            return;
        };
        let Ok(cwd) = std::env::current_dir() else {
            return;
        };
        let found = scan(std::slice::from_ref(&cwd));
        // Skipped where neither lsof nor ss exists; where it works this process must be listed.
        if lsof_available() {
            assert!(
                found
                    .iter()
                    .any(|entry| entry.listener.port == addr.port() && entry.workspace == cwd),
                "listener {} missing from {found:?}",
                addr.port()
            );
        }
    }

    fn lsof_available() -> bool {
        run("lsof", &["-v"]).is_some()
    }
}
