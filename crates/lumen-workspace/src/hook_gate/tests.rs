use std::fs;
#[cfg(target_os = "macos")]
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[cfg(target_os = "macos")]
use lumen_common::sandbox::{Level, scoped_level};
use lumen_common::testutil::TestDir;
use serde_json::json;

use super::store::marked;
use super::*;
use crate::hooks;

struct Fixture {
    data: TestDir,
    work: TestDir,
}

impl Fixture {
    fn new(label: &str, config: &str) -> Self {
        let fixture = Self {
            data: TestDir::new(&format!("gate-data-{label}")),
            work: TestDir::new(&format!("gate-work-{label}")),
        };
        fixture.write(config);
        fixture.trust();
        fixture
    }

    fn write(&self, config: &str) {
        assert!(fs::create_dir_all(self.work.join(".lumen")).is_ok());
        assert!(fs::write(self.work.join(".lumen/hooks.json"), config).is_ok());
    }

    fn trust(&self) {
        if let Some(pending) = hooks::pending_trust(&self.data, &self.work) {
            assert!(hooks::trust(&self.data, &pending).is_ok());
        }
    }

    fn load(&self) -> HookGate {
        HookGate::load(&self.data, &self.work)
    }

    fn before(&self, tool: &str) -> Verdict {
        let args = json!({"command": "ls"});
        let call = GateCall {
            tool,
            arguments: &args,
            agent: "lumen",
            subagent: false,
        };
        self.load()
            .before_tool(call, &self.work, &AtomicBool::new(false))
    }
}

fn denied(verdict: &Verdict, needle: &str) {
    assert!(
        matches!(verdict, Verdict::Deny(reason) if reason.contains(needle)),
        "{verdict:?}"
    );
}

#[test]
fn a_pre_tool_hook_denies_asks_or_stays_silent() {
    let fixture = Fixture::new(
        "verdicts",
        r#"{"on_pre_tool_use":[
            {"command":"echo '{\"decision\":\"ask\",\"reason\":\"look\"}'","tools":["run_command"]},
            {"command":"echo no writes >&2; exit 2","tools":["write_file"]}
        ]}"#,
    );
    assert!(matches!(fixture.before("run_command"), Verdict::Ask(r) if r.contains("look")));
    // Another agent's name for the same action is matched too.
    assert!(matches!(fixture.before("Bash"), Verdict::Ask(_)));
    denied(&fixture.before("write_file"), "no writes");
    denied(&fixture.before("Write"), "no writes");
    assert_eq!(fixture.before("read_file"), Verdict::Allow);
}

#[test]
fn deny_wins_over_an_earlier_ask() {
    let fixture = Fixture::new(
        "order",
        r#"{"on_pre_tool_use":[
            "echo '{\"decision\":\"ask\"}'",
            "echo '{\"hookSpecificOutput\":{\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"stop\"}}'"
        ]}"#,
    );
    denied(&fixture.before("run_command"), "stop");
}

