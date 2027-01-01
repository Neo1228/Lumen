//! Real daemon over a real socket: attach, detach, reattach, close, shutdown, idle exit, auth
//! and protocol mismatch, and the agent sessions over pipes.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::agent::{self, AgentEvent, AgentProgram, AgentSession};
use super::proto::{self, Request, Response};
use super::server::{Hub, ServerConfig, Session, lock, run_with};
use super::{PersistTarget, Program, kill_session, shutdown, socket_path, status};
use crate::terminal::{TerminalConfig, TerminalSession};
use lumen_common::testutil::{is_pid_alive, short_temp_dir, wait_for};

fn fast() -> ServerConfig {
    ServerConfig {
        idle_exit: Duration::from_secs(120),
        detached_ttl: Duration::from_secs(120),
        exited_keep: Duration::from_secs(120),
        tick: Duration::from_millis(40),
        pipe_idle: Duration::from_secs(120),
        pipe_log_bytes: 1 << 20,
        protocol: proto::PROTO_VERSION,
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

fn spawn_cat(dir: &Path, key: &str) -> TerminalSession {
    let cwd = dir.to_path_buf();
    let run = Program {
        cwd: &cwd,
        program: "/bin/sh",
        args: &["-c", "printf 'before-quit\\n'; exec cat"],
        env: &[],
        rows: 12,
        cols: 60,
    };
    TerminalSession::spawn_persistent(&target(dir, key), &run, TerminalConfig::default())
        .unwrap_or_else(|err| panic!("daemon spawn failed: {err}"))
}

fn text(session: &mut TerminalSession) -> String {
    session.poll();
    session.transcript(200).join("\n")
}

fn wait_text(session: &mut TerminalSession, needle: &str) {
    wait_for(needle, || text(session).contains(needle));
}

fn wait_socket(dir: &Path) {
    let socket = socket_path(dir);
    wait_for("daemon socket", || UnixStream::connect(&socket).is_ok());
}

#[test]
fn a_session_survives_detach_and_reattaches_with_screen_and_process() {
    let dir = short_temp_dir();
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_socket(&dir);

    let mut first = spawn_cat(&dir, "pane-1");
    assert_eq!(first.persistent_key(), Some("pane-1"));
    wait_text(&mut first, "before-quit");
    first.write(b"typed-before\n");
    wait_text(&mut first, "typed-before");
    let pid = first.process_id().expect("shell pid");
    // Closing the pane (app quit) detaches: the shell keeps running.
    drop(first);
    assert!(is_pid_alive(pid), "the shell must outlive its client");
    wait_for("detached", || {
        status(&dir).is_ok_and(|report| report.sessions.len() == 1 && !report.sessions[0].attached)
    });

    let mut second = TerminalSession::attach_persistent(
        &target(&dir, "pane-1"),
        (12, 60),
        TerminalConfig::default(),
    )
    .expect("reattach");
    assert_eq!(second.process_id(), Some(pid));
    wait_text(&mut second, "before-quit");
    assert!(text(&mut second).contains("typed-before"));
    second.write(b"typed-after\n");
    wait_text(&mut second, "typed-after");

    // An explicit close ends the shell and the daemon forgets the session.
    second.kill();
    wait_for("shell gone", || !is_pid_alive(pid));
    drop(second);
    wait_for("session forgotten", || {
        status(&dir).is_ok_and(|report| report.sessions.is_empty())
    });

    shutdown(&dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
    assert!(!socket_path(&dir).exists());
}

#[test]
fn shutdown_kills_every_shell_so_nothing_is_orphaned() {
    let dir = short_temp_dir();
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_socket(&dir);
    let mut session = spawn_cat(&dir, "main");
    wait_text(&mut session, "before-quit");
    let pid = session.process_id().expect("shell pid");
    drop(session);
    assert!(is_pid_alive(pid));
    shutdown(&dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
    wait_for("shell reaped with its daemon", || !is_pid_alive(pid));
}

#[test]
fn a_detached_session_is_ended_after_its_ttl_and_the_daemon_idles_out() {
    let dir = short_temp_dir();
    let config = ServerConfig {
        idle_exit: Duration::from_millis(400),
        detached_ttl: Duration::from_millis(300),
        exited_keep: Duration::from_millis(300),
        tick: Duration::from_millis(30),
        pipe_idle: Duration::from_secs(120),
        pipe_log_bytes: 1 << 20,
        protocol: proto::PROTO_VERSION,
        write_timeout: Duration::from_secs(10),
    };
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, config))
    };
    wait_socket(&dir);
    let mut session = spawn_cat(&dir, "main");
    wait_text(&mut session, "before-quit");
    let pid = session.process_id().expect("shell pid");
    drop(session);
    wait_for("orphan reaped by ttl", || !is_pid_alive(pid));
    // No session and no client left: the daemon leaves by itself and removes its socket.
    assert!(server.join().expect("daemon thread").is_ok());
    assert!(!socket_path(&dir).exists());
}

#[test]
fn a_second_daemon_for_the_same_data_dir_exits_at_once_and_an_attached_key_is_not_stolen_by_spawn()
{
    let dir = short_temp_dir();
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_socket(&dir);
    assert!(
        run_with(&dir, fast()).is_ok(),
        "the lock makes the second one return"
    );
    let held = spawn_cat(&dir, "tab");
    let cwd = dir.to_path_buf();
    let run = Program {
        cwd: &cwd,
        program: "/bin/sh",
        args: &["-c", "exec cat"],
        env: &[],
        rows: 12,
        cols: 60,
    };
    // The daemon refuses (the key is attached), so the second spawn falls back to a local shell.
    let local =
        TerminalSession::spawn_persistent(&target(&dir, "tab"), &run, TerminalConfig::default())
            .expect("local fallback");
    assert_eq!(local.persistent_key(), None);
    drop(local);
    // Its owner may replace it, and may reuse the key right after closing it.
    let mut owner = target(&dir, "tab");
    owner.replace = true;
    let mut swapped = TerminalSession::spawn_persistent(&owner, &run, TerminalConfig::default())
        .expect("replace");
    assert_eq!(swapped.persistent_key(), Some("tab"));
    swapped.kill();
    let again =
        TerminalSession::spawn_persistent(&target(&dir, "tab"), &run, TerminalConfig::default())
            .expect("respawn");
    assert_eq!(again.persistent_key(), Some("tab"));
    drop(again);
    drop(swapped);
    drop(held);
    kill_session(&dir, "tab").expect("kill");
    shutdown(&dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
}

#[test]
fn the_socket_is_private_and_a_wrong_token_is_refused() {
    let dir = short_temp_dir();
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_socket(&dir);
    let mode = |path: &Path| std::fs::metadata(path).map(|meta| meta.permissions().mode() & 0o777);
    assert_eq!(mode(&socket_path(&dir)).ok(), Some(0o600));
    assert_eq!(mode(&dir.join("ptyd")).ok(), Some(0o700));
    assert_eq!(mode(&dir.join("ptyd").join("token")).ok(), Some(0o600));

    let right = std::fs::read_to_string(dir.join("ptyd").join("token")).expect("token");
    let hello = |token: String| {
        let mut stream = UnixStream::connect(socket_path(&dir)).expect("connect");
        proto::write_json(
            &mut stream,
            &Request::Hello {
                proto: proto::PROTO_VERSION,
                build: "test".to_owned(),
                token,
            },
        )
        .expect("hello");
        proto::read_json::<Response>(&mut stream).expect("answer")
    };
    // Another token, a part of the right one, and the right one with more after it.
    let near_misses = [
        "guess".to_owned(),
        String::new(),
        right[..right.len() - 1].to_owned(),
        format!("{right}0"),
    ];
    for token in near_misses {
        let answer = hello(token);
        assert!(matches!(answer, Response::Err { .. }), "got {answer:?}");
    }
    let answer = hello(right);
    assert!(matches!(answer, Response::Hello { .. }), "got {answer:?}");
    // Without a hello nothing is served either.
    let mut silent = UnixStream::connect(socket_path(&dir)).expect("connect");
    proto::write_json(&mut silent, &Request::List).expect("list");
    assert!(proto::read_json::<Response>(&mut silent).is_err());

    shutdown(&dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
}

#[test]
fn a_daemon_shell_gets_the_apps_environment_but_no_outer_lumens_token() {
    let app = [
        ("ANTHROPIC_API_KEY", "user-key"),
        ("LUMEN_AGENT_HOOK_TOKEN", "outer-hook"),
        ("LUMEN_ASKPASS", "127.0.0.1:1#outer"),
        ("MY_PROJECT_VAR", "kept"),
        ("=C:", "C:\\"),
    ]
    .map(|(name, value)| (name.into(), value.into()));
    let (vars, raw) =
        super::client::session_env(app.into_iter(), &[("LUMEN_AGENT_HOOK_TOKEN", "this-app")]);
    assert!(raw.is_empty(), "{raw:?}");
    let got: Vec<(&str, &str)> = vars
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("ANTHROPIC_API_KEY", "user-key"),
            ("MY_PROJECT_VAR", "kept"),
            ("LUMEN_AGENT_HOOK_TOKEN", "this-app"),
        ]
    );
}

#[test]
fn a_daemon_shell_gets_none_of_lumens_own_credentials() {
    let dir = short_temp_dir();
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_socket(&dir);
    let cwd = dir.to_path_buf();
    let run = Program {
        cwd: &cwd,
        program: "/bin/sh",
        args: &[
            "-c",
            "echo \"got:${LUMEN_REMOTE_PASSWORD-none}:${LUMEN_GITEA_TOKEN-none}:\
             ${LUMEN_UPDATE_KEY-none}:${MY_PROJECT_VAR-none}.\"; exec cat",
        ],
        env: &[],
        rows: 12,
        cols: 60,
    };
    let app = [
        "LUMEN_REMOTE_PASSWORD",
        "LUMEN_GITEA_TOKEN",
        "LUMEN_UPDATE_KEY",
        "MY_PROJECT_VAR",
    ]
    .map(|name| (OsString::from(name), OsString::from("set")));
    let config = TerminalConfig::default();
    let parts =
        super::client::spawn_parts_from(&target(&dir, "secrets"), &run, config, app.into_iter())
            .expect("spawn");
    let mut session =
        TerminalSession::from_parts(parts, run.rows, run.cols, config).expect("session");
    wait_text(&mut session, "got:none:none:none:set.");
    session.kill();
    drop(session);
    shutdown(&dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
}

#[test]
fn a_daemon_shell_gets_variables_that_are_not_unicode() {
    let dir = short_temp_dir();
    let server = {
        let data = dir.to_path_buf();
        std::thread::spawn(move || run_with(&data, fast()))
    };
    wait_socket(&dir);
    let cwd = dir.to_path_buf();
    let run = Program {
        cwd: &cwd,
        program: "/bin/sh",
        args: &[
            "-c",
            "printf %s \"$LUMEN_TEST_RAW\" | od -An -tx1 | tr -d ' '; exec cat",
        ],
        env: &[],
        rows: 12,
        cols: 60,
    };
    // Only the request can carry it: the daemon's own environment does not have it.
    let app = [(
        OsString::from("LUMEN_TEST_RAW"),
        OsString::from_vec(b"a\xffb".to_vec()),
    )];
    let config = TerminalConfig::default();
    let parts =
        super::client::spawn_parts_from(&target(&dir, "raw"), &run, config, app.into_iter())
            .expect("spawn");
    let mut session =
        TerminalSession::from_parts(parts, run.rows, run.cols, config).expect("session");
    wait_text(&mut session, "61ff62");
    session.kill();
    drop(session);
    shutdown(&dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
}

#[test]
fn a_daemon_of_another_protocol_is_refused_with_a_clear_reason() {
    let dir = short_temp_dir();
    let ptyd = dir.join("ptyd");
    std::fs::create_dir_all(&ptyd).expect("dir");
    std::fs::set_permissions(&ptyd, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    std::fs::write(ptyd.join("token"), "secret").expect("token");
    let socket = socket_path(&dir);
    let listener = UnixListener::bind(&socket).expect("bind");
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).expect("chmod");
    let fake = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = proto::read_json::<Request>(&mut stream);
            let _ = proto::write_json(
                &mut stream,
                &Response::Hello {
                    proto: 999,
                    build: "future".to_owned(),
                    pid: 1,
                    sessions: 0,
                },
            );
            // The client asks the foreign daemon to retire.
            let retire = proto::read_json::<Request>(&mut stream);
            return matches!(retire, Ok(Request::Retire));
        }
        false
    });
    let err = status(&dir).expect_err("mismatch");
    assert!(err.contains("protocol 999"), "got {err}");
    assert!(fake.join().expect("fake daemon"), "retire was requested");
}

