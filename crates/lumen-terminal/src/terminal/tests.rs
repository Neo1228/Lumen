//! Session tests: PTY I/O, resize, exit handling and process-tree kill.

use super::*;
use lumen_common::testutil::{is_pid_alive as pid_alive, wait_for};

/// Spawn `/bin/sh` on a PTY. A missing PTY is an environment error, not a pass.
#[cfg(unix)]
fn spawn_shell(rows: u16, cols: u16) -> TerminalSession {
    let cwd = std::env::temp_dir();
    match TerminalSession::spawn_program(&cwd, "/bin/sh", rows, cols) {
        Ok(session) => session,
        Err(error) => panic!("cannot spawn /bin/sh on a pty (is /dev/ptmx available?): {error}"),
    }
}

#[test]
fn a_pane_keeps_the_users_environment_but_not_an_outer_lumens_token() {
    #[expect(clippy::disallowed_methods, reason = "a builder that is never spawned")]
    let mut cmd = CommandBuilder::new("shell");
    // What this process might have inherited: the user's own keys, and an outer Lumen's tokens.
    cmd.env("ANTHROPIC_API_KEY", "user-key");
    cmd.env("LUMEN_IPC_TOKEN", "user-token");
    cmd.env("LUMEN_AGENT_HOOK_TOKEN", "outer-hook");
    cmd.env("LUMEN_ASKPASS", "127.0.0.1:1#outer");
    cmd.env("LUMEN_GITEA_TOKEN", "app-only");
    set_pane_env(&mut cmd, &[("LUMEN_PANE_KEY", "pane:1")]);
    let get = |name: &str| cmd.get_env(name).and_then(std::ffi::OsStr::to_str);
    assert_eq!(get("ANTHROPIC_API_KEY"), Some("user-key"));
    assert_eq!(get("LUMEN_IPC_TOKEN"), Some("user-token"));
    assert_eq!(get("LUMEN_AGENT_HOOK_TOKEN"), None);
    assert_eq!(get("LUMEN_ASKPASS"), None);
    assert_eq!(get("LUMEN_GITEA_TOKEN"), None);
    assert_eq!(get("LUMEN_PANE_KEY"), Some("pane:1"));
    set_pane_env(&mut cmd, &[("LUMEN_AGENT_HOOK_TOKEN", "this-app")]);
    assert_eq!(
        cmd.get_env("LUMEN_AGENT_HOOK_TOKEN")
            .and_then(std::ffi::OsStr::to_str),
        Some("this-app")
    );
}

/// Real shells: what the app holds does not reach a pane, what a login shell's profile exports does.
#[test]
#[cfg(unix)]
fn a_pane_shell_gets_lumens_credentials_only_from_the_users_profile() {
    let home = lumen_common::testutil::short_temp_dir();
    std::fs::write(
        home.join(".profile"),
        "export LUMEN_GITEA_TOKEN=from-profile\n",
    )
    .expect("profile");
    let app = [
        "LUMEN_REMOTE_PASSWORD",
        "LUMEN_GITEA_TOKEN",
        "LUMEN_UPDATE_KEY",
        "MY_PROJECT_VAR",
    ]
    .map(|name| (name.into(), "set".into()));
    let script = "echo \"got:${LUMEN_REMOTE_PASSWORD-none}:${LUMEN_GITEA_TOKEN-none}:\
                  ${LUMEN_UPDATE_KEY-none}:${MY_PROJECT_VAR-none}.\"; exec cat";
    let home_dir = home.to_str().expect("UTF-8 temp dir");
    for (args, expected) in [
        (vec!["-c", script], "got:none:none:none:set."),
        (vec!["-l", "-c", script], "got:none:from-profile:none:set."),
    ] {
        let mut session = TerminalSession::spawn_inheriting(
            &home,
            "/bin/sh",
            &args,
            &app,
            &[("HOME", home_dir)],
            12,
            60,
            TerminalConfig::default(),
        )
        .expect("spawn");
        wait_for(expected, || {
            session.poll();
            session.transcript(200).join("\n").contains(expected)
        });
        session.kill();
    }
}

#[test]
#[cfg(unix)]
fn pty_echoes_command_output() {
    let mut session = spawn_shell(20, 80);
    session.write(b"echo LUMEN_PTY_OK\n");
    wait_for("the echoed command output", || {
        session.poll();
        session.lines().join("\n").matches("LUMEN_PTY_OK").count() >= 2
    });
}

/// Start a shell with a background job and return the session and the job pid.
#[cfg(unix)]
fn shell_with_background_job() -> (TerminalSession, u32) {
    shell_running(b"sleep 997 &\n")
}

/// The pid in a `BGPID=<pid>=END` line, which an interactive shell may prefix with its prompt.
#[cfg(unix)]
fn background_pid(line: &str) -> Option<u32> {
    let start = line.find("BGPID=")? + "BGPID=".len();
    let rest = &line[start..];
    let end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse::<u32>().ok()
}

