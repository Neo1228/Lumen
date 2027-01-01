//! Black-box tests of program status reporting (OSC 7501) through its public interface.

#![allow(
    clippy::panic,
    reason = "a helper fails the test with the offending body"
)]

use lumen_core::program_status::{
    BlockedKind, ProgramState, ProgramStatusEvent, ProgramStatusReport, ReportedState,
};
use lumen_terminal::terminal::{
    Osc7501Scanner, PROGRAM_STATUS_MAX_BODY_BYTES, PROGRAM_STATUS_OSC_PREFIX,
    PROGRAM_STATUS_QUERY_REPLY, ProgramStatusMessage, parse_program_status_body,
};

const MAX_BODY: usize = 4087;
const MAX_OPTIONS: usize = 511;

fn blank(state: ProgramState) -> ProgramStatusReport {
    ProgramStatusReport {
        id: None,
        state: ReportedState::State(state),
        kind: None,
        progress: None,
        app: None,
        title: None,
        msg: None,
    }
}

fn report(body: &str) -> ProgramStatusReport {
    match parse_program_status_body(body) {
        Some(ProgramStatusMessage::Report(report)) => report,
        other => panic!("no report for {body:?}: {other:?}"),
    }
}

#[track_caller]
fn refused(body: &str) {
    assert_eq!(parse_program_status_body(body), None, "{body:?}");
}

/// A `working` report with `pair` added.
fn with(pair: &str) -> ProgramStatusReport {
    report(&format!("state=working:{pair}"))
}

#[track_caller]
fn refused_with(pair: &str) {
    refused(&format!("state=working:{pair}"));
}

fn b64(bytes: &[u8]) -> String {
    lumen_common::base64::encode(bytes)
}

fn unpadded(bytes: &[u8]) -> String {
    b64(bytes).trim_end_matches('=').to_owned()
}

fn feed(bytes: &[u8]) -> Vec<ProgramStatusEvent> {
    Osc7501Scanner::new().feed(bytes)
}

fn state_event(state: ProgramState) -> ProgramStatusEvent {
    ProgramStatusEvent::Report(blank(state))
}

fn idle() -> ProgramStatusEvent {
    state_event(ProgramState::Idle)
}

fn done() -> ProgramStatusEvent {
    state_event(ProgramState::Done)
}

fn framed(body: &[u8], end: &[u8]) -> Vec<u8> {
    [PROGRAM_STATUS_OSC_PREFIX, body, end].concat()
}

/// A valid `idle` body of exactly `len` bytes, padded by an unknown key.
fn body_of(len: usize) -> Vec<u8> {
    let mut body = b"state=idle:x=".to_vec();
    body.resize(len, b'a');
    body
}

fn prompt_of(options: usize, end: &[u8]) -> Vec<u8> {
    let mut stream = b"\x1b]133;A".to_vec();
    if options > 0 {
        stream.push(b';');
        stream.resize(stream.len() + options - 1, b'k');
    }
    stream.extend_from_slice(end);
    stream
}

/// Feeds `stream` cut in two at every position, and also with an empty read in between.
#[track_caller]
fn every_split(stream: &[u8], expected: &[ProgramStatusEvent]) {
    assert_eq!(feed(stream), expected, "whole");
    for at in 0..=stream.len() {
        let mut scanner = Osc7501Scanner::new();
        let mut events = scanner.feed(&stream[..at]);
        events.extend(scanner.feed(b""));
        events.extend(scanner.feed(&stream[at..]));
        assert_eq!(events, expected, "split at {at}");
    }
}

#[test]
fn published_constants() {
    assert_eq!(PROGRAM_STATUS_OSC_PREFIX, b"\x1b]7501;");
    assert_eq!(PROGRAM_STATUS_MAX_BODY_BYTES, MAX_BODY);
    assert_eq!(
        PROGRAM_STATUS_QUERY_REPLY,
        "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
    );
}