#[test]
fn a_daemon_from_before_an_update_keeps_its_shells_and_holds_no_agent() {
    let dir = short_temp_dir();
    let old = ServerConfig {
        protocol: 1,
        write_timeout: Duration::from_secs(10),
        ..fast()
    };
    let server = daemon(&dir, old);
    // The name a protocol 1 daemon listens under.
    assert!(socket_path(&dir).ends_with("ptyd/v1.sock"));
    let mut first = spawn_cat(&dir, "pane-1");
    wait_text(&mut first, "before-quit");
    let pid = first.process_id().expect("shell pid");
    drop(first);

    let report = status(&dir).expect("status");
    assert_eq!(report.protocol, 1);
    assert_eq!(report.sessions.len(), 1);
    assert_eq!(report.sessions[0].key, "pane-1");
    let mut again = TerminalSession::attach_persistent(
        &target(&dir, "pane-1"),
        (12, 60),
        TerminalConfig::default(),
    )
    .expect("rejoin");
    wait_text(&mut again, "before-quit");
    assert_eq!(again.process_id(), Some(pid));

    let args = ["-c".to_owned(), "exec cat".to_owned()];
    let program = AgentProgram {
        cwd: &dir,
        program: "/bin/sh",
        args: &args,
        env: &[],
    };
    let refused = agent::start(&target(&dir, "acp-1"), &program).expect_err("no agents");
    assert!(refused.contains("protocol 1"), "got {refused}");
    assert!(agent::attach(&dir, "acp-1").is_err());
    assert_eq!(agent::list(&dir), Ok(Vec::new()));
    // Refusing agents did not retire it: it still takes a new shell.
    let second = spawn_cat(&dir, "pane-2");
    drop(second);
    drop(again);
    stop_daemon(&dir, server);
}