/// Start a shell, send `start` (it must background a job) and return the
/// session and the job's pid.
#[cfg(unix)]
fn shell_running(start: &[u8]) -> (TerminalSession, u32) {
    let mut session = spawn_shell(20, 120);
    session.write(start);
    session.write(b"echo BGPID=$!=END\n");
    let mut found = None;
    wait_for("the shell to print the background pid", || {
        session.poll();
        found = session.lines().iter().find_map(|line| background_pid(line));
        found.is_some()
    });
    let Some(pid) = found else {
        panic!("background pid missing after the wait succeeded");
    };
    (session, pid)
}

/// Wait until `pid` is gone.
#[cfg(unix)]
fn wait_gone(pid: u32, what: &str) {
    wait_for(what, || !pid_alive(pid));
}

#[test]
#[cfg(unix)]
fn dropping_a_session_leaves_no_background_children() {
    let (session, pid) = shell_with_background_job();
    assert!(pid_alive(pid));
    drop(session);
    wait_gone(pid, "background child leaked after drop");
}

#[test]
#[cfg(unix)]
fn kill_reaps_the_whole_process_tree() {
    let (mut session, pid) = shell_with_background_job();
    session.kill();
    wait_gone(pid, "background child leaked after kill");
}

#[test]
#[cfg(unix)]
fn kill_reaches_job_control_jobs_that_a_hangup_would_miss() {
    // `set -m` moves the job into its own process group.
    let (mut session, pid) = shell_running(b"set -m; sleep 996 &\n");
    assert!(pid_alive(pid));
    session.kill();
    wait_gone(pid, "job-control job leaked after kill");
}

#[test]
#[cfg(unix)]
fn foreground_busy_tracks_a_running_command() {
    let mut session = spawn_shell(20, 80);
    // An idle prompt is not busy; wait for the shell to have started first.
    session.write(b"echo READY\n");
    wait_for("the shell prompt", || {
        session.poll();
        session.lines().join("\n").matches("READY").count() >= 2
    });
    // Readiness is already latched by the polling above: an idle shell is not busy.
    assert!(!session.foreground_busy());
    session.write(b"sleep 600\n");
    wait_for("a foreground sleep to read as busy", || {
        session.foreground_busy()
    });
    session.kill();
}

#[test]
fn spawn_reports_a_missing_program_or_working_directory() {
    let cwd = std::env::temp_dir();
    let missing = TerminalSession::spawn_program(&cwd, "/definitely/not/a/shell", 20, 80);
    assert!(missing.is_err(), "missing program must fail to spawn");
    let bad_cwd = Path::new("/definitely/not/a/dir");
    assert!(TerminalSession::spawn_program(bad_cwd, "/bin/sh", 20, 80).is_err());
}

#[test]
fn resize_clamps_and_ignores_unchanged_grid() {
    let mut session = spawn_shell(20, 80);
    assert_eq!((session.rows, session.cols), (20, 80));
    session.resize(20, 80);
    assert_eq!(session.screen_cells().len(), 20);
    assert_eq!(session.screen_cells()[0].len(), 80);
    session.resize(1, 1);
    assert_eq!((session.rows, session.cols), (6, 30));
    session.resize(999, 999);
    assert_eq!((session.rows, session.cols), (80, 240));
    assert_eq!(session.screen_cells().len(), 80);
    session.resize(80, 240);
    assert_eq!(session.screen_cells().len(), 80);
    session.kill();
}

/// Print `count` numbered rows plus one URL in a fresh shell and wait for the last one.
#[cfg(unix)]
fn session_with_history(count: u32) -> TerminalSession {
    let mut session = spawn_shell(6, 60);
    session.write(
        format!("i=0; while [ $i -lt {count} ]; do echo row$i; i=$((i+1)); done; echo https://lumen.test/x; echo DONE\n")
            .as_bytes(),
    );
    wait_for("the history to print", || {
        session.poll();
        session.lines().iter().any(|line| line.trim() == "DONE")
    });
    session
}

#[test]
#[cfg(unix)]
fn find_reveals_old_output_and_link_at_finds_a_printed_url() {
    let mut session = session_with_history(60);
    let hits = session.find("row3");
    assert!(hits.len() >= 11, "row3, row30..row39: {}", hits.len());
    let first = &hits[0];
    session.reveal_line(first.line);
    assert!(session.view_offset() > 0);
    let shown = session
        .screen_cells()
        .iter()
        .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(shown.contains("row3"), "the match is on screen: {shown}");

    session.scroll_to_bottom();
    let row = session
        .lines()
        .iter()
        .position(|line| line.starts_with("https://lumen.test/x"))
        .and_then(|row| u16::try_from(row).ok())
        .unwrap_or(u16::MAX);
    assert_eq!(
        session.link_at(row, 3).map(|link| link.target).as_deref(),
        Some("https://lumen.test/x")
    );
    assert_eq!(session.link_at(row, 40), None);
    assert_eq!(session.links().len(), 1);
}
