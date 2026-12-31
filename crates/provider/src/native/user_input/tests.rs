use lumen_common::testutil::TestDir;
use serde_json::json;

use super::*;
use crate::native::agent_loop::send_native;
use crate::native::tests::recording_stub_server;
use crate::types::{ApprovalHook, ChatEvent, Effort, HarnessMode, auto_approve_hook};

const CANARY: &str = "canary-Zx9Qw7Lm2Pd4Rt6Yh1Kb8";

fn patterns(values: &[&str]) -> Patterns {
    let values: Vec<Secret> = values.iter().map(|value| Secret::new(*value)).collect();
    Patterns::new(&values)
}

#[test]
fn a_secret_is_masked_however_the_stream_is_cut() {
    let patterns = patterns(&[CANARY]);
    let text = format!("before {CANARY} between {CANARY}{CANARY} after");
    let want = "before [redacted secret] between [redacted secret] after";
    assert_eq!(patterns.scrub(&text), want);
    for size in [1, 2, 7, 16, 40] {
        let mut scrubber = Scrubber::default();
        let mut out = Vec::new();
        for chunk in text.as_bytes().chunks(size) {
            out.extend(scrubber.push(&patterns, chunk));
        }
        out.extend(scrubber.finish());
        assert_eq!(String::from_utf8_lossy(&out), want, "chunks of {size}");
    }
}

#[test]
fn partial_and_encoded_prints_are_masked_and_other_text_is_not() {
    let patterns = patterns(&[CANARY]);
    let basic = base64(
        format!("user:{CANARY}").as_bytes(),
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/",
    );
    let shown = [
        CANARY[..12].to_string(),
        CANARY[9..].to_string(),
        CANARY.bytes().map(|byte| format!("{byte:02x}")).collect(),
        String::from_utf8_lossy(&basic).into_owned(),
        format!("{}\n{}", &CANARY[..14], &CANARY[14..]),
    ];
    for text in shown {
        let clean = patterns.scrub(&text);
        assert!(clean.contains("[redacted secret]"), "{text} -> {clean}");
        for window in CANARY.as_bytes().windows(8) {
            assert!(!clean.as_bytes().windows(8).any(|w| w == window), "{clean}");
        }
    }
    let ordinary = "exit code: 0\nthe canary tests passed; Zx9 is not enough\n";
    assert_eq!(patterns.scrub(ordinary), ordinary);
}

#[test]
fn names_that_change_how_a_command_runs_are_refused() {
    for name in [
        "PATH",
        "home",
        "LD_PRELOAD",
        "DYLD_INSERT_LIBRARIES",
        "GIT_SSH_COMMAND",
        "1TOKEN",
        "A B",
        "",
    ] {
        assert!(check_name(name).is_err(), "{name:?}");
    }
    assert!(check_name("API_TOKEN").is_ok());
}

fn call(id: &str, name: &str, arguments: Value) -> (u16, String) {
    let call = json!({"id": id, "type": "function",
        "function": {"name": name, "arguments": arguments.to_string()}});
    (
        200,
        json!({"choices": [{"message": {"content": "", "tool_calls": [call]}}]}).to_string(),
    )
}

fn answer(text: &str) -> (u16, String) {
    (
        200,
        json!({"choices": [{"message": {"content": text}}]}).to_string(),
    )
}

/// What a finished turn showed, sent to the model and recorded.
struct Turn {
    // Read by the tests that run a command, which need a POSIX shell.
    #[cfg_attr(not(unix), allow(dead_code, reason = "read by the unix command tests"))]
    events: Vec<ChatEvent>,
    bodies: Vec<String>,
    asked: Vec<ApprovalRequest>,
    /// The workspace of the turn: what its commands saved stays while the turn is looked at.
    _root: TestDir,
}