#[test]
fn a_client_from_before_an_update_is_answered_in_its_own_protocol() {
    let dir = short_temp_dir();
    let server = daemon(&dir, fast());
    let token = std::fs::read_to_string(dir.join("ptyd").join("token")).expect("token");
    let mut stream = UnixStream::connect(socket_path(&dir)).expect("connect");
    proto::write_json(
        &mut stream,
        &Request::Hello {
            proto: 1,
            build: "old".to_owned(),
            token: token.trim().to_owned(),
        },
    )
    .expect("hello");
    let answer = proto::read_json::<Response>(&mut stream).expect("answer");
    assert!(
        matches!(answer, Response::Hello { proto: 1, .. }),
        "got {answer:?}"
    );
    drop(stream);
    stop_daemon(&dir, server);
}

/// A client that joins `key` over a bare socket and reads only when the test does.
fn raw_attach(dir: &Path, key: &str) -> UnixStream {
    let token = std::fs::read_to_string(dir.join("ptyd").join("token")).expect("token");
    let mut stream = UnixStream::connect(socket_path(dir)).expect("connect");
    let hello = Request::Hello {
        proto: proto::PROTO_VERSION,
        build: "test".to_owned(),
        token: token.trim().to_owned(),
    };
    proto::write_json(&mut stream, &hello).expect("hello");
    proto::read_json::<Response>(&mut stream).expect("answer");
    let attach = Request::Attach {
        key: key.to_owned(),
        rows: 12,
        cols: 60,
    };
    proto::write_json(&mut stream, &attach).expect("attach");
    stream
}