#[test]
fn core_spellings() {
    let states = ["idle", "working", "done", "blocked", "error"];
    for (state, name) in ProgramState::ALL.into_iter().zip(states) {
        assert_eq!(state.as_str(), name);
        assert_eq!(state.to_string(), name);
        assert_eq!(ProgramState::parse(name), Some(state));
    }
    assert_eq!(ProgramState::parse("Idle"), None);
    assert_eq!(ProgramState::parse("clear"), None);
    let kinds = ["permission", "question", "auth"];
    for (kind, name) in BlockedKind::ALL.into_iter().zip(kinds) {
        assert_eq!(kind.as_str(), name);
        assert_eq!(kind.to_string(), name);
        assert_eq!(BlockedKind::parse(name), Some(kind));
    }
    assert_eq!(BlockedKind::parse("Auth"), None);
    assert!(BlockedKind::Permission.is_turn_scoped());
    assert!(BlockedKind::Question.is_turn_scoped());
    assert!(!BlockedKind::Auth.is_turn_scoped());
}

#[test]
fn query_body() {
    for body in ["?", " ? ", "\t?\n", "\u{3000}?"] {
        assert_eq!(
            parse_program_status_body(body),
            Some(ProgramStatusMessage::Query),
            "{body:?}"
        );
    }
    for body in ["", "??", "?x", "?:state", "state=?", "? ?"] {
        refused(body);
    }
    let pad = " ".repeat(MAX_BODY - 1);
    assert_eq!(
        parse_program_status_body(&format!("?{pad}")),
        Some(ProgramStatusMessage::Query)
    );
    refused(&format!("? {pad}"));
}

#[test]
fn states() {
    for state in ProgramState::ALL {
        assert_eq!(report(&format!("state={state}")), blank(state));
        assert_eq!(report(&format!("state={state}")).carries_progress(), {
            matches!(state, ProgramState::Working | ProgramState::Blocked)
        });
    }
    let clear = report("state=clear:id=a:app=tool");
    assert_eq!(clear.state, ReportedState::Clear);
    assert!(!clear.carries_progress());
    assert_eq!(clear.id.as_deref(), Some("a"));
    assert_eq!(clear.app.as_deref(), Some("tool"));
    for body in [
        "state=bogus",
        "state=Idle",
        "state=",
        "app=tool",
        "State=idle",
        "state=idle=x",
        "state",
        "state=id le",
    ] {
        refused(body);
    }
}

#[test]
fn pairs_keys_and_values() {
    // Trimming, empty pieces and pieces without `=`.
    assert_eq!(
        report(" state = idle "),
        blank(ProgramState::Idle),
        "trimmed"
    );
    assert_eq!(report("::junk:state=idle:"), blank(ProgramState::Idle));
    let long_junk = "j".repeat(100);
    assert_eq!(
        report(&format!("{long_junk}:state=idle")),
        blank(ProgramState::Idle)
    );
    // Ignored pairs leave the rest, and do not override an earlier pair.
    for bad in [
        "Key=1",
        "k1=1",
        "=1",
        "k y=1",
        "key=a b",
        "key=*",
        "key=é",
        "state=b*",
        "state=i dle",
    ] {
        assert_eq!(
            report(&format!("state=idle:{bad}")),
            blank(ProgramState::Idle),
            "{bad}"
        );
    }
    assert_eq!(
        report("state=idle:x=AZaz09_.,+/=-:y="),
        blank(ProgramState::Idle)
    );
    // Last pair wins.
    assert_eq!(report("state=bogus:state=done"), blank(ProgramState::Done));
    refused("state=done:state=bogus");
    assert_eq!(with("app=a:app=b").app.as_deref(), Some("b"));
    assert_eq!(with("app=a:app=b c").app.as_deref(), Some("a"));
    assert_eq!(with("app=a:app=b/c").app, None);
    assert_eq!(with("app=a:app=").app, None);
    assert_eq!(with("id=a:id=b").id.as_deref(), Some("b"));
}

