//! The daemon over a real named pipe: attach, detach, reattach, the token and shutdown.

use std::path::Path;
use std::time::Duration;

use super::agent::{self, AgentEvent, AgentProgram};
use super::server::{ServerConfig, run_with};
use super::{PersistTarget, Program, shutdown, socket_path, status, transport};
use crate::terminal::{TerminalConfig, TerminalSession};
use lumen_common::testutil::{TestDir, wait_for};

fn fast() -> ServerConfig {
    ServerConfig {
        idle_exit: Duration::from_secs(120),
        detached_ttl: Duration::from_secs(120),
        exited_keep: Duration::from_secs(120),
        tick: Duration::from_millis(40),
        pipe_idle: Duration::from_secs(120),
        pipe_log_bytes: 1 << 20,
        protocol: super::proto::PROTO_VERSION,
        write_timeout: Duration::from_secs(10),
    }
}

fn target(dir: &Path, key: &str) -> PersistTarget {
    PersistTarget {
        data_dir: dir.to_path_buf(),
        key: key.to_owned(),
        launch: None,
        replace: false,
    }
}

fn wait_text(session: &mut TerminalSession, needle: &str) {
    wait_for(needle, || {
        session.poll();
        session.transcript(200).join("\n").contains(needle)
    });
}

#[test]
fn a_session_survives_detach_and_reattaches_over_the_pipe() {
    let dir = TestDir::with_prefix("lumen-ptyd", "pipe");
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_for("daemon", || transport::connect(&dir).is_ok());
    assert!(socket_path(&dir).is_file());

    let cwd = dir.to_path_buf();
    let run = Program {
        cwd: &cwd,
        program: "cmd",
        args: &["/Q", "/K", "echo before-quit"],
        env: &[],
        rows: 12,
        cols: 60,
    };
    let mut first =
        TerminalSession::spawn_persistent(&target(&dir, "pane-1"), &run, TerminalConfig::default())
            .expect("spawn");
    assert_eq!(first.persistent_key(), Some("pane-1"));
    wait_text(&mut first, "before-quit");
    drop(first);
    wait_for("detached", || {
        status(&dir).is_ok_and(|report| report.sessions.len() == 1 && !report.sessions[0].attached)
    });

    let mut second = TerminalSession::attach_persistent(
        &target(&dir, "pane-1"),
        (12, 60),
        TerminalConfig::default(),
    )
    .expect("attach");
    wait_text(&mut second, "before-quit");
    second.write(b"echo after-%COMPUTERNAME:~0,0%reattach\r");
    wait_text(&mut second, "after-reattach");

    drop(second);

    // A wrong token is answered with a refusal, never with sessions.
    let token = dir.join("ptyd").join("token");
    let right = std::fs::read_to_string(&token).expect("token");
    std::fs::write(&token, "wrong").expect("token");
    assert!(status(&dir).is_err());
    std::fs::write(&token, right).expect("token");
    shutdown(&dir).expect("shutdown");
    server.join().expect("thread").expect("daemon");
}

#[test]
fn shutdown_removes_the_endpoint() {
    let dir = TestDir::with_prefix("lumen-ptyd", "stop");
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_for("daemon", || transport::connect(&dir).is_ok());
    shutdown(&dir).expect("shutdown");
    server.join().expect("thread").expect("daemon");
    assert!(!socket_path(&dir).exists());
    assert!(transport::connect(&dir).is_err());
}

#[test]
fn an_agent_session_has_one_holder_and_replays_over_the_pipe() {
    let dir = TestDir::with_prefix("lumen-ptyd", "agent");
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_for("daemon", || transport::connect(&dir).is_ok());

    let cwd = dir.to_path_buf();
    let args = [
        "/Q".to_owned(),
        "/C".to_owned(),
        "echo ready& set /p line=".to_owned(),
    ];
    let env: Vec<(String, String)> = lumen_core::proc::login_env::vars().collect();
    let program = AgentProgram {
        cwd: &cwd,
        program: "cmd",
        args: &args,
        env: &env,
    };
    let mut first = agent::start(&target(&dir, "agent-1"), &program).expect("start");
    assert_eq!(first.events.next_event(), Some(AgentEvent::Live));
    assert!(matches!(
        first.events.next_event(),
        Some(AgentEvent::Line { client: false, text }) if text.starts_with("ready")
    ));
    assert!(agent::attach(&dir, "agent-1").is_err(), "one holder");
    first.control.close();
    wait_for("detached", || {
        agent::list(&dir).is_ok_and(|all| all.len() == 1 && !all[0].attached)
    });

    let mut second = agent::attach(&dir, "agent-1").expect("attach");
    assert!(matches!(
        second.events.next_event(),
        Some(AgentEvent::Line { client: false, text }) if text.starts_with("ready")
    ));
    second.control.stop();
    wait_for("forgotten", || {
        agent::list(&dir).is_ok_and(|all| all.is_empty())
    });
    shutdown(&dir).expect("shutdown");
    server.join().expect("thread").expect("daemon");
}