/// Start the shell script `script` as the terminal `key` and leave it detached.
fn start_detached_shell(dir: &Path, key: &str, script: &str) {
    let cwd = dir.to_path_buf();
    let run = Program {
        cwd: &cwd,
        program: "/bin/sh",
        args: &["-c", script],
        env: &[],
        rows: 12,
        cols: 60,
    };
    let session =
        TerminalSession::spawn_persistent(&target(dir, key), &run, TerminalConfig::default())
            .expect("daemon spawn");
    wait_for("the daemon's session", || {
        status(dir).is_ok_and(|report| report.sessions.len() == 1)
    });
    drop(session);
}

/// Every new connection asks the table how many sessions there are, so a sweep must not keep it
/// while it waits for a terminal that is busy, being killed for one.
#[test]
fn a_sweep_waiting_for_a_terminal_leaves_the_table_free() {
    let dir = short_temp_dir();
    let term = TerminalSession::spawn_inheriting(
        &dir,
        "/bin/sh",
        &["-c", "read forever"],
        &[],
        &[],
        12,
        60,
        TerminalConfig::default(),
    )
    .expect("shell");
    let session = Arc::new(Session::new(term));
    let hub = Arc::new(Hub {
        sessions: Mutex::new(HashMap::from([("pane".to_owned(), Arc::clone(&session))])),
        pipes: Mutex::default(),
        token: String::new(),
        shutdown: AtomicBool::new(false),
        retiring: AtomicBool::new(false),
        connections: AtomicUsize::new(0),
        config: fast(),
    });
    let busy = lock(&session.term);
    let sweeping = Arc::clone(&hub);
    let sweeper = std::thread::spawn(move || sweeping.sweep());
    wait_for("the sweep to wait without the table", || {
        Arc::strong_count(&session) > 2 && hub.sessions.try_lock().is_ok()
    });
    assert_eq!(hub.session_count(), 1);
    drop(busy);
    assert_eq!(sweeper.join().expect("sweep"), 1);
    lock(&session.term).kill();
}

