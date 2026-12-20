//! Remote REPL tests: argument parsing, line routing and terminal text.

use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn idle_connection_polls_slowly_and_a_busy_one_quickly() {
    let dir = lumen_core::testutil::TestDir::with_prefix("lumen-cli-idle", "state");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_external_polling(false);
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while input_wait(&state) == BUSY_POLL && std::time::Instant::now() < deadline {
        state.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(input_wait(&state), IDLE_POLL);
    state.handle_command("/run sleep 0.2");
    assert_eq!(
        input_wait(&state),
        BUSY_POLL,
        "a running task keeps the fast poll"
    );
    // Dropping the state flushes its saves; the directory guard removes it afterwards.
    drop(state);
}

#[test]
fn remote_lines_never_reach_the_shell_or_unlisted_commands() {
    assert_eq!(route("/git status"), Route::Command);
    assert_eq!(route("/open src/main.rs"), Route::Command);
    assert_eq!(route("explain this repo"), Route::Prompt);
    assert_eq!(route("/usr/bin/env is missing"), Route::Prompt);
    for line in [
        "!rm -rf ~",
        "/run rm -rf ~",
        "/rm -r .",
        "/cd /",
        "/GIT status",
        "/find x",
    ] {
        assert!(matches!(route(line), Route::Refused(_)), "{line}");
    }
}

#[test]
fn system_notes_end_their_line_but_streamed_text_does_not() {
    assert_eq!(terminal_text(RoleKind::System, "a\nb"), "a\r\nb\r\n");
    assert_eq!(terminal_text(RoleKind::System, "a\n"), "a\r\n");
    assert_eq!(terminal_text(RoleKind::Assistant, "par"), "par");
    assert_eq!(terminal_text(RoleKind::Assistant, "x\ny"), "x\r\ny");
}

#[test]
fn remote_args_report_usage_errors() {
    assert_eq!(parse_cli(&args(&["-h"])), Ok(RemoteCommand::Help));
    assert!(parse_cli(&args(&["--bogus"])).is_err());
    assert!(parse_cli(&args(&["--bind", "no-port"])).is_err());
    assert!(parse_cli(&args(&["-w", "/definitely/not/here"])).is_err());
    assert!(parse_cli(&args(&["-w"])).is_err());
    let ok = parse_cli(&args(&["-b", "0.0.0.0:2222", "-w", "/tmp"]));
    assert!(matches!(ok, Ok(RemoteCommand::Serve { .. })), "{ok:?}");
}

#[test]
fn remote_cannot_switch_approvals_off_and_other_modes_still_work() {
    for line in ["/approvals auto", "/approvals ON", "/approvals   allow"] {
        assert!(matches!(route(line), Route::Refused(_)), "{line}");
    }
    assert_eq!(route("/approvals ask"), Route::Command);
    assert_eq!(route("/approvals deny"), Route::Command);
}

#[test]
fn only_loopback_binds_count_as_private() {
    for bind in ["127.0.0.1:2222", "localhost:22", "[::1]:2222"] {
        assert!(is_loopback(bind), "{bind}");
    }
    for bind in [
        "0.0.0.0:2222",
        "192.168.1.5:22",
        "[::]:2222",
        "host.invalid:22",
    ] {
        assert!(!is_loopback(bind), "{bind}");
    }
}

#[test]
fn the_password_is_only_printed_on_request() {
    let plain = parse_cli(&args(&["-b", "127.0.0.1:2223"]));
    assert!(
        matches!(
            plain,
            Ok(RemoteCommand::Serve {
                show_password: false,
                ..
            })
        ),
        "{plain:?}"
    );
    let shown = parse_cli(&args(&["--show-password"]));
    assert!(
        matches!(
            shown,
            Ok(RemoteCommand::Serve {
                show_password: true,
                ..
            })
        ),
        "{shown:?}"
    );
}

#[test]
fn text_from_the_model_cannot_carry_terminal_escapes_to_the_client() {
    let hostile = "answer\x1b]52;c;ZXZpbA==\x07\x1b[2J\x1b[Hfake prompt> \rrm -rf /";
    for role in [RoleKind::Assistant, RoleKind::System, RoleKind::User] {
        let shown = terminal_text(role, hostile);
        assert!(
            !shown.contains('\x1b') && !shown.contains('\x07') && !shown.contains('\r')
                || shown.contains("\r\n")
        );
        assert!(!shown.contains("52;c"), "{shown:?}");
        assert!(shown.starts_with("answer"));
    }
}

/// Drive the real REPL loop over a channel pair, as the SSH layer does.
fn start_repl(
    tag: &str,
) -> (
    std::sync::mpsc::Sender<Vec<u8>>,
    tokio::sync::mpsc::Receiver<Vec<u8>>,
    lumen_core::testutil::TestDir,
) {
    let dir = lumen_core::testutil::TestDir::with_prefix("lumen-cli-repl", tag);
    let (input_tx, input_rx) = std::sync::mpsc::channel();
    let (output_tx, output_rx) = tokio::sync::mpsc::channel(256);
    let (_resize_tx, resize_rx) = std::sync::mpsc::sync_channel(1);
    let channel = RemoteChannel {
        input: input_rx,
        output: output_tx,
        username: "test".into(),
        pty_size: None,
        resize: resize_rx,
    };
    let (data, work) = (dir.join("data"), dir.to_path_buf());
    std::thread::spawn(move || repl_loop(channel, data, work));
    (input_tx, output_rx, dir)
}

/// Collect until the REPL has printed something matching `marker`, then keep collecting until it
/// goes quiet. A loaded machine may take longer than the quiet window to schedule the task, so the
/// wait for `marker` is bounded by a deadline, not by silence.
fn collect_with(
    output: &mut tokio::sync::mpsc::Receiver<Vec<u8>>,
    marker: &str,
    quiet: Duration,
) -> String {
    let mut text = String::new();
    let mut last = std::time::Instant::now();
    let deadline = last + Duration::from_secs(60);
    while !text.contains(marker) && std::time::Instant::now() < deadline {
        match output.try_recv() {
            Ok(chunk) => {
                text.push_str(&String::from_utf8_lossy(&chunk));
                last = std::time::Instant::now();
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    let quiet_deadline = std::time::Instant::now() + Duration::from_secs(30);
    while last.elapsed() < quiet && std::time::Instant::now() < quiet_deadline {
        match output.try_recv() {
            Ok(chunk) => {
                text.push_str(&String::from_utf8_lossy(&chunk));
                last = std::time::Instant::now();
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    text
}

#[test]
fn the_repl_shows_exactly_one_prompt_per_idle_moment() {
    let (input, mut output, _dir) = start_repl("prompt");
    let greeting = collect_with(&mut output, "lumen> ", Duration::from_millis(600));
    assert_eq!(greeting.matches("lumen> ").count(), 1, "{greeting:?}");
    // A command: its output, then one prompt.
    assert!(input.send(b"/help\r".to_vec()).is_ok());
    let after_help = collect_with(&mut output, "lumen> ", Duration::from_millis(600));
    assert!(after_help.contains("Remote commands"), "{after_help:?}");
    assert_eq!(after_help.matches("lumen> ").count(), 1, "{after_help:?}");
    // A prompt for the model (no provider is configured here, so the turn ends in an error at once):
    // the line is answered and the prompt comes back once, never twice.
    assert!(input.send(b"hello there\r".to_vec()).is_ok());
    // The turn may take a while to fail (provider lookup, retries): wait for the prompt, then for quiet.
    let after_prompt = collect_with(&mut output, "lumen> ", Duration::from_millis(800));
    assert_eq!(
        after_prompt.matches("lumen> ").count(),
        1,
        "{after_prompt:?}"
    );
    assert!(
        after_prompt.trim_end().ends_with("lumen>"),
        "the prompt is the last thing shown: {after_prompt:?}"
    );
    // An empty line and a refused one also get a single prompt.
    assert!(input.send(b"\r".to_vec()).is_ok());
    let after_empty = collect_with(&mut output, "lumen> ", Duration::from_millis(600));
    assert_eq!(after_empty.matches("lumen> ").count(), 1, "{after_empty:?}");
    assert!(input.send(b"!rm -rf ~\r".to_vec()).is_ok());
    let refused = collect_with(&mut output, "lumen> ", Duration::from_millis(600));
    assert!(refused.contains("Not available remotely"), "{refused:?}");
    assert_eq!(refused.matches("lumen> ").count(), 1, "{refused:?}");
    // Ctrl-D on an empty line ends the session.
    assert!(input.send(vec![4]).is_ok());
    std::thread::sleep(Duration::from_millis(300));
    drop(input);
}

fn decode(chunks: &[&[u8]]) -> String {
    let mut decoder = InputDecoder::default();
    chunks
        .iter()
        .flat_map(|chunk| decoder.feed(chunk))
        .collect()
}

#[test]
fn input_decoder_drops_escape_sequences_even_when_packets_split_them() {
    assert_eq!(decode(&[b"a\x1b[Ab"]), "ab");
    assert_eq!(decode(&[b"a\x1b", b"[", b"1;5Cb"]), "ab");
    assert_eq!(decode(&[b"\x1bOPx"]), "x");
    assert_eq!(decode(&[b"\x1b]0;title\x07x"]), "x");
    assert_eq!(decode(&[b"\x1b]0;t\x1b\\x"]), "x");
}

#[test]
fn input_decoder_reassembles_utf8_split_across_packets() {
    let text = "한글é";
    let bytes = text.as_bytes();
    assert_eq!(decode(&[&bytes[..1], &bytes[1..4], &bytes[4..]]), text);
}

#[test]
fn input_decoder_skips_invalid_bytes_and_keeps_going() {
    assert_eq!(decode(&[b"a\xffb"]), "ab");
    assert_eq!(decode(&[b"\xe2\x82", b"ok"]), "ok");
}

#[test]
fn stdio_mode_is_a_transport_switch_with_its_own_flags() {
    let dir = lumen_core::testutil::TestDir::with_prefix("lumen-cli-stdio", "args");
    let workspace = dir.join("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let data = dir.join("data");
    let parsed = parse_cli(&args(&[
        "--stdio",
        "--workspace",
        workspace.to_str().unwrap_or(""),
        "--data-dir",
        data.to_str().unwrap_or(""),
    ]))
    .expect("parses");
    assert_eq!(
        parsed,
        RemoteCommand::Stdio {
            workspace: Some(workspace.clone()),
            data_dir: Some(data),
        }
    );
    assert!(parse_cli(&args(&["--stdio", "--bind", "0.0.0.0:2222"])).is_err());
    assert!(parse_cli(&args(&["--stdio", "--show-password"])).is_err());
    assert!(parse_cli(&args(&["--data-dir"])).is_err());
    let help = parse_cli(&args(&["--help"])).expect("help");
    assert_eq!(help, RemoteCommand::Help);
}