impl Turn {
    fn tool_results(&self) -> Vec<String> {
        let last: Value = serde_json::from_str(self.bodies.last().map_or("{}", String::as_str))
            .unwrap_or_default();
        last["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|message| message["role"] == "tool")
            .map(|message| message["content"].as_str().unwrap_or_default().to_string())
            .collect()
    }
}

type Reply = fn(&ApprovalRequest) -> ApprovalDecision;

fn temp_root(tag: &str) -> TestDir {
    TestDir::with_prefix("lumen-user-input", tag)
}

fn run_turn(
    tag: &str,
    mode: HarnessMode,
    replies: Vec<(u16, String)>,
    reply: Option<Reply>,
) -> Turn {
    let root = temp_root(tag);
    let count = replies.len();
    let (base, received) = recording_stub_server(replies).expect("stub server");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    let hook = reply.map(|reply| -> ApprovalHook {
        Arc::new(move |request: ApprovalRequest| {
            let decision = reply(&request);
            seen.lock().expect("lock").push(request);
            decision
        })
    });
    let request = ChatRequest {
        provider: "lumen-native".into(),
        effort: Effort::Medium,
        mode,
        cwd: root.to_path_buf(),
        approval: hook,
        ..ChatRequest::for_test()
    };
    let mut events = Vec::new();
    send_native(
        &lumen_common::testutil::http_agent(),
        &base,
        "k",
        &request,
        &mut |event| events.push(event),
    )
    .expect("turn");
    let bodies: Vec<String> = received.try_iter().map(|body| body.to_string()).collect();
    assert_eq!(bodies.len(), count);
    let asked = asked.lock().expect("lock").clone();
    Turn {
        events,
        bodies,
        asked,
        _root: root,
    }
}

/// Type the canary into every secret card, approve everything else.
fn typing(request: &ApprovalRequest) -> ApprovalDecision {
    if let ApprovalKind::Secret(ask) = &request.kind {
        ask.slot.fill(Secret::new(CANARY));
    }
    ApprovalDecision::Approve
}

#[cfg(unix)]
#[test]
fn the_value_reaches_the_next_command_and_nothing_that_is_sent_or_kept() {
    let command = |id: &str, script: &str| call(id, "run_command", json!({"command": script}));
    let echo = concat!(
        "printf 'len=%s\\n' ${#TOKEN}; echo \"$TOKEN\"; echo \"$TOKEN\" >&2; ",
        "printf %s \"$TOKEN\" | base64; printf %s \"$TOKEN\" | od -An -tx1 | tr -d ' \\n'; echo; ",
        "printf %s \"$TOKEN\" > leaked.txt; head -c 20000 /dev/zero | tr '\\0' x; echo; ",
        "printf %s \"$TOKEN\"; echo; head -c 20000 /dev/zero | tr '\\0' y; exit 3"
    );
    let turn = run_turn(
        "secret-flow",
        HarnessMode::Build,
        vec![
            call(
                "c1",
                "request_secret",
                json!({"name": "TOKEN", "reason": "to deploy"}),
            ),
            command("c2", echo),
            command("c3", "echo \"second=[${TOKEN:-gone}]\"; cat leaked.txt"),
            call("c4", "read_file", json!({"path": "leaked.txt"})),
            command("c5", "echo more >> leaked.txt"),
            answer("done"),
        ],
        Some(typing),
    );
    let results = turn.tool_results();
    assert!(results[0].contains("TOKEN"), "{results:?}");
    assert!(
        results[1].contains(&format!("len={}", CANARY.len())),
        "{results:?}"
    );
    assert!(results[1].contains("exit code: 3"), "{results:?}");
    assert!(results[2].contains("second=[gone]"), "{results:?}");
    assert!(results[2].contains("[redacted secret]"), "{results:?}");
    assert!(results[3].contains("[redacted secret]"), "{results:?}");

    let everything = format!("{:?}{:?}{}", turn.events, turn.asked, turn.bodies.join(""));
    let hex: String = CANARY.bytes().map(|byte| format!("{byte:02x}")).collect();
    for leak in [CANARY, &CANARY[..12], &hex[..24], "Y2FuYXJ5LVp4OVF3"] {
        assert!(!everything.contains(leak), "{leak}");
    }
    // The saved full output of the long command holds no value either.
    let saved = results[1]
        .split("[full output: read_file ")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("saved output");
    let saved = std::fs::read_to_string(saved).expect("saved output file");
    assert!(saved.contains("[redacted secret]") && !saved.contains(CANARY));
    // No recorded file change keeps it, so no checkpoint can.
    let mut changes = 0;
    for event in &turn.events {
        if let ChatEvent::FileChange(change) = event {
            changes += 1;
            for side in [&change.before, &change.after] {
                let text = String::from_utf8_lossy(side.bytes().unwrap_or_default());
                assert!(!text.contains(CANARY), "{}", change.path);
            }
        }
    }
    assert!(changes >= 2);
    // The command that received it was shown to the user first; the later one was ordinary.
    let commands: Vec<_> = turn
        .asked
        .iter()
        .filter(|request| request.tool == "run_command")
        .map(|request| (request.context.secrets.clone(), request.context.explicit))
        .collect();
    assert_eq!(commands[0], (vec!["TOKEN".to_string()], true));
    assert_eq!(commands[1], (Vec::new(), false));
}

#[cfg(unix)]
#[test]
fn a_secret_file_is_private_and_gone_after_the_command() {
    let script = "ls -l \"$KEY\" | cut -c1-10; echo \"at=$KEY\"; cat \"$KEY\"";
    let turn = run_turn(
        "secret-file",
        HarnessMode::Build,
        vec![
            call(
                "c1",
                "request_secret",
                json!({"name": "KEY", "reason": "signing key", "as_file": true}),
            ),
            call("c2", "run_command", json!({"command": script})),
            answer("done"),
        ],
        Some(typing),
    );
    let output = &turn.tool_results()[1];
    assert!(output.contains("-rw-------"), "{output}");
    assert!(output.contains("[redacted secret]"), "{output}");
    assert!(!output.contains(CANARY), "{output}");
    let path = output
        .lines()
        .find_map(|line| line.strip_prefix("at="))
        .expect("path");
    assert!(!Path::new(path).exists(), "{path}");
}

/// With the sandbox on, the command reads its own secret file and no other one.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_confined_command_reads_its_own_secret_file_and_no_other() {
    use lumen_common::sandbox::{Level, Support, scoped_level, support};
    if matches!(support(), Support::Unavailable(_)) {
        assert_ne!(std::env::consts::OS, "macos", "macOS must enforce");
        return;
    }
    // A file another command of this process holds at the same time.
    let other = lumen_common::sandbox::secret_root()
        .expect("folder")
        .join("other-command");
    std::fs::create_dir_all(&other).expect("folder");
    std::fs::write(other.join("key"), "OTHERSECRET").expect("write");
    let _level = scoped_level(Level::Workspace);
    let script = format!(
        "cat \"$KEY\"; echo; cat '{}' 2>/dev/null || echo refused",
        other.join("key").display()
    );
    let turn = run_turn(
        "secret-file-confined",
        HarnessMode::Build,
        vec![
            call(
                "c1",
                "request_secret",
                json!({"name": "KEY", "reason": "signing key", "as_file": true}),
            ),
            call("c2", "run_command", json!({"command": script})),
            answer("done"),
        ],
        Some(typing),
    );
    let _ = std::fs::remove_dir_all(&other);
    let output = &turn.tool_results()[1];
    assert!(output.contains("[redacted secret]"), "readable: {output}");
    assert!(output.contains("refused"), "{output}");
    assert!(!output.contains("OTHERSECRET"), "{output}");
    assert!(!output.contains(CANARY), "{output}");
}