#[test]
fn a_takeover_from_a_stalled_client_gets_output_at_once() {
    let dir = short_temp_dir();
    // The daemon never gives up on a client that does not read, so any output the second one
    // gets is the takeover's doing.
    let config = ServerConfig {
        write_timeout: Duration::from_secs(60 * 60),
        ..fast()
    };
    let server = daemon(&dir, config);
    start_detached_shell(&dir, "pane-1", "exec seq -f %.0f 1 1000000000");
    let stalled = raw_attach(&dir, "pane-1");
    // Long enough for the socket and the queue behind it to fill.
    std::thread::sleep(Duration::from_secs(1));

    let mut second = TerminalSession::attach_persistent(
        &target(&dir, "pane-1"),
        (12, 60),
        TerminalConfig::default(),
    )
    .expect("take over");
    let newest = |session: &mut TerminalSession| {
        text(session)
            .lines()
            .filter_map(|line| line.trim().parse::<u64>().ok())
            .max()
            .unwrap_or(0)
    };
    wait_for("the replay", || newest(&mut second) > 0);
    let replayed = newest(&mut second);
    // Far past the replayed screen: only live output gets there.
    wait_for("live output", || newest(&mut second) > replayed + 100_000);
    second.kill();
    drop((second, stalled));
    // Killing a shell that still floods lists every process, which on a loaded machine outlasts
    // what a client waits for the daemon to go. The daemon's own end is what counts here.
    if let Err(why) = shutdown(&dir) {
        assert_eq!(why, "the terminal daemon did not stop");
    }
    assert!(server.join().expect("daemon thread").is_ok());
}