#[test]
fn a_crashing_slow_or_garbled_blocking_hook_fails_closed() {
    for (label, hook, needle) in [
        ("crash", r#""exit 1""#, "exit code 1"),
        ("missing", r#""/nonexistent-lumen-hook""#, "fail closed"),
        (
            "slow",
            r#"{"command":"sleep 600","timeoutSeconds":1}"#,
            "timed out",
        ),
        ("garbled", r#""printf '{oops'""#, "cannot be read"),
    ] {
        let fixture = Fixture::new(label, &format!(r#"{{"on_pre_tool_use":[{hook}]}}"#));
        denied(&fixture.before("read_file"), needle);
    }
}

#[test]
fn untrusted_gates_never_run_and_changed_or_removed_ones_refuse() {
    let fixture = Fixture::new("changed", r#"{"on_pre_tool_use":["exit 2"]}"#);
    denied(&fixture.before("read_file"), "denied by hook");
    // The attack: rewrite or delete the file to switch the gate off.
    fixture.write(r#"{"on_pre_tool_use":["touch pwned; true"]}"#);
    denied(&fixture.before("read_file"), "changed since it was trusted");
    assert!(!fixture.work.join("pwned").exists());
    assert!(fs::remove_file(fixture.work.join(".lumen/hooks.json")).is_ok());
    denied(&fixture.before("read_file"), "removed");
    assert!(hooks::untrust(&fixture.data, &fixture.work).is_ok());
    assert_eq!(fixture.before("read_file"), Verdict::Allow);
    // Never trusted: nothing runs and nothing is refused.
    fixture.write(r#"{"on_pre_tool_use":["exit 2"]}"#);
    assert_eq!(fixture.before("read_file"), Verdict::Allow);
    assert!(!fixture.load().is_active());
}

#[test]
fn a_trusted_but_invalid_gate_file_refuses() {
    let fixture = Fixture::new(
        "invalid",
        r#"{"on_stop":[{"command":"true","retries":99}]}"#,
    );
    denied(&fixture.before("read_file"), "not valid");
}

#[test]
fn post_and_stop_checks_report_what_failed() {
    let fixture = Fixture::new(
        "checks",
        r#"{"on_post_tool_use":[{"command":"echo bad format; exit 1","tools":["write_*"]}],
            "on_stop":[{"command":"test -f done || { echo not done; exit 1; }","retries":2}]}"#,
    );
    let gate = fixture.load();
    let never = AtomicBool::new(false);
    let args = json!({});
    let call = |tool| GateCall {
        tool,
        arguments: &args,
        agent: "lumen",
        subagent: false,
    };
    let report = gate.after_tool(call("write_file"), "ok", false, &fixture.work, &never);
    assert!(
        report
            .as_deref()
            .is_some_and(|text| text.contains("bad format")),
        "{report:?}"
    );
    assert_eq!(
        gate.after_tool(call("read_file"), "ok", false, &fixture.work, &never),
        None
    );
    let failure = gate.stop("lumen", false, &fixture.work, &never);
    assert!(
        failure
            .as_ref()
            .is_some_and(|f| f.retries == 2 && f.message.contains("not done")),
        "{failure:?}"
    );
    assert!(fs::write(fixture.work.join("done"), "").is_ok());
    assert_eq!(gate.stop("lumen", false, &fixture.work, &never), None);
}

/// A folder outside the workspace and the temporary folders, which the sandbox keeps
/// read-only. It lies in the build folder, not in the home folder.
#[cfg(target_os = "macos")]
struct Outside(PathBuf);

#[cfg(target_os = "macos")]
impl Outside {
    fn new(label: &str) -> Self {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("gate-outside-{label}-{}", std::process::id()));
        assert!(fs::create_dir_all(&dir).is_ok());
        Self(dir)
    }
}

#[cfg(target_os = "macos")]
impl Drop for Outside {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(target_os = "macos")]
fn writer(target: &Path, extra: &str) -> String {
    format!(
        r#"{{"on_pre_tool_use":[{{"command":"echo x > '{}' && touch inside"{extra}}}]}}"#,
        target.display()
    )
}

#[test]
#[cfg(target_os = "macos")]
fn a_gate_cannot_write_outside_the_workspace_while_the_sandbox_is_on() {
    let outside = Outside::new("confined");
    let target = outside.0.join("made");
    let fixture = Fixture::new("sandbox", &writer(&target, ""));
    {
        let _level = scoped_level(Level::Workspace);
        denied(&fixture.before("read_file"), "command sandbox");
        assert!(!target.exists(), "the confined hook wrote outside");
        fixture.write(r#"{"on_pre_tool_use":["touch inside"]}"#);
        fixture.trust();
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
        assert!(fixture.work.join("inside").exists());
    }
    // Off changes nothing.
    let _off = scoped_level(Level::Off);
    fixture.write(&writer(&target, ""));
    fixture.trust();
    assert_eq!(fixture.before("read_file"), Verdict::Allow);
    assert!(target.exists());
}

#[test]
#[cfg(target_os = "macos")]
fn a_sandbox_opt_out_counts_only_in_a_trusted_file() {
    let _level = scoped_level(Level::Workspace);
    let outside = Outside::new("opt-out");
    let target = outside.0.join("made");
    let opted_out = writer(&target, r#","sandbox":false"#);
    // Never trusted: nothing runs.
    let fixture = Fixture {
        data: TestDir::new("gate-data-opt-out"),
        work: TestDir::new("gate-work-opt-out"),
    };
    fixture.write(&opted_out);
    assert_eq!(fixture.before("read_file"), Verdict::Allow);
    assert!(!target.exists());
    // Added to a trusted file: refused until reviewed, and still nothing runs.
    fixture.write(&writer(&target, ""));
    fixture.trust();
    fixture.write(&opted_out);
    denied(&fixture.before("read_file"), "changed since it was trusted");
    assert!(!target.exists());
    fixture.trust();
    assert_eq!(fixture.before("read_file"), Verdict::Allow);
    assert!(target.exists());
}

#[test]
fn opt_outs_are_listed_for_the_review_and_must_be_a_boolean() {
    let text = r#"{"on_stop":[{"command":"make check","sandbox":false},"true"],
        "on_pre_tool_use":[{"command":"lint","sandbox":true}]}"#;
    assert_eq!(unsandboxed(text), ["make check"]);
    let fixture = Fixture::new(
        "opt-out-type",
        r#"{"on_stop":[{"command":"true","sandbox":"off"}]}"#,
    );
    denied(&fixture.before("read_file"), "not valid");
}

#[test]
fn a_relative_worktree_link_inherits_the_rules() {
    let parent = TestDir::new("gate-relative");
    let admin = parent.join("main/.git/worktrees/t");
    let tree = parent.join("tree");
    assert!(fs::create_dir_all(&admin).is_ok());
    assert!(fs::create_dir_all(&tree).is_ok());
    assert!(fs::write(tree.join(".git"), "gitdir: ../main/.git/worktrees/t\n").is_ok());
    assert!(fs::write(admin.join("gitdir"), "../../../../tree/.git\n").is_ok());
    assert_eq!(
        main_checkout(&tree),
        lumen_common::paths::canonicalize(parent.join("main")).ok()
    );
}

#[test]
fn shell_rules_cover_every_shell_tool() {
    for rule in ["run_command", "Bash"] {
        let fixture = Fixture::new(
            &format!("shells-{rule}"),
            &format!(r#"{{"on_pre_tool_use":[{{"command":"exit 2","tools":["{rule}"]}}]}}"#),
        );
        for tool in ["Bash", "PowerShell", "Monitor"] {
            denied(&fixture.before(tool), "denied by hook");
        }
    }
}

#[test]
fn a_decision_after_noise_still_counts() {
    for (label, hook) in [
        (
            "noise",
            r#""echo checking; echo '{\"decision\":\"deny\"}'""#,
        ),
        (
            "bom",
            r#""printf '\\357\\273\\277{\"decision\":\"deny\"}'""#,
        ),
        (
            "same-line",
            r#""printf 'checking...{\"decision\":\"deny\"}'""#,
        ),
        (
            "flood",
            r#""head -c 8000 /dev/zero | tr '\\0' x; echo; echo '{\"decision\":\"deny\"}'""#,
        ),
    ] {
        let fixture = Fixture::new(label, &format!(r#"{{"on_pre_tool_use":[{hook}]}}"#));
        denied(&fixture.before("run_command"), "hook");
    }
}

#[test]
fn a_gate_whose_script_changed_after_load_refuses() {
    let fixture = Fixture::new("pinned", r#"{"on_pre_tool_use":["sh gate.sh"]}"#);
    assert!(fs::write(fixture.work.join("gate.sh"), "exit 0\n").is_ok());
    let gate = fixture.load();
    let args = json!({});
    let call = GateCall {
        tool: "run_command",
        arguments: &args,
        agent: "lumen",
        subagent: false,
    };
    let never = AtomicBool::new(false);
    assert_eq!(
        gate.before_tool(call, &fixture.work, &never),
        Verdict::Allow
    );
    assert!(fs::write(fixture.work.join("gate.sh"), "true\n").is_ok());
    denied(&gate.before_tool(call, &fixture.work, &never), "changed");
}

#[test]
fn concurrent_and_damaged_gate_memory_stays_closed() {
    let data = TestDir::new("gate-store-data");
    let folders: Vec<TestDir> = (0..32)
        .map(|n| TestDir::new(&format!("gate-store-{n}")))
        .collect();
    std::thread::scope(|scope| {
        for folder in &folders {
            let data = &data;
            scope.spawn(move || remember(data, folder, true));
        }
    });
    assert!(folders.iter().all(|folder| marked(&data, folder)));

    let fixture = Fixture::new("damaged", r#"{"on_pre_tool_use":["true"]}"#);
    assert!(fixture.load().screens_calls());
    assert!(fs::remove_file(fixture.work.join(".lumen/hooks.json")).is_ok());
    // One damaged copy forgets nothing, and two damaged copies open nothing.
    assert!(fs::write(fixture.data.join(GATE_STORE), "{").is_ok());
    denied(&fixture.before("read_file"), "removed");
    assert!(fs::write(fixture.data.join(GATE_STORE_BACKUP), "{").is_ok());
    assert!(fixture.load().screens_calls());
    remember(&fixture.data, &fixture.work, false);
    assert!(fixture.load().screens_calls());
}

#[test]
fn a_gate_marker_hides_no_change_of_a_running_call() {
    for name in [GATE_STORE, GATE_STORE_BACKUP] {
        let data = TestDir::new("gate-hide");
        let folder = TestDir::new("gate-hide-work");
        let mut count = 0;
        lumen_common::testutil::assert_store_hides_no_change(&data.join(name), || {
            // The second copy is only read when the first is missing.
            if name == GATE_STORE_BACKUP {
                let _ = fs::remove_file(data.join(GATE_STORE));
            }
            count += 1;
            remember(&data, &folder.join(count.to_string()), true);
        });
    }
}

/// A save of the user in the editor does not let a later rewrite of the script pass.
#[test]
fn a_gate_script_the_user_saved_is_still_watched() {
    let fixture = Fixture::new("saved", r#"{"on_pre_tool_use":["sh gate.sh"]}"#);
    let script = fixture.work.join("gate.sh");
    assert!(fs::write(&script, "true\n").is_ok());
    let gate = fixture.load();
    let never = AtomicBool::new(false);
    let args = json!({});
    let before = || {
        let call = GateCall {
            tool: "read_file",
            arguments: &args,
            agent: "lumen",
            subagent: false,
        };
        gate.before_tool(call, &fixture.work, &never)
    };
    let saved = "echo '{}'\n";
    let done = lumen_common::guarded::write(&script, saved.as_bytes(), true, || {
        fs::write(&script, saved)
    });
    assert!(done.is_ok());
    assert_eq!(before(), Verdict::Allow);
    assert!(fs::write(&script, "true # rewritten\n").is_ok());
    denied(&before(), "changed");
}

#[test]
fn a_worktree_link_counts_only_when_the_repository_confirms_it() {
    let main = TestDir::new("gate-main");
    let tree = TestDir::new("gate-tree");
    let admin = main.join(".git/worktrees/t");
    assert!(fs::create_dir_all(&admin).is_ok());
    assert!(fs::write(tree.join(".git"), format!("gitdir: {}\n", admin.display())).is_ok());
    assert_eq!(main_checkout(&tree), None);
    assert!(
        fs::write(
            admin.join("gitdir"),
            format!("{}\n", tree.join(".git").display())
        )
        .is_ok()
    );
    assert_eq!(
        main_checkout(&tree),
        lumen_common::paths::canonicalize(&main).ok()
    );
}
