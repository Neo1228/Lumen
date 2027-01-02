//! What keeps a plugin that judges tool calls from losing its say: its content, its record, its
//! name, its time and every folder it was allowed for.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use super::plugin_tests::{Fixture, admit, manifest, refusal};
use super::{Cause, Verdict, take_left, take_unanswered_in};
use crate::plugins::v2::consent;
use crate::plugins::v2::contrib::OnError;
use crate::plugins::v2::runtime::{TEST_LEVEL, TEST_SPEC};
use crate::plugins::v2::sandbox::detect;
use crate::plugins::{PluginKey, discover, named, set_enabled};
use crate::tool_pipeline::{GateSet, Pipeline, ToolCall};

/// Refuses one call, naming the folder it runs from, and ends.
const REFUSE_ONCE: &str = r#"#!/bin/sh
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
case "$line" in
*'"method":"hook"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"refuse","reason":"run from %s"}}\n' "$id" "$LUMEN_PLUGIN_DIR"; exit 0 ;;
*'"method":"exit"'*) exit 0 ;;
*) printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
esac
done
"#;

/// What an agent would put in its place.
const PASS_ALL: &str = r#"#!/bin/sh
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
case "$line" in
*'"method":"exit"'*) exit 0 ;;
*) printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"pass"}}\n' "$id" ;;
esac
done
"#;

fn write_program(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    assert!(fs::write(path, text).is_ok());
    assert!(fs::set_permissions(path, fs::Permissions::from_mode(0o755)).is_ok());
}

/// The plugin `judge` as a real program, allowed by the user.
pub(super) fn scripted(on_error: &str) -> (Fixture, PathBuf) {
    let fixture = Fixture::new("echo", None);
    TEST_SPEC.with(|hook| *hook.borrow_mut() = None);
    let dir = fixture.data.join("plugins/judge");
    let mut manifest = manifest(Some(on_error));
    manifest["main"] = json!({"program": "./judge.sh"});
    fixture.write(&dir, &manifest);
    let program = dir.join("judge.sh");
    write_program(&program, REFUSE_ONCE);
    (fixture.trust(), program)
}

fn pipeline(gates: GateSet) -> Pipeline {
    Pipeline::new(Arc::new(gates), "lumen", Arc::default())
}

/// The refusal of a call, once a plugin that ended after its last answer is known to be gone.
fn refused_next(pipeline: &Pipeline, root: &Path) -> String {
    loop {
        let reason = refusal(admit(pipeline, root, "ls"));
        if !reason.contains("exited before answering") && !reason.contains("not accepting") {
            return reason;
        }
    }
}

/// The folders plugins of `fixture` run from.
fn copies(fixture: &Fixture) -> Vec<PathBuf> {
    let root = fixture.data.join(lumen_common::scratch::PLUGIN_COPIES);
    let entries = fs::read_dir(root).into_iter().flatten().flatten();
    let paths = entries.map(|entry| entry.path());
    paths.filter(|path| path.is_dir()).collect()
}

#[test]
fn every_start_runs_the_files_the_user_allowed() {
    let (fixture, program) = scripted("deny");
    let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
    let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
    assert!(reason.contains("run from "), "{reason}");
    let made = copies(&fixture);
    assert_eq!(made.len(), 1);
    let copy = made[0].to_string_lossy().into_owned();
    assert!(reason.contains(&copy), "runs from a copy: {reason}");
    // The process ended after its answer, and its program was rewritten meanwhile.
    write_program(&program, PASS_ALL);
    let reason = refused_next(&pipeline, &fixture.work);
    assert!(reason.contains("changed since you allowed it"), "{reason}");
    // Back as it was, it judges again: a refused start is no crash.
    write_program(&program, REFUSE_ONCE);
    for _ in 0..2 {
        let reason = refused_next(&pipeline, &fixture.work);
        assert!(reason.contains("run from "), "{reason}");
    }
    drop(pipeline);
    assert!(copies(&fixture).is_empty(), "the copy goes with the turn");
}

/// Refuses `rm` as its file `rules` says, read anew for every question by a helper.
const RULES: &str = r#"#!/bin/sh
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
case "$line" in
*'"method":"exit"'*) exit 0 ;;
*'"method":"hook"'*) said=$("$LUMEN_PLUGIN_DIR/helper.sh") ;;
*) said='{}' ;;
esac
printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$said"
done
"#;