#[test]
fn key_limit() {
    let key = "k".repeat(16);
    with(&format!("{key}=1"));
    with(&format!("  {key}  =1"));
    with(&format!("{}=1", "K".repeat(16)));
    refused_with(&format!("{key}k=1"));
    refused_with(&format!("{}=1", "K".repeat(17)));
    refused_with(&format!("{key}k=*"));
}

#[test]
fn body_limit_of_the_parser() {
    let at = String::from_utf8(body_of(MAX_BODY)).unwrap();
    assert_eq!(report(&at), blank(ProgramState::Idle));
    refused(&String::from_utf8(body_of(MAX_BODY + 1)).unwrap());
}

#[test]
fn ids() {
    let segment = "s".repeat(32);
    let eight = ["a"; 8].join("/");
    // 3 * 32 + 3 slashes + 29 = 128 bytes.
    let longest = format!("{segment}/{segment}/{segment}/{}", "s".repeat(29));
    assert_eq!(longest.len(), 128);
    for id in [
        "a",
        "A0_.+-",
        "a/b",
        segment.as_str(),
        eight.as_str(),
        longest.as_str(),
    ] {
        assert_eq!(with(&format!("id={id}")).id.as_deref(), Some(id));
    }
    assert_eq!(with("id= a ").id.as_deref(), Some("a"));
    assert_eq!(with("app=x").id, None);
    for id in [
        String::new(),
        "/a".to_owned(),
        "a/".to_owned(),
        "a//b".to_owned(),
        "a,b".to_owned(),
        "a=b".to_owned(),
        "a b".to_owned(),
        "a*".to_owned(),
        "é".to_owned(),
        format!("{segment}s"),
        format!("a/{segment}s"),
        format!("{eight}/a"),
        format!("{longest}s"),
    ] {
        refused_with(&format!("id={id}"));
        // Also when a later pair would win.
        refused_with(&format!("id={id}:id=ok"));
    }
}

#[test]
fn kinds() {
    for kind in BlockedKind::ALL {
        let body = format!("state=blocked:kind={kind}");
        assert_eq!(report(&body).kind, Some(kind));
        for state in ["idle", "working", "done", "error", "clear"] {
            assert_eq!(report(&format!("state={state}:kind={kind}")).kind, None);
        }
    }
    for pairs in [
        "kind=other",
        "kind=Auth",
        "kind=",
        "kind=auth:kind=other",
        "app=a",
    ] {
        assert_eq!(report(&format!("state=blocked:{pairs}")).kind, None);
    }
    assert_eq!(
        report("state=blocked:kind=auth:kind=a b").kind,
        Some(BlockedKind::Auth)
    );
}

#[test]
fn progress() {
    let accepted = [
        ("0", 0),
        ("1", 1),
        ("99", 99),
        ("100", 100),
        ("007", 7),
        ("0100", 100),
        ("000000100", 100),
        ("0000", 0),
        ("", 0),
        ("+5", 5),
        ("+05", 5),
        ("0+5", 5),
    ];
    for state in ["working", "blocked"] {
        for (raw, value) in accepted {
            let got = report(&format!("state={state}:progress={raw}"));
            assert_eq!(got.progress, Some(value), "{raw:?}");
        }
        for raw in [
            "101", "255", "256", "1000", "0101", "+100", "-1", "-0", "1.5", "5a", "+", "++5",
        ] {
            let got = report(&format!("state={state}:progress={raw}"));
            assert_eq!(got.progress, None, "{raw:?}");
        }
    }
    for state in ["idle", "done", "error", "clear"] {
        assert_eq!(report(&format!("state={state}:progress=5")).progress, None);
    }
    assert_eq!(with("progress=5:progress=101").progress, None);
    assert_eq!(with("app=a").progress, None);
}

#[test]
fn apps() {
    let longest = "a".repeat(32);
    for app in ["a", "claude-code", "A0_.+-", longest.as_str()] {
        assert_eq!(with(&format!("app={app}")).app.as_deref(), Some(app));
    }
    for app in ["", "a,b", "a/b", "a=b", "a b", "a*"] {
        assert_eq!(with(&format!("app={app}")).app, None, "{app:?}");
    }
    refused_with(&format!("app={longest}a"));
    refused_with(&format!("app={longest}a:app=ok"));
    refused_with(&format!("app={}", "*".repeat(33)));
}

