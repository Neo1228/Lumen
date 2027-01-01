//! Remote REPL tests: argument parsing, line routing and terminal text.

use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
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
    let dir = lumen_common::testutil::temp_dir("remote-args");
    let workspace = dir.to_string_lossy().into_owned();
    let ok = parse_cli(&args(&["-b", "0.0.0.0:2222", "-w", &workspace]));
    assert!(matches!(ok, Ok(RemoteCommand::Serve { .. })), "{ok:?}");
}

#[test]
fn remote_cannot_switch_approvals_off_and_other_modes_still_work() {
    for line in [
        "/approvals auto",
        "/approvals ON",
        "/approvals   allow",
        "/permission auto",
        "/permission  FULL",
        "/permission edit",
    ] {
        for current in Permission::ALL
            .into_iter()
            .filter(|one| *one <= Permission::Ask)
        {
            let routed = route(line, Permission::Full, current);
            assert!(matches!(routed, Route::Refused(_)), "{line} {current:?}");
        }
    }
    let ask = |line| route(line, Permission::Ask, Permission::Ask);
    assert_eq!(ask("/approvals ask"), Route::Command);
    assert_eq!(ask("/approvals deny"), Route::Command);
    assert_eq!(ask("/permission plan"), Route::Command);
    assert!(
        matches!(ask("/mode plan"), Route::Refused(_)),
        "never offered"
    );
    // The value this machine stores is the widest a remote session gets.
    let plan = |line| route(line, Permission::Plan, Permission::Plan);
    assert!(matches!(plan("/permission ask"), Route::Refused(_)));
    assert!(matches!(plan("/approvals auto"), Route::Refused(_)));
    assert_eq!(plan("/permission refuse"), Route::Command);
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
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-cli-stdio", "args");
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
            workspace: Some(workspace),
            data_dir: Some(data),
        }
    );
    assert!(parse_cli(&args(&["--stdio", "--bind", "0.0.0.0:2222"])).is_err());
    assert!(parse_cli(&args(&["--stdio", "--show-password"])).is_err());
    assert!(parse_cli(&args(&["--data-dir"])).is_err());
    let help = parse_cli(&args(&["--help"])).expect("help");
    assert_eq!(help, RemoteCommand::Help);
}