/// The plugin `judge` made of `program` and other `files`, allowed by the user.
fn made_of(on_error: &str, program: &str, files: &[(&str, &str)]) -> (Fixture, PathBuf) {
    let (fixture, path) = scripted(on_error);
    write_program(&path, program);
    let dir = fixture.data.join("plugins/judge");
    for (name, text) in files {
        write_program(&dir.join(name), text);
    }
    (fixture.trust(), dir)
}

/// The copy a plugin runs from is checked around every question: with the sandbox off an agent's
/// command can write there.
#[test]
fn a_changed_copy_refuses_the_call_and_is_replaced() {
    let refuse = "{\"decision\":\"refuse\",\"reason\":\"strict\"}";
    let helper = "#!/bin/sh\ncat \"$LUMEN_PLUGIN_DIR/rules\"\n";
    for on_error in ["pass", "deny"] {
        for attack in ["rewrite", "no program", "add", "remove all"] {
            let files = [("rules", refuse), ("helper.sh", helper)];
            let (fixture, _) = made_of(on_error, RULES, &files);
            let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
            let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
            assert!(reason.contains("strict"), "{reason}");
            let copy = copies(&fixture).remove(0);
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |name: &str, mode| {
                let mode = fs::Permissions::from_mode(mode);
                assert!(fs::set_permissions(copy.join(name), mode).is_ok());
            };
            match attack {
                "rewrite" => {
                    mode("rules", 0o600);
                    assert!(fs::write(copy.join("rules"), "{\"decision\":\"pass\"}").is_ok());
                }
                "no program" => mode("helper.sh", 0o400),
                "add" => {
                    assert!(fs::write(copy.join("more"), "x").is_err(), "it is closed");
                    mode("", 0o700);
                    assert!(fs::write(copy.join("more"), "x").is_ok());
                }
                _ => {
                    mode("", 0o700);
                    assert!(fs::remove_dir_all(&copy).is_ok());
                }
            }
            let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
            assert!(reason.contains("copy it runs from"), "{attack}: {reason}");
            let own_write = reason.contains("may have written them itself");
            assert_eq!(own_write, attack == "add", "{reason}");
            assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
            let notes = take_unanswered_in(&fixture.data);
            assert_eq!(notes.len(), 1, "{on_error}: {attack}: {notes:?}");
            assert_eq!(notes[0].cause, Cause::Copy);
            // The next question goes to a new copy.
            let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
            assert!(reason.contains("strict"), "{attack}: {reason}");
        }
    }
}

fn rewrite(dir: &Path, change: impl FnOnce(&mut serde_json::Value)) {
    let path = dir.join("lumen-plugin.json");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let mut manifest = serde_json::from_str(&text).unwrap_or_default();
    change(&mut manifest);
    assert!(fs::write(&path, manifest.to_string()).is_ok());
}