#[test]
fn runs_without_a_person_fail_with_a_message() {
    let auto: Reply = |request| auto_approve_hook()(request.clone());
    for (tag, hook) in [("secret-headless", Some(auto)), ("secret-nohook", None)] {
        let turn = run_turn(
            tag,
            HarnessMode::Build,
            vec![
                call(
                    "c1",
                    "request_secret",
                    json!({"name": "TOKEN", "reason": "to deploy"}),
                ),
                call(
                    "c2",
                    "wait_for_user",
                    json!({"instructions": "approve the sign-in"}),
                ),
                answer("done"),
            ],
            hook,
        );
        let results = turn.tool_results();
        for result in &results {
            assert!(result.contains("headless or unattended"), "{tag}: {result}");
        }
        assert_eq!(results.len(), 2);
    }
}

#[test]
fn a_refusal_an_empty_card_and_a_finished_step_read_differently() {
    let reply: Reply = |request| match &request.kind {
        ApprovalKind::Secret(ask) if ask.name == "REFUSED" => {
            ApprovalDecision::DenyWith("they declined".into())
        }
        // Approved without a value: a surface that only knows yes and no.
        _ => ApprovalDecision::Approve,
    };
    let turn = run_turn(
        "secret-answers",
        HarnessMode::Build,
        vec![
            call(
                "c1",
                "request_secret",
                json!({"name": "REFUSED", "reason": "r"}),
            ),
            call(
                "c2",
                "request_secret",
                json!({"name": "EMPTY", "reason": "r"}),
            ),
            call(
                "c3",
                "wait_for_user",
                json!({"instructions": "plug in the key"}),
            ),
            answer("done"),
        ],
        Some(reply),
    );
    let results = turn.tool_results();
    assert!(results[0].contains("they declined"), "{results:?}");
    assert!(results[1].contains("no value was entered"), "{results:?}");
    assert!(results[2].contains("step is done"), "{results:?}");
}

#[test]
fn plan_mode_asks_for_no_secret_and_subagents_are_not_offered_the_tools() {
    let turn = run_turn(
        "secret-plan",
        HarnessMode::Plan,
        vec![
            call(
                "c1",
                "request_secret",
                json!({"name": "TOKEN", "reason": "r"}),
            ),
            answer("done"),
        ],
        Some(typing),
    );
    assert!(turn.asked.is_empty());
    assert!(turn.tool_results()[0].contains("Plan mode"));
    let offered = |include_task, mode| {
        let scope = crate::native::ToolScope::detect(
            &temp_root("secret-scope"),
            &ChatRequest {
                mode,
                ..ChatRequest::for_test()
            },
        );
        crate::native::tool_definitions_for(&[], include_task, scope).to_string()
    };
    let main = offered(true, HarnessMode::Build);
    assert!(main.contains(REQUEST_SECRET) && main.contains(WAIT_FOR_USER));
    assert!(!offered(false, HarnessMode::Build).contains(REQUEST_SECRET));
    assert!(!offered(true, HarnessMode::Plan).contains(REQUEST_SECRET));
}