#[test]
fn text_fields() {
    let both = with(&format!(
        "title={}:msg={}",
        b64(b"Tit"),
        b64("héllo ✓".as_bytes())
    ));
    assert_eq!(both.title.as_deref(), Some("Tit"));
    assert_eq!(both.msg.as_deref(), Some("héllo ✓"));
    for field in ["msg", "title"] {
        let text = |value: &str| {
            let report = with(&format!("{field}={value}"));
            if field == "msg" {
                report.msg
            } else {
                report.title
            }
        };
        // Padding: none, partial, extra. Unused low bits are free.
        for value in ["Zg", "Zg=", "Zg==", "Zg=====", "Zh=="] {
            assert_eq!(text(value).as_deref(), Some("f"), "{value}");
        }
        // Both base64 symbols outside letters and digits.
        assert_eq!(text("fn5+").as_deref(), Some("~~~"));
        assert_eq!(text("Pz8/").as_deref(), Some("???"));
        for value in ["", "=", "====", "a b", "****", "Zg=*"] {
            assert_eq!(text(value), None, "{value:?}");
        }
        for value in [
            "a.b", "a,b", "a-b_", "Zg==Zg", "Z=g", "Z", "Zm9vZ", "Zm9vZ===",
        ] {
            refused_with(&format!("{field}={value}"));
            refused_with(&format!("{field}={value}:{field}=Zg"));
        }
        refused_with(&format!("{field}={}", b64(b"\xff\xfe")));
        for bad in [
            "\0", "a\n", "a\tb", "\r", "\x1b", "\x1f", "\x7f", "\u{80}", "\u{9f}",
        ] {
            refused_with(&format!("{field}={}", b64(bad.as_bytes())));
        }
        for good in [" ", "~", "\u{a0}", "\u{2028}"] {
            assert_eq!(text(&b64(good.as_bytes())).as_deref(), Some(good));
        }
        // The last pair wins, an empty one too.
        assert_eq!(
            text(&format!("Zg:{field}=Zm8")).as_deref(),
            Some("fo"),
            "{field}"
        );
        assert_eq!(text(&format!("Zg:{field}=")), None);
        assert_eq!(text(&format!("Zg:{field}=*")).as_deref(), Some("f"));
    }
}

#[test]
fn msg_limits() {
    let at = "m".repeat(2048);
    let encoded = b64(at.as_bytes());
    assert_eq!(encoded.len(), 2732);
    assert_eq!(
        with(&format!("msg={encoded}")).msg.as_deref(),
        Some(at.as_str())
    );
    // One decoded byte more, still 2732 encoded bytes.
    let over = unpadded("m".repeat(2049).as_bytes());
    assert_eq!(over.len(), 2732);
    refused_with(&format!("msg={over}"));
    // One encoded byte more, decoded size within limits.
    refused_with(&format!("msg={encoded}="));
    refused_with(&format!("msg={encoded}=:msg=Zg"));
    refused_with(&format!("msg={}", "*".repeat(2733)));
    assert_eq!(with(&format!("msg={}", "*".repeat(2732))).msg, None);
}

#[test]
fn title_limits() {
    let at = "t".repeat(192);
    let encoded = b64(at.as_bytes());
    assert_eq!(encoded.len(), 256);
    assert_eq!(
        with(&format!("title={encoded}")).title.as_deref(),
        Some(at.as_str())
    );
    refused_with(&format!("title={}", unpadded("t".repeat(193).as_bytes())));
    refused_with(&format!("title={encoded}="));
    refused_with(&format!("title={encoded}=:title=Zg"));
    refused_with(&format!("title={}", "*".repeat(257)));
    assert_eq!(with(&format!("title={}", "*".repeat(256))).title, None);
}