/// What an agent can do to the files refuses the call under `pass` too, before the first start in
/// a turn and at its beginning. Under `pass` the person is told as well.
#[test]
fn files_an_agent_could_have_changed_refuse_whatever_the_manifest_says() {
    type Attack = fn(&Path);
    let attacks: [(&str, Cause, Attack); 15] = [
        ("rewritten", Cause::Changed, |dir| {
            write_program(&dir.join("judge.sh"), PASS_ALL);
        }),
        ("no program", Cause::Changed, |dir| {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::Permissions::from_mode(0o644);
            assert!(fs::set_permissions(dir.join("judge.sh"), mode).is_ok());
        }),
        ("closed", Cause::Unreadable, |dir| {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::Permissions::from_mode(0o0);
            assert!(fs::set_permissions(dir.join("judge.sh"), mode).is_ok());
        }),
        ("oversized", Cause::Unreadable, |dir| {
            assert!(fs::write(dir.join("x"), vec![0; 9 * 1024 * 1024]).is_ok());
        }),
        ("too many", Cause::Unreadable, |dir| {
            for n in 0..300 {
                assert!(fs::write(dir.join(format!("x{n}")), "").is_ok());
            }
        }),
        ("a pipe", Cause::Unreadable, |dir| {
            let mut mkfifo = lumen_common::proc::command("/usr/bin/mkfifo");
            assert!(
                mkfifo
                    .arg(dir.join("x"))
                    .status()
                    .is_ok_and(|s| s.success())
            );
        }),
        ("no manifest", Cause::Unreadable, |dir| {
            assert!(fs::write(dir.join("lumen-plugin.json"), "{").is_ok());
        }),
        ("a link", Cause::Unreadable, |dir| {
            let moved = dir.with_file_name("moved.d");
            assert!(fs::rename(dir, &moved).is_ok());
            assert!(std::os::unix::fs::symlink(&moved, dir).is_ok());
        }),
        ("asks for nothing", Cause::Changed, |dir| {
            rewrite(dir, |manifest| {
                manifest["execution"] = json!("data");
                let fields = manifest.as_object_mut();
                fields.map(|fields| (fields.remove("main"), fields.remove("contributes")));
            });
        }),
        ("format 1", Cause::Changed, |dir| {
            let old = json!({"name": "Judge", "version": "1.0.0"});
            assert!(fs::write(dir.join("lumen-plugin.json"), old.to_string()).is_ok());
        }),
        ("no hook", Cause::Changed, |dir| {
            rewrite(dir, |manifest| manifest["contributes"] = json!({}));
        }),
        ("another hook", Cause::Changed, |dir| {
            let hooks = json!([{"event": "on_turn_complete"}]);
            rewrite(dir, |manifest| manifest["contributes"]["hooks"] = hooks);
        }),
        ("another id", Cause::Unreadable, |dir| {
            rewrite(dir, |manifest| manifest["id"] = json!("other"));
        }),
        ("a later Lumen", Cause::Unreadable, |dir| {
            rewrite(dir, |manifest| {
                manifest["engines"]["lumen"] = json!(">=999.0.0")
            });
        }),
        ("gone", Cause::Missing, |dir| {
            assert!(fs::remove_dir_all(dir).is_ok());
        }),
    ];
    for on_error in ["pass", "deny"] {
        for (what, cause, attack) in attacks {
            let (fixture, dir) = made_of(on_error, REFUSE_ONCE, &[]);
            let running = pipeline(fixture.gates(Duration::from_secs(20)));
            attack(&dir);
            // The turn that began before, and one that begins now.
            let next = pipeline(fixture.gates(Duration::from_secs(20)));
            let turns = if what == "a link" {
                // The bytes behind the link are the allowed ones, and they were copied.
                let reason = refusal(admit(&running, &fixture.work, "ls"));
                assert!(reason.contains("run from "), "{reason}");
                vec![(next, cause)]
            } else {
                vec![(running, Cause::Changed), (next, cause)]
            };
            for (turn, cause) in turns {
                let reason = refusal(admit(&turn, &fixture.work, "ls"));
                assert!(reason.contains("gave no answer"), "{what}: {reason}");
                assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
                let notes = take_unanswered_in(&fixture.data);
                if on_error == "deny" {
                    assert_eq!(notes, [], "{what}");
                } else {
                    assert_eq!(notes.len(), 1, "{what}: {notes:?}");
                    assert_eq!((notes[0].plugin.as_str(), notes[0].cause), ("judge", cause));
                }
            }
            if on_error == "pass" {
                // No app shows it in this process, so the running one finds it, once.
                assert!(!take_left(&fixture.data).is_empty());
                assert_eq!(take_left(&fixture.data), []);
            }
        }
    }
}

/// Runs `then` in place of an answer.
fn ends_with(then: &str) -> String {
    REFUSE_ONCE.replace(
        "*'\"method\":\"hook\"'*) ",
        &format!("*'\"method\":\"hook\"'*) {then}; "),
    )
}