#[test]
fn a_stalled_client_still_gets_the_tail_of_a_last_burst() {
    const LAST: u32 = 80_000;
    let dir = short_temp_dir();
    let server = daemon(&dir, fast());
    start_detached_shell(&dir, "pane-1", &format!("read go; seq 1 {LAST}"));
    let mut client = raw_attach(&dir, "pane-1");
    proto::write_bytes(&mut client, true, b"go\n").expect("input");
    // Past the exit grace, with the shell's last output still on its way.
    std::thread::sleep(Duration::from_secs(2));
    client
        .set_read_timeout(Some(Duration::from_secs(15)))
        .expect("timeout");
    let mut bytes = Vec::new();
    loop {
        match proto::read_frame(&mut client).expect("frame") {
            proto::Frame::Output(more) => bytes.extend(more),
            proto::Frame::Json(body) => {
                if matches!(serde_json::from_slice(&body), Ok(Response::Exit { .. })) {
                    break;
                }
            }
            _ => {}
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.split_whitespace().last() == Some(&LAST.to_string()),
        "the tail is missing: {:?}",
        &text[text.len().saturating_sub(80)..]
    );
    stop_daemon(&dir, server);
}

/// A daemon over `dir` with `config`.
fn daemon(dir: &Path, config: ServerConfig) -> std::thread::JoinHandle<Result<(), String>> {
    let data = dir.to_path_buf();
    let server = std::thread::spawn(move || run_with(&data, config));
    wait_socket(dir);
    server
}

fn stop_daemon(dir: &Path, server: std::thread::JoinHandle<Result<(), String>>) {
    shutdown(dir).expect("shutdown");
    assert!(server.join().expect("daemon thread").is_ok());
}

/// Start the shell script `script` as the agent session `key`.
fn start_agent(dir: &Path, key: &str, script: &str, env: &[(String, String)]) -> AgentSession {
    let cwd = dir.to_path_buf();
    let args = ["-c".to_owned(), script.to_owned()];
    let mut vars = vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
    vars.extend_from_slice(env);
    let program = AgentProgram {
        cwd: &cwd,
        program: "/bin/sh",
        args: &args,
        env: &vars,
    };
    agent::start(&target(dir, key), &program).expect("start the agent")
}

fn next(session: &mut AgentSession) -> AgentEvent {
    session.events.next_event().expect("an event")
}

fn said(text: &str) -> AgentEvent {
    AgentEvent::Line {
        client: false,
        text: text.to_owned(),
    }
}

fn say(session: &mut AgentSession, line: &str) {
    use std::io::Write as _;
    writeln!(session.control, "{line}").expect("write to the agent");
}

fn wait_detached(dir: &Path, key: &str) {
    wait_for("detached", || {
        agent::list(dir).is_ok_and(|all| all.iter().any(|one| one.key == key && !one.attached))
    });
}

#[test]
fn an_agent_session_replays_to_one_holder_at_a_time() {
    let dir = short_temp_dir();
    let server = daemon(&dir, fast());
    let env = [("AGENT_SECRET".to_owned(), "s3cr3t-value".to_owned())];
    let script = "echo \"$AGENT_SECRET\"; read a; echo \"got $a\"; read b; echo bye >&2; exit 3";
    let mut first = start_agent(&dir, "acp-1", script, &env);
    // The agent speaks at once: its line is history or live, whichever the daemon saw first.
    let opening = [next(&mut first), next(&mut first)];
    assert!(opening.contains(&AgentEvent::Live), "{opening:?}");
    assert!(opening.contains(&said("s3cr3t-value")), "{opening:?}");
    say(&mut first, "one");
    assert_eq!(next(&mut first), said("got one"));
    let refused = agent::attach(&dir, "acp-1").expect_err("a second client");
    assert!(refused.contains("in use"), "{refused}");
    first.control.keep_note("kept for the next client");
    first.control.close();
    wait_detached(&dir, "acp-1");
    // The environment went over the socket only.
    let ptyd = std::fs::read_dir(dir.join("ptyd")).expect("ptyd");
    for entry in ptyd.flatten() {
        let bytes = std::fs::read(entry.path()).unwrap_or_default();
        assert!(!bytes.windows(12).any(|window| window == b"s3cr3t-value"));
    }

    let mut second = agent::attach(&dir, "acp-1").expect("reattach");
    assert_eq!(second.pid, first.pid);
    assert_eq!(second.note.as_deref(), Some("kept for the next client"));
    assert!(!second.truncated);
    assert_eq!(next(&mut second), said("s3cr3t-value"));
    assert_eq!(
        next(&mut second),
        AgentEvent::Line {
            client: true,
            text: "one".to_owned()
        }
    );
    assert_eq!(next(&mut second), said("got one"));
    assert_eq!(next(&mut second), AgentEvent::Live);
    say(&mut second, "two");
    assert_eq!(
        next(&mut second),
        AgentEvent::Exit {
            code: Some(3),
            stderr: "bye\n".to_owned()
        }
    );
    second.control.stop();
    wait_for("forgotten", || {
        agent::list(&dir).is_ok_and(|all| all.is_empty())
    });
    stop_daemon(&dir, server);
}

/// The pid an `echo $$` agent printed, once the stream is live. The line is replayed before
/// `Live` when the agent printed it before the attach finished, and streamed after it otherwise.
fn live_pid(held: &mut AgentSession) -> u32 {
    let mut pid = None;
    let mut live = false;
    while pid.is_none() || !live {
        match next(held) {
            AgentEvent::Live => live = true,
            AgentEvent::Line { text, .. } => pid = Some(text),
            other => panic!("unexpected {other:?}"),
        }
    }
    pid.unwrap_or_default().parse().expect("pid")
}

#[test]
fn a_quiet_detached_agent_is_ended_and_its_log_is_kept_until_the_detached_limit() {
    let dir = short_temp_dir();
    let config = ServerConfig {
        pipe_idle: Duration::from_millis(200),
        ..fast()
    };
    let server = daemon(&dir, config);
    let mut held = start_agent(&dir, "acp-idle", "echo $$; exec cat", &[]);
    let pid = live_pid(&mut held);
    // A held session is never idle.
    std::thread::sleep(Duration::from_millis(500));
    assert!(is_pid_alive(pid));
    held.control.close();
    wait_for("idle agent ended", || !is_pid_alive(pid));
    wait_for("kept", || {
        agent::list(&dir).is_ok_and(|all| all.len() == 1 && all[0].exited)
    });
    let mut again = agent::attach(&dir, "acp-idle").expect("reattach");
    assert_eq!(next(&mut again), said(&pid.to_string()));
    assert_eq!(next(&mut again), AgentEvent::Live);
    assert!(matches!(next(&mut again), AgentEvent::Exit { .. }));
    again.control.stop();
    stop_daemon(&dir, server);
}

#[test]
fn a_detached_agent_past_the_limit_is_dropped_and_the_daemon_idles_out() {
    let dir = short_temp_dir();
    let config = ServerConfig {
        idle_exit: Duration::from_millis(400),
        detached_ttl: Duration::from_millis(300),
        ..fast()
    };
    let server = daemon(&dir, config);
    let mut held = start_agent(&dir, "acp-ttl", "echo $$; exec cat", &[]);
    let pid = live_pid(&mut held);
    held.control.close();
    wait_for("agent ended", || !is_pid_alive(pid));
    assert!(server.join().expect("daemon thread").is_ok());
    assert!(!socket_path(&dir).exists());
}

#[test]
fn lines_an_agent_has_not_read_yet_are_history_for_the_next_client() {
    let dir = short_temp_dir();
    let config = ServerConfig {
        pipe_log_bytes: 1 << 20,
        ..fast()
    };
    let server = daemon(&dir, config);
    // It never reads: more than a pipe holds keeps the daemon busy writing the first line.
    let mut first = start_agent(&dir, "acp-deaf", "exec sleep 60", &[]);
    assert_eq!(next(&mut first), AgentEvent::Live);
    let long = "x".repeat(300_000);
    say(&mut first, &long);
    say(&mut first, "after");
    first.control.close();
    wait_detached(&dir, "acp-deaf");

    let mut second = agent::attach(&dir, "acp-deaf").expect("reattach");
    for sent in [long.as_str(), "after"] {
        let got = next(&mut second);
        assert!(
            matches!(&got, AgentEvent::Line { client: true, text } if text == sent),
            "a line of {} bytes is missing",
            sent.len()
        );
    }
    assert_eq!(next(&mut second), AgentEvent::Live);
    second.control.stop();
    stop_daemon(&dir, server);
}

#[test]
fn a_full_log_holds_the_agent_back_and_keeps_the_pinned_start() {
    let dir = short_temp_dir();
    let config = ServerConfig {
        pipe_log_bytes: 16 << 10,
        ..fast()
    };
    let server = daemon(&dir, config);
    // The flood waits for the second line, sent after the pin: started by "go" itself it could
    // evict that delivered line before the daemon had read the pin.
    let script = "read go; read flood; i=0; while [ $i -lt 2000 ]; do echo \"line $i\"; \
                  i=$((i+1)); done; echo end; read stay";
    let mut first = start_agent(&dir, "acp-full", script, &[]);
    assert_eq!(next(&mut first), AgentEvent::Live);
    say(&mut first, "go");
    first.control.pin();
    say(&mut first, "flood");
    first.control.close();
    wait_detached(&dir, "acp-full");

    let mut second = agent::attach(&dir, "acp-full").expect("reattach");
    assert_eq!(
        next(&mut second),
        AgentEvent::Line {
            client: true,
            text: "go".to_owned()
        },
        "the pinned start survives"
    );
    let mut expected = None;
    loop {
        match next(&mut second) {
            AgentEvent::Live => {}
            // Logged after the pin, so it may or may not have been dropped by now.
            AgentEvent::Line { client: true, text } if text == "flood" => {}
            AgentEvent::Line { text, .. } if text == "end" => break,
            AgentEvent::Line { text, .. } => {
                let number: u32 = text["line ".len()..].parse().expect("a numbered line");
                // What nobody received is never dropped: no gap once the lines flow.
                assert!(
                    expected.is_none_or(|next| next == number),
                    "gap at {number}"
                );
                expected = Some(number + 1);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(expected, Some(2000));
    second.control.stop();
    stop_daemon(&dir, server);
}