#[test]
fn unknown_values_are_bounded_by_the_body_only() {
    with(&format!("x={}", "v".repeat(3000)));
}

#[test]
fn terminators() {
    let body = b"state=idle";
    for end in [&b"\x07"[..], b"\x1b\\", b"\x1bX"] {
        assert_eq!(feed(&framed(body, end)), [idle()], "{end:?}");
    }
    for end in [&b""[..], b"\x1b", b"\x9c", b"\n"] {
        assert_eq!(feed(&framed(body, end)), [], "{end:?}");
    }
    for abort in [0x18, 0x1a] {
        // The body before the abort is a complete report on its own.
        let mut stream = framed(b"state=idle:", &[abort, 0x07]);
        assert_eq!(feed(&stream), []);
        stream.extend(framed(b"state=done", b"\x07"));
        every_split(&stream, &[done()]);
    }
    // NUL and newline are body bytes: the pair is ignored, the frame goes on.
    every_split(&framed(b"x=\0\n:state=idle", b"\x07"), &[idle()]);
}

#[test]
fn an_escape_ends_the_body_and_starts_what_follows() {
    let next = framed(b"state=done", b"\x07");
    every_split(&framed(b"state=idle", &next), &[idle(), done()]);
    every_split(
        &framed(b"state=idle", b"\x1bc"),
        &[idle(), ProgramStatusEvent::FullReset],
    );
    every_split(
        &framed(b"state=idle", b"\x1b]133;A\x07"),
        &[idle(), ProgramStatusEvent::PromptStart],
    );
}

#[test]
fn only_the_exact_prefix_counts() {
    for stream in [
        &b"\x1b]7501\x07state=idle\x07"[..],
        b"\x1b]7502;state=idle\x07",
        b"\x1b]75010;state=idle\x07",
        b"\x9d7501;state=idle\x07",
        b"]7501;state=idle\x07",
        b"\x1b ]7501;state=idle\x07",
    ] {
        every_split(stream, &[]);
    }
    // Found wherever it occurs, also inside another control string.
    every_split(b"\x1b]0;\x1b]7501;state=idle\x07", &[idle()]);
    every_split(b"\x1b\x1b]7501;state=idle\x07", &[idle()]);
}

#[test]
fn queries_in_the_stream() {
    every_split(&framed(b"?", b"\x1b\\"), &[ProgramStatusEvent::Query]);
    every_split(&framed(b" ? ", b"\x07"), &[ProgramStatusEvent::Query]);
    every_split(&framed(b"??", b"\x07"), &[]);
}

#[test]
fn an_invalid_message_is_silent_and_the_next_one_counts() {
    let mut stream = framed(b"state=idle:id=//", b"\x07");
    stream.extend(framed(b"state=done", b"\x07"));
    every_split(&stream, &[done()]);
}

#[test]
fn body_limit_in_the_stream() {
    for end in [&b"\x07"[..], b"\x1b\\", b"\x1bX"] {
        let at = framed(&body_of(MAX_BODY), end);
        every_split(&at, &[idle()]);
        let mut over = framed(&body_of(MAX_BODY + 1), end);
        assert_eq!(feed(&over), [], "{end:?}");
        over.extend(framed(b"state=done", b"\x07"));
        every_split(&over, &[done()]);
    }
    // A sequence that starts inside an oversized one is still found.
    let mut stream = framed(&body_of(MAX_BODY + 500), b"");
    stream.extend(framed(b"state=done", b"\x07"));
    every_split(&stream, &[done()]);
}

#[test]
fn invalid_utf8_is_replaced_before_the_limit_applies() {
    let mut body = b"state=idle:x=".to_vec();
    body.push(0xff);
    every_split(&framed(&body, b"\x07"), &[idle()]);
    // 13 + 3 * 1358 = 4087 bytes after replacement, then one byte more.
    body.resize(13 + 1358, 0xff);
    assert_eq!(feed(&framed(&body, b"\x07")), [idle()]);
    body.push(b'a');
    assert_eq!(feed(&framed(&body, b"\x07")), []);
}