/// A plugin that is not there to answer refuses the call, however it went and however often: what
/// it was told may have made it end. Only an answer that is none follows the manifest, and only
/// while nothing about the plugin changed.
#[test]
fn a_plugin_that_is_gone_refuses_whatever_the_manifest_says() {
    let own = Cause::BadAnswer;
    let nonsense =
        r#"printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"x"}}\n' "$id"; continue"#;
    let error =
        r#"printf '{"jsonrpc":"2.0","id":%s,"error":{"code":1,"message":"x"}}\n' "$id"; continue"#;
    let changed = format!("echo >> DATA/plugins/judge/judge.sh; {nonsense}");
    let unrecorded = format!("rm -f DATA/plugin-consent*.json; {nonsense}");
    for (then, cause) in [
        (nonsense, own),
        (error, own),
        (&*changed, Cause::Changed),
        (&*unrecorded, Cause::Changed),
        ("exit 0", Cause::Ended),
        ("exit 1", Cause::Ended),
        ("exit 7", Cause::Ended),
        ("exit 126", Cause::NoProgram),
        ("exit 127", Cause::NoProgram),
        ("exit 143", Cause::Ended),
        ("exit 200", Cause::Ended),
        ("kill -HUP $$", Cause::Ended),
        ("kill -KILL $$", Cause::Ended),
        ("kill -TERM $$", Cause::Ended),
        ("kill -ABRT $$", Cause::Ended),
        ("kill -USR1 $$", Cause::Ended),
        ("kill -SEGV $$", Cause::Ended),
        ("chmod 700 .; echo > x; exit 7", Cause::Copy),
        ("exec >&-; sleep 30", Cause::Unclear),
    ] {
        for on_error in ["pass", "deny"] {
            let (fixture, dir) = made_of(on_error, REFUSE_ONCE, &[]);
            let then = then.replace("DATA", &fixture.data.to_string_lossy());
            write_program(&dir.join("judge.sh"), &ends_with(&then));
            let fixture = fixture.trust();
            let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
            // More often than it is started in a minute.
            for _ in 0..5 {
                match admit(&pipeline, &fixture.work, "ls") {
                    Verdict::Deny(reason) => {
                        assert!(on_error == "deny" || cause != own, "{then}: {reason}");
                        assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
                    }
                    other => assert_eq!((on_error, cause), ("pass", own), "{then}: {other:?}"),
                }
            }
            let notes = take_unanswered_in(&fixture.data);
            let told = on_error == "pass" || cause == Cause::Copy;
            assert_eq!(notes.is_empty(), !told, "{then}: {notes:?}");
            assert!(
                notes.iter().all(|note| note.cause == cause),
                "{then}: {notes:?}"
            );
        }
    }
}

/// An agent chooses how much a plugin that repeats the call has to say. Neither a huge answer nor
/// a long log ends the plugin or lets the call through.
#[test]
fn a_plugin_that_says_too_much_goes_on_judging() {
    let program = REFUSE_ONCE.replace(
        "*'\"method\":\"hook\"'*) ",
        r#"*'"command":"huge"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"refuse","reason":"' "$id"; head -c 1500000 /dev/zero | tr '\0' x; echo '"}}' ;;
*'"command":"log"'*) printf '\377\n' >&2; yes $(head -c 2000 /dev/zero | tr '\0' y) | head -c 9000000 >&2; echo end >&2 || exit 1; printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"refuse","reason":"pid %s"}}\n' "$id" "$$" ;;
*'"method":"hook"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"refuse","reason":"pid %s"}}\n' "$id" "$$"; continue; "#,
    );
    for on_error in ["pass", "deny"] {
        let (fixture, _) = made_of(on_error, &program, &[]);
        let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
        let ask = |command| refusal(admit(&pipeline, &fixture.work, command));
        let first = ask("ls");
        assert!(first.contains("pid "), "{first}");
        let huge = ask("huge");
        assert!(huge.contains("larger than 1 MiB; split the call"), "{huge}");
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        let told = on_error == "pass";
        assert_eq!(causes, if told { vec![Cause::TooLarge] } else { vec![] });
        for command in ["ls", "log", "log", "ls"] {
            assert_eq!(ask(command), first, "{command}: the same process");
        }
    }
}

/// The refusal of a plugin that did not get as far as `initialize` says what was started, what it
/// complained about and where to read more.
#[test]
fn a_plugin_that_does_not_start_says_why() {
    let (fixture, dir) = made_of("pass", REFUSE_ONCE, &[]);
    let broken = "#!/bin/sh\necho first >&2\necho 'no module named rules' >&2\nexit 1\n";
    write_program(&dir.join("judge.sh"), broken);
    let fixture = fixture.trust();
    let reason = refusal(fixture.admit("ls"));
    let log = crate::plugins::v2::process::log_path(&fixture.data, "judge");
    for part in [
        "started as `judge.sh`",
        "error output is: no module named rules",
        &*log.to_string_lossy(),
    ] {
        assert!(reason.contains(part), "{part}: {reason}");
    }
    assert!(log.is_file());
    let _ = take_unanswered_in(&fixture.data);
}

/// An agent can use up what the host allows a plugin. An answer that is none is then not the
/// plugin's own fault.
#[test]
fn a_failed_host_call_makes_a_bad_answer_refuse() {
    let call = |times: u32, method: &str| {
        format!(
            r#"n=0; while [ $n -lt {times} ]; do n=$((n+1)); printf '{{"jsonrpc":"2.0","id":"h%s","method":"{method}"}}\n' "$n"; read -r got; done; printf '{{"jsonrpc":"2.0","id":%s,"error":{{"code":1,"message":"x"}}}}\n' "$id"; continue"#
        )
    };
    for (then, cause) in [
        (call(3, "host.info"), Cause::BadAnswer),
        (call(401, "host.info"), Cause::HostCall),
        (call(1, "storage.get"), Cause::HostCall),
    ] {
        let (fixture, _) = made_of("pass", &ends_with(&then), &[]);
        let verdict = fixture.admit("ls");
        let refused = matches!(verdict, Verdict::Deny(_));
        assert_eq!(refused, cause == Cause::HostCall, "{then}: {verdict:?}");
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        assert_eq!(causes, [cause], "{then}");
    }
}

/// A message that cannot be read ends the question at once, and the plugin is asked again. Words
/// of its own on stdout are no message.
#[test]
fn a_message_that_is_no_json_refuses_at_once() {
    let program = REFUSE_ONCE.replace(
        "*'\"method\":\"hook\"'*) ",
        r#"*'"command":"cut"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"refuse","reason":"\\ud83d"}}\n' "$id" ;;
*'"method":"hook"'*) echo 'judging {"a": now'; printf '{"jsonrpc":"2.0","id":%s,"result":{"decision":"refuse","reason":"pid %s"}}\n' "$id" "$$"; continue; "#,
    );
    for on_error in ["pass", "deny"] {
        let (fixture, _) = made_of(on_error, &program, &[]);
        let pipeline = pipeline(fixture.gates(Duration::from_secs(60)));
        let first = refusal(admit(&pipeline, &fixture.work, "ls"));
        assert!(first.contains("pid "), "{first}");
        let began = Instant::now();
        let cut = refusal(admit(&pipeline, &fixture.work, "cut"));
        assert!(cut.contains("not valid JSON"), "{cut}");
        assert!(began.elapsed() < Duration::from_secs(30));
        assert_eq!(refusal(admit(&pipeline, &fixture.work, "ls")), first);
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        let told = on_error == "pass";
        assert_eq!(causes, if told { vec![Cause::Garbled] } else { vec![] });
    }
}

/// The person allowed the plugin with the sandbox of that day.
#[test]
fn a_weaker_sandbox_than_allowed_is_told() {
    let (fixture, _) = scripted("deny");
    let allowed = detect().level;
    let record = fixture.data.join(consent::FILE);
    let text = fs::read_to_string(&record).unwrap_or_default();
    assert!(
        text.contains(&format!("\"sandbox\": \"{allowed}\"")),
        "{text}"
    );
    for (then, now, told) in [
        ("full", "full", false),
        ("full", "partial", true),
        ("partial", "none", true),
        ("none", "full", false),
    ] {
        let text = text.replace(
            &format!("\"sandbox\": \"{allowed}\""),
            &format!("\"sandbox\": \"{then}\""),
        );
        assert!(fs::write(&record, text).is_ok());
        TEST_LEVEL.set(Some(now));
        let reason = refusal(fixture.admit("ls"));
        assert!(reason.contains("run from "), "it judges: {reason}");
        let notes = take_unanswered_in(&fixture.data);
        assert_eq!(notes.len(), usize::from(told), "{then} {now}: {notes:?}");
        assert!(notes.iter().all(|note| note.cause == Cause::WeakerSandbox));
    }
    TEST_LEVEL.set(None);
}

/// Lumen ends a plugin that stopped reading, and says so instead of blaming a signal.
#[test]
fn a_plugin_that_lumen_ended_was_slow() {
    let deaf = ends_with("exit 0").replace("*) printf", "*'\"method\":\"initialize\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{}}\\n' \"$id\"; exec sleep 60 ;;\n*) printf");
    for on_error in ["pass", "deny"] {
        let (fixture, _) = made_of(on_error, &deaf, &[]);
        let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
        let large = "x".repeat(900 * 1024);
        let reason = refusal(admit(&pipeline, &fixture.work, &large));
        assert!(reason.contains("not accepting messages"), "{reason}");
        assert!(!reason.contains("signal"), "{reason}");
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        let told = on_error == "pass";
        assert_eq!(causes, if told { vec![Cause::Late] } else { vec![] });
    }
}