#[test]
fn full_reset() {
    every_split(b"ab\x1bccd", &[ProgramStatusEvent::FullReset]);
    every_split(
        b"\x1bc\x1bc",
        &[ProgramStatusEvent::FullReset, ProgramStatusEvent::FullReset],
    );
    for stream in [&b"\x1bC"[..], b"c", b"\x1b[c", b"\x1b c", b"\x1b"] {
        every_split(stream, &[]);
    }
}

#[test]
fn prompt_start() {
    for stream in [
        &b"\x1b]133;A\x07"[..],
        b"\x1b]133;A\x1b\\",
        b"\x1b]133;A;cl=m\x07",
        b"\x1b]133;A;k=i\x1b\\",
        b"\x1b]133;A\x1bX",
        b"\x1b]133;A;k=i\x1bX",
    ] {
        every_split(stream, &[ProgramStatusEvent::PromptStart]);
    }
    for stream in [
        &b"\x1b]133;A"[..],
        b"\x1b]133;A;k=i",
        b"\x1b]133;AB\x07",
        b"\x1b]133;A \x07",
        b"\x1b]133;B\x07",
        b"\x1b]133;C\x07",
        b"\x1b]133;D;0\x07",
        b"\x1b]133;a\x07",
        b"\x1b]133;A\x18\x07",
        b"\x1b]133;A;k=i\x1a\x07",
    ] {
        every_split(stream, &[]);
    }
    every_split(b"\x1b]133;AB\x1bc", &[ProgramStatusEvent::FullReset]);
}

#[test]
fn prompt_option_limit() {
    let start = [ProgramStatusEvent::PromptStart];
    every_split(&prompt_of(MAX_OPTIONS, b"\x07"), &start);
    for end in [&b"\x1b\\"[..], b"\x1bX"] {
        every_split(&prompt_of(MAX_OPTIONS - 1, end), &start);
        every_split(&prompt_of(MAX_OPTIONS, end), &start);
    }
    for end in [&b"\x07"[..], b"\x1b\\", b"\x1bX"] {
        let mut over = prompt_of(MAX_OPTIONS + 1, end);
        every_split(&over, &[]);
        over.extend(framed(b"state=done", b"\x07"));
        every_split(&over, &[done()]);
    }
}

#[test]
fn a_prompt_start_at_the_option_limit_waits_after_the_escape() {
    for second in [b"\\", b"X"] {
        let mut scanner = Osc7501Scanner::new();
        assert_eq!(scanner.feed(&prompt_of(MAX_OPTIONS, b"\x1b")), []);
        assert_eq!(scanner.feed(second), [ProgramStatusEvent::PromptStart]);
    }
}

#[test]
fn events_keep_stream_order() {
    let mut stream = b"text\x1b]133;A\x07more".to_vec();
    stream.extend(framed(b"state=idle", b"\x1b\\"));
    stream.extend_from_slice(b"\x1b[1m\x1bc");
    stream.extend(framed(b"?", b"\x07"));
    stream.extend(framed(b"state=done", b"\x07"));
    every_split(
        &stream,
        &[
            ProgramStatusEvent::PromptStart,
            idle(),
            ProgramStatusEvent::FullReset,
            ProgramStatusEvent::Query,
            done(),
        ],
    );
}

#[test]
fn a_full_report_at_every_split() {
    let body = format!(
        "id=a/b:state=blocked:kind=auth:progress=42:app=tool:title={}:msg={}",
        b64(b"Sign in"),
        b64("né".as_bytes())
    );
    let expected = ProgramStatusEvent::Report(ProgramStatusReport {
        id: Some("a/b".to_owned()),
        kind: Some(BlockedKind::Auth),
        progress: Some(42),
        app: Some("tool".to_owned()),
        title: Some("Sign in".to_owned()),
        msg: Some("né".to_owned()),
        ..blank(ProgramState::Blocked)
    });
    for end in [&b"\x07"[..], b"\x1b\\"] {
        every_split(
            &framed(body.as_bytes(), end),
            std::slice::from_ref(&expected),
        );
    }
}