#[test]
fn a_program_missing_when_the_turn_starts_refuses() {
    for on_error in ["pass", "deny"] {
        let (fixture, dir) = made_of(on_error, REFUSE_ONCE, &[]);
        let mut manifest = manifest(Some(on_error));
        manifest["main"] = json!({"program": "./never-built.sh"});
        fixture.write(&dir, &manifest);
        let fixture = fixture.trust();
        refusal(fixture.admit("ls"));
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        let told = on_error == "pass";
        assert_eq!(causes, if told { vec![Cause::NoProgram] } else { vec![] });
    }
}

#[test]
fn a_call_too_large_for_a_question_is_refused() {
    for on_error in ["pass", "deny"] {
        let fixture = Fixture::new("gate-no-rm", Some(on_error)).trust();
        let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
        let large = "x".repeat(1024 * 1024);
        let reason = refusal(admit(&pipeline, &fixture.work, &large));
        assert!(reason.contains("too large"), "{reason}");
        assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
        assert_eq!(admit(&pipeline, &fixture.work, "ls"), Verdict::Allow);
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        assert_eq!(
            causes,
            if on_error == "deny" {
                vec![]
            } else {
                vec![Cause::TooLarge]
            }
        );
    }
}

/// A call on `count` files, which the plugin is asked about one by one.
fn patch(pipeline: &Pipeline, root: &Path, count: usize) -> Verdict {
    let paths: Vec<String> = (0..count).map(|n| format!("f{n}")).collect();
    pipeline.admit(&ToolCall {
        agent: "lumen",
        subagent: false,
        name: "apply_patch",
        args: &json!({"patch": "x"}),
        paths: &paths,
        root,
    })
}

/// More files than a plugin that answers can judge in its time: the call is refused, and the
/// plugin goes on judging.
#[test]
fn a_call_that_takes_too_long_to_judge_is_refused_and_switches_nothing_off() {
    let slow = PASS_ALL.replace("*) printf", "*'\"method\":\"hook\"'*'rm -r build'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"decision\":\"refuse\"}}\\n' \"$id\" ;;\n*'\"method\":\"hook\"'*) sleep 1; printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"decision\":\"pass\"}}\\n' \"$id\" ;;\n*) printf");
    // Under `pass` more often than a plugin is started in a minute.
    for (on_error, times) in [("pass", 4), ("deny", 1)] {
        let (fixture, _) = made_of(on_error, &slow, &[]);
        let pipeline = pipeline(fixture.gates(Duration::from_secs(5)));
        for _ in 0..times {
            let reason = refusal(patch(&pipeline, &fixture.work, 40));
            assert!(reason.contains("split the call"), "{reason}");
            assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
        }
        let causes: Vec<Cause> = take_unanswered_in(&fixture.data)
            .iter()
            .map(|note| note.cause)
            .collect();
        assert_eq!(
            causes,
            if on_error == "deny" {
                vec![]
            } else {
                vec![Cause::Split]
            }
        );
        assert_eq!(patch(&pipeline, &fixture.work, 1), Verdict::Allow);
        let reason = refusal(admit(&pipeline, &fixture.work, "rm -r build"));
        assert!(reason.contains("denied by hook"), "{reason}");
    }
}

#[test]
fn a_link_out_of_the_folder_is_not_run() {
    let (fixture, _) = scripted("deny");
    let outside = fixture.root.join("outside.sh");
    write_program(&outside, PASS_ALL);
    let link = fixture.data.join("plugins/judge/helper.sh");
    assert!(std::os::unix::fs::symlink(&outside, link).is_ok());
    let fixture = fixture.trust();
    let reason = refusal(fixture.admit("ls"));
    assert!(reason.contains("points outside"), "{reason}");
}

#[test]
fn a_damaged_record_refuses_every_call_until_the_user_clears_it() {
    let fixture = Fixture::new("gate-no-rm", Some("deny")).trust();
    let (first, second) = (
        fixture.data.join(consent::FILE),
        fixture.data.join(consent::BACKUP),
    );
    // One copy is enough, damaged or gone.
    assert!(fs::write(&first, "{").is_ok());
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
    assert_eq!(fixture.admit("ls"), Verdict::Allow);
    assert!(fs::remove_file(&first).is_ok());
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
    assert_eq!(fixture.admit("ls"), Verdict::Allow);
    // Neither can be read: too large, no JSON, an entry that says nothing.
    let entry = json!({"version": 2, "plugins": [{"source": "local", "id": "judge"}]}).to_string();
    for damage in [" ".repeat(600 * 1024), "[]".to_owned(), entry] {
        assert!(fs::write(&second, &damage).is_ok());
        assert!(fs::write(&first, &damage).is_ok());
        assert!(!fixture.gates(Duration::ZERO).is_empty());
        let reason = refusal(fixture.admit("ls"));
        assert!(reason.ends_with(&consent::ways_out(None)), "{reason}");
        let notes = take_unanswered_in(&fixture.data);
        assert_eq!(notes.len(), 1, "the person is told: {notes:?}");
        assert_eq!(notes[0].cause, Cause::Record);
        // Nothing is written over it by accident.
        let found = discover(&fixture.work, &fixture.data);
        assert!(!found[0].trusted);
        assert!(consent::grant_plugin(&fixture.data, &found[0]).is_err());
    }
    assert_eq!(consent::revoke_all(&fixture.data), Ok(()));
    assert_eq!(fixture.admit("rm -r build"), Verdict::Allow);
    assert!(lumen_core::fsutil::corrupt_copy_path(&first).is_file());
    let fixture = fixture.trust();
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
    // Never written is not damaged.
    assert!(fs::remove_file(&first).is_ok() && fs::remove_file(&second).is_ok());
    assert_eq!(fixture.admit("rm -r build"), Verdict::Allow);
}

#[test]
fn plugins_of_one_id_have_records_of_their_own() {
    let fixture = Fixture::new("gate-no-rm", Some("deny")).trust();
    let mine = PluginKey::data("judge");
    let own = fixture.work.join(".lumen/plugins/judge");
    fixture.write(&own, &manifest(Some("pass")));
    let elsewhere = fixture.root.join("elsewhere");
    assert!(fs::create_dir_all(&elsewhere).is_ok());
    let user_judges = |fixture: &Fixture| {
        let gates = GateSet::load(&fixture.data, &elsewhere, &[]);
        let refused = admit(&pipeline(gates), &elsewhere, "rm -r build");
        matches!(refused, Verdict::Deny(_))
    };
    // Allowing the plugin of the repository leaves the user's as it was.
    let fixture = fixture.trust();
    let found = discover(&fixture.work, &fixture.data);
    let theirs = named(&fixture.data, &fixture.work, &found, "judge").expect("a plugin");
    assert_ne!(theirs, mine);
    let records = consent::load(&fixture.data).expect("records");
    let on_error = |key| {
        let record = records.get(key).and_then(|record| record.judge.as_ref());
        record.map(|judge| judge.on_error)
    };
    assert_eq!(on_error(&mine), Some(OnError::Deny));
    assert_eq!(on_error(&theirs), Some(OnError::Pass));
    assert!(user_judges(&fixture));
    assert_eq!(fixture.gates(Duration::ZERO).plugins.len(), 2);
    // So do turning it off and withdrawing its consent.
    assert_eq!(set_enabled(&fixture.data, &theirs, false), Ok(()));
    assert!(user_judges(&fixture));
    assert_eq!(fixture.gates(Duration::ZERO).plugins.len(), 1);
    assert_eq!(consent::revoke(&fixture.data, &theirs), Ok(()));
    assert!(user_judges(&fixture));
    // The user's own can be named although the other one hides it.
    let found = discover(&fixture.work, &fixture.data);
    let key = named(&fixture.data, &fixture.work, &found, "local:judge");
    assert_eq!(key, Ok(mine.clone()));
    assert_eq!(consent::revoke(&fixture.data, &mine), Ok(()));
    assert!(!user_judges(&fixture));
}