#[test]
fn each_event_comes_with_the_byte_that_decides_it() {
    let mut stream = framed(b"state=idle", b"\x07");
    let first = stream.len() - 1;
    stream.extend(framed(b"state=done", b"\x1b\\"));
    let second = stream.len() - 1;
    stream.extend_from_slice(b"\x1b]133;A\x07");
    let third = stream.len() - 1;
    stream.extend_from_slice(b"\x1bc");
    let fourth = stream.len() - 1;
    let mut scanner = Osc7501Scanner::new();
    let got: Vec<_> = stream
        .iter()
        .enumerate()
        .flat_map(|(at, byte)| {
            let events = scanner.feed(std::slice::from_ref(byte));
            events.into_iter().map(move |event| (at, event))
        })
        .collect();
    assert_eq!(
        got,
        [
            (first, idle()),
            (second, done()),
            (third, ProgramStatusEvent::PromptStart),
            (fourth, ProgramStatusEvent::FullReset),
        ]
    );
}

#[test]
fn an_unfinished_sequence_is_forgotten_once_too_long() {
    let status = framed(&body_of(MAX_BODY), b"");
    let prompt = prompt_of(MAX_OPTIONS, b"");
    for (head, event) in [(status, idle()), (prompt, ProgramStatusEvent::PromptStart)] {
        // At the limit it still waits.
        let mut scanner = Osc7501Scanner::new();
        assert_eq!(scanner.feed(&head), []);
        assert_eq!(scanner.feed(b"\x07"), std::slice::from_ref(&event));

        // One byte more and the terminator comes too late.
        let mut scanner = Osc7501Scanner::new();
        assert_eq!(scanner.feed(&head), []);
        assert_eq!(scanner.feed(b"a"), []);
        assert_eq!(scanner.feed(b"\x07"), [], "{event:?}");
        assert_eq!(scanner.feed(b"\x1bc"), [ProgramStatusEvent::FullReset]);
    }
    // A status body at the limit also waits for the second byte of `ESC \`.
    let mut scanner = Osc7501Scanner::new();
    assert_eq!(scanner.feed(&framed(&body_of(MAX_BODY), b"\x1b")), []);
    assert_eq!(scanner.feed(b"\\"), [idle()]);
}

#[test]
fn debug_text_does_not_show_carried_bytes() {
    let mut scanner = Osc7501Scanner::default();
    scanner.feed(&framed(&[b'z'; 3000], b""));
    let text = format!("{scanner:?}");
    assert!(text.len() < 100 && !text.contains("zzz"), "{text}");
}

/// xorshift64*: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
    }
}

#[test]
fn random_streams_do_not_depend_on_where_they_are_cut() {
    const PIECES: [&[u8]; 20] = [
        b"\x1b]7501;",
        b"state=idle",
        b"state=done",
        b"?",
        b":",
        b"msg=Zg",
        b"\x07",
        b"\x1b\\",
        b"\x1b",
        b"\\",
        b"c",
        b"\x18",
        b"\x1b]133;A",
        b";",
        b"\x1bc",
        b"]",
        b"7501;",
        b"text ",
        b"\xff",
        b"A",
    ];
    let mut rng = Rng(0x7501_2027);
    let mut seen = 0;
    for round in 0..3000 {
        let stream: Vec<u8> = (0..rng.below(24))
            .flat_map(|_| PIECES[rng.below(PIECES.len())].iter().copied())
            .collect();
        let whole = feed(&stream);
        let mut scanner = Osc7501Scanner::new();
        let mut events = Vec::new();
        let mut rest = stream.as_slice();
        while !rest.is_empty() {
            let (head, tail) = rest.split_at(1 + rng.below(rest.len().min(7)));
            events.extend(scanner.feed(head));
            rest = tail;
        }
        assert_eq!(events, whole, "round {round}: {stream:?}");
        seen += whole.len();
    }
    assert!(seen > 1000, "the streams are too dull: {seen}");
}