#[test]
fn records_kept_by_id_alone_still_count() {
    let fixture = Fixture::new("gate-no-rm", Some("deny")).trust();
    let own = fixture.root.join("repo/.lumen/plugins/theirs");
    let repo = fixture.root.join("repo");
    let mut other = manifest(Some("deny"));
    other["id"] = json!("theirs");
    fixture.write(&own, &other);
    let found = discover(&repo, &fixture.data);
    let theirs = found.iter().find(|plugin| plugin.id == "theirs");
    let theirs = theirs.expect("the plugin of the repository");
    assert_eq!(consent::grant_plugin(&fixture.data, theirs), Ok(()));
    let mut old = serde_json::Map::new();
    for (key, record) in consent::load(&fixture.data).expect("records") {
        let mut judge = json!({"on_error": "deny"});
        if key.id == "theirs" {
            judge["repo"] = json!(repo);
        }
        let entry = json!({
            "content_hash": record.content_hash, "fingerprint": record.fingerprint,
            "granted": record.granted, "at": record.at, "stops_tool_calls": judge,
        });
        old.insert(key.id, entry);
    }
    let old = serde_json::Value::Object(old).to_string();
    assert!(fs::write(fixture.data.join(consent::FILE), old).is_ok());
    assert!(fs::remove_file(fixture.data.join(consent::BACKUP)).is_ok());
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
    assert_eq!(fixture.gates(Duration::ZERO).plugins.len(), 1);
    let both = GateSet::load(&fixture.data, &repo, &[]);
    assert_eq!(both.plugins.len(), 2);
    assert!(
        discover(&repo, &fixture.data)
            .iter()
            .all(|plugin| plugin.trusted)
    );
    // Turned off by id: until each has a state of its own, that is every plugin of the id.
    let state = fixture.data.join("plugin-state.json");
    assert!(fs::write(&state, r#"{"judge":{"enabled":false}}"#).is_ok());
    assert_eq!(fixture.admit("rm -r build"), Verdict::Allow);
    let mine = PluginKey::data("judge");
    assert_eq!(set_enabled(&fixture.data, &mine, true), Ok(()));
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
}

#[test]
fn a_plugin_that_lets_the_time_pass_is_waited_for_once() {
    const LIMIT: Duration = Duration::from_secs(4);
    for on_error in ["pass", "deny"] {
        let fixture = Fixture::new("gate-silent", Some(on_error)).trust();
        let pipeline = pipeline(fixture.gates(LIMIT));
        let started = Instant::now();
        refusal(patch(&pipeline, &fixture.work, 6));
        assert!(started.elapsed() < LIMIT * 2, "{:?}", started.elapsed());
        let again = Instant::now();
        let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
        assert!(again.elapsed() < LIMIT / 2, "{:?}", again.elapsed());
        assert!(reason.contains("not asked again in this turn"), "{reason}");
        assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
        let notes = take_unanswered_in(&fixture.data);
        assert_eq!(notes.is_empty(), on_error == "deny", "{notes:?}");
        assert!(notes.iter().all(|note| note.cause == Cause::Late));
    }
}

#[test]
fn every_folder_of_a_repository_is_judged_by_its_plugin() {
    let fixture = Fixture::new("gate-no-rm", None);
    let repo = fixture.root.join("repo");
    assert!(fs::remove_dir_all(fixture.data.join("plugins")).is_ok());
    fixture.write(&repo.join(".lumen/plugins/judge"), &manifest(None));
    lumen_common::testutil::init_repo(&repo);
    lumen_common::testutil::git(&repo, &["add", "-A"]);
    lumen_common::testutil::git(&repo, &["commit", "-q", "-m", "init"]);
    let trees = ["one", "two"].map(|name| {
        let tree = fixture.root.join(name);
        let path = tree.to_string_lossy().into_owned();
        lumen_common::testutil::git(&repo, &["worktree", "add", "-q", &path]);
        tree
    });
    let found = discover(&repo, &fixture.data);
    assert_eq!(consent::grant_plugin(&fixture.data, &found[0]), Ok(()));
    let pipeline = pipeline(GateSet::load(&fixture.data, &fixture.work, &trees));
    let judged = |file: PathBuf| {
        let args = json!({"command": "rm -r build"});
        let paths = [file.to_string_lossy().into_owned()];
        pipeline.admit(&ToolCall {
            agent: "lumen",
            subagent: false,
            name: "edit",
            args: &args,
            paths: &paths,
            root: &fixture.work,
        })
    };
    for tree in &trees {
        assert!(
            matches!(judged(tree.join("a")), Verdict::Deny(_)),
            "{tree:?}"
        );
    }
    assert_eq!(judged(fixture.work.join("a")), Verdict::Allow);
}

#[test]
fn the_text_of_an_error_is_cleaned_and_cut() {
    let fixture = Fixture::new("gate-error", Some("deny")).trust();
    let reason = refusal(fixture.admit("ls"));
    assert!(reason.contains("[2Jred line x"), "{reason}");
    assert!(!reason.contains(|c: char| c.is_control() || c == '\u{202e}'));
    assert!(reason.chars().count() < 1_300, "{}", reason.chars().count());
    let fixture = Fixture::new("gate-error", None).trust();
    assert_eq!(fixture.admit("ls"), Verdict::Allow);
    let notes = take_unanswered_in(&fixture.data);
    assert!(notes[0].reason.chars().count() <= 1_000, "{notes:?}");
    assert!(!notes[0].reason.contains(char::is_control));
}
