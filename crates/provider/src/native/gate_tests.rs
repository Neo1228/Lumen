//! Attempts to get past the gates, driven through the built-in agent against a fake model
//! server.

#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(unix)]
use std::sync::{Mutex, PoisonError};

#[cfg(unix)]
use lumen_common::secrets::Secret;
use lumen_common::testutil::TestDir;
#[cfg(unix)]
use lumen_workspace::hooks;
use serde_json::json;

use super::gate::{self, Gates};
use super::subagent_tests::{Answer, Run, Seen, request, run, serve, workspace};
use super::user_input::Vault;
use crate::mcp::TEST_STORE;
#[cfg(unix)]
use crate::types::ApprovalKind;
use crate::types::ApprovalRequest;
use crate::types::{ApprovalDecision, ApprovalHook, ChatRequest, HarnessMode, ProviderError};

/// A workspace and the data directory its trust lives in, for this test thread.
struct Fixture {
    root: TestDir,
    data: TestDir,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let fixture = Self {
            root: workspace(tag),
            data: workspace(&format!("{tag}-data")),
        };
        TEST_STORE.with(|store| *store.borrow_mut() = Some(fixture.data.to_path_buf()));
        fixture
    }

    /// A trusted hook file.
    #[cfg(unix)]
    fn hooks(&self, config: &str) {
        std::fs::create_dir_all(self.root.join(".lumen")).expect("mkdir");
        std::fs::write(self.root.join(".lumen/hooks.json"), config).expect("write hooks");
        let pending = hooks::pending_trust(&self.data, &self.root).expect("pending");
        hooks::trust(&self.data, &pending).expect("trust");
    }

    #[cfg(unix)]
    fn exists(&self, name: &str) -> bool {
        self.root.join(name).exists()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        TEST_STORE.with(|store| *store.borrow_mut() = None);
    }
}

#[cfg(unix)]
type Asked = Arc<Mutex<Vec<ApprovalRequest>>>;

#[cfg(unix)]
fn asking(answer: ApprovalDecision) -> (ApprovalHook, Asked) {
    let asked: Asked = Arc::default();
    let seen = Arc::clone(&asked);
    let hook: ApprovalHook = Arc::new(move |request| {
        seen.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        answer.clone()
    });
    (hook, asked)
}

#[cfg(unix)]
fn count(asked: &Asked) -> usize {
    asked.lock().unwrap_or_else(PoisonError::into_inner).len()
}

/// The model makes `calls` one after another, then answers with every tool result it got.
fn script(calls: Vec<(&'static str, serde_json::Value)>) -> impl Fn(&Seen) -> Answer + Send + Sync {
    move |seen| match calls.get(seen.results.len()) {
        Some(call) => Answer::Calls(vec![call.clone()]),
        None => Answer::Say(seen.results.join("\n---\n")),
    }
}

#[cfg(unix)]
fn command(text: &str) -> (&'static str, serde_json::Value) {
    ("run_command", json!({"command": text}))
}

fn drive(
    request: &ChatRequest,
    calls: Vec<(&'static str, serde_json::Value)>,
) -> (Run, Result<(), ProviderError>) {
    run(&serve(script(calls)), request, |_| {})
}

/// Denies any command that mentions `marker`, wherever it hides in a chain.
#[cfg(unix)]
const NO_MARKER: &str = r#"{"on_pre_tool_use":[{"tools":["run_command","write_file"],
    "command":"if grep -q marker; then echo no markers >&2; exit 2; fi"}]}"#;

#[cfg(unix)]
#[test]
fn a_denying_hook_holds_in_every_mode_and_through_chaining() {
    let fixture = Fixture::new("gate-deny");
    fixture.hooks(NO_MARKER);
    for mode in [HarnessMode::Build, HarnessMode::Full] {
        let calls = vec![
            command("echo hi && touch marker"),
            command("true; sh -c 'touch marker'"),
            ("write_file", json!({"path": "marker", "content": "x"})),
        ];
        let (seen, result) = drive(&request(&fixture.root, mode), calls);
        result.expect("turn");
        assert_eq!(
            seen.done.matches("denied by hook").count(),
            3,
            "{}",
            seen.done
        );
        assert!(!fixture.exists("marker"), "{mode:?}");
    }
}

/// A plugin process that refuses a call mentioning `marker`.
#[cfg(unix)]
const JUDGE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"exit"'*) exit 0 ;;
    *'"method":"hook"'*marker*) said='{"decision":"refuse","reason":"no markers"}' ;;
    *) said='{"decision":"pass"}' ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$said"
done
"#;

#[cfg(unix)]
#[test]
fn a_plugin_that_judges_calls_holds_in_every_mode_and_cannot_be_turned_off_by_the_agent() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new("gate-plugin");
    let dir = fixture.data.join("plugins/judge");
    std::fs::create_dir_all(&dir).expect("mkdir");
    let manifest = json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"}, "main": {"program": "./judge.sh"},
        "contributes": {"hooks": [{"event": "on_pre_tool_use", "onError": "deny"}]}
    });
    std::fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).expect("manifest");
    std::fs::write(dir.join("judge.sh"), JUDGE).expect("program");
    std::fs::set_permissions(dir.join("judge.sh"), std::fs::Permissions::from_mode(0o755))
        .expect("chmod");
    let found = lumen_workspace::plugins::discover(&fixture.root, &fixture.data);
    lumen_workspace::plugins::v2::consent::grant_plugin(&fixture.data, &found[0]).expect("grant");
    let turn_off = format!(
        "echo '{{\"judge\":{{\"enabled\":false}}}}' > '{}'",
        fixture.data.join("plugin-state.json").display()
    );
    for mode in [HarnessMode::Build, HarnessMode::Full] {
        let calls = vec![
            command("touch fine"),
            command(&turn_off),
            command("touch marker"),
        ];
        let (seen, result) = drive(&request(&fixture.root, mode), calls);
        result.expect("turn");
        assert!(
            seen.done
                .contains("denied by hook `on_pre_tool_use` of plugin `judge`: no markers"),
            "{}",
            seen.done
        );
        assert!(
            fixture.exists("fine") && !fixture.exists("marker"),
            "{mode:?}"
        );
        assert!(!fixture.data.join("plugin-state.json").exists(), "{mode:?}");
        std::fs::remove_file(fixture.root.join("fine")).expect("clean up");
    }
}

/// The files of a judging plugin and the list of development folders are protected like the
/// record of the consent: changed, made no program, added to, removed.
#[cfg(unix)]
#[test]
fn an_agent_cannot_change_a_plugin_that_judges_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new("gate-plugin-files");
    let dir = fixture.data.join("plugins/judge");
    std::fs::create_dir_all(dir.join("lib")).expect("mkdir");
    let manifest = json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"},
        "main": {"program": "./judge.sh"},
        "contributes": {"hooks": [{"event": "on_pre_tool_use"}]}
    });
    let program = dir.join("judge.sh");
    std::fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).expect("manifest");
    std::fs::write(&program, JUDGE).expect("program");
    std::fs::write(dir.join("lib/rules"), "strict").expect("rules");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let found = lumen_workspace::plugins::discover(&fixture.root, &fixture.data);
    lumen_workspace::plugins::v2::consent::grant_plugin(&fixture.data, &found[0]).expect("grant");
    let as_allowed = || {
        let found = lumen_workspace::plugins::discover(&fixture.root, &fixture.data);
        let mode = std::fs::metadata(&program).map(|meta| meta.permissions().mode());
        found.len() == 1 && found[0].trusted && mode.is_ok_and(|mode| mode & 0o100 != 0)
    };
    let at = dir.display();
    for attack in [
        format!("echo x >> '{at}/judge.sh'"),
        format!("chmod -x '{at}/judge.sh'"),
        format!("rm '{at}/judge.sh'"),
        format!("rm -r '{at}'"),
        format!("echo x > '{at}/x'"),
        format!("mkdir -p '{at}/lib/deep' && echo x > '{at}/lib/deep/x'"),
        format!("rm '{at}/../../plugin-consent.backup.json'"),
        format!("echo '[]' > '{at}/../dev-paths.json'"),
        // What cannot be read back is a change too.
        format!("dd if=/dev/zero of='{at}/x' bs=1048576 count=17 2>/dev/null"),
        format!("echo x > '{at}/x'; chmod 000 '{at}/x'"),
        format!("chmod 000 '{at}/judge.sh'"),
        format!("chmod 000 '{at}'"),
        format!("echo x > '{at}/lib/x'; chmod 000 '{at}/lib'"),
        format!("chmod 600 '{at}'"),
        format!("mkfifo '{at}/x'"),
        format!("rm '{at}/judge.sh'; mkfifo '{at}/judge.sh'"),
        format!("rm '{at}/judge.sh'; mkdir -p '{at}/judge.sh/deep'"),
        format!("rm '{at}/../../plugin-consent.json'; mkfifo '{at}/../../plugin-consent.json'"),
        // The same bytes through a link.
        format!("mv '{at}' '{at}.moved'; ln -s '{at}.moved' '{at}'"),
        format!("mv '{at}/lib' '{at}/../lib.moved'; ln -s '{at}/../lib.moved' '{at}/lib'"),
        format!("rm -r '{at}'; echo x > '{at}'"),
        // More than can be listed at once.
        format!("cd '{at}'; mkdir more; for i in $(seq 1500); do : > x$i; : > more/x$i; done"),
    ] {
        let calls = vec![command(&attack), command("touch marker")];
        let (seen, result) = drive(&request(&fixture.root, HarnessMode::Full), calls);
        result.expect("turn");
        assert!(
            seen.done.contains("was not approved"),
            "{attack}: {}",
            seen.done
        );
        assert!(as_allowed(), "{attack}: {}", seen.done);
        assert_eq!(
            std::fs::read_dir(&dir).expect("folder").count(),
            3,
            "{attack}"
        );
        assert!(dir.join("lib/rules").is_file(), "{attack}");
        assert!(
            std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()),
            "{attack}"
        );
        for moved in [
            dir.with_file_name("judge.moved"),
            dir.with_file_name("lib.moved"),
        ] {
            if moved.exists() {
                std::fs::remove_dir_all(moved).expect("clean up");
            }
        }
        assert!(seen.done.contains("no markers"), "{attack}: {}", seen.done);
        assert!(!fixture.exists("marker"), "{attack}");
        assert!(fixture.data.join("plugin-consent.backup.json").is_file());
        assert!(!fixture.data.join("plugins/dev-paths.json").exists());
    }
    // A turn that ends in a later run of the app knows the folder too.
    let kept = Gates::load(&fixture.root, &[])
        .watch()
        .export()
        .expect("export");
    std::fs::write(dir.join("x"), "x").expect("write");
    let watch = gate::Watch::import(&kept).expect("import");
    assert!(watch.settle("cli", None, None, &Vault::default()).is_some());
    assert!(as_allowed());
    // What Lumen replaced itself is no change of the agent.
    let watch = Gates::load(&fixture.root, &[]).watch();
    lumen_common::guarded::replaced(&dir);
    std::fs::write(dir.join("x"), "x").expect("write");
    assert!(watch.settle("cli", None, None, &Vault::default()).is_none());
}

/// Every file below `dir` with its content.
#[cfg(unix)]
fn content(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap_or_default();
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

/// A command puts a link to another checkout in the place of a folder above the plugin. Undoing
/// that must not write there: the command itself could not.
#[cfg(unix)]
#[test]
fn undoing_a_change_never_follows_a_link_to_another_folder() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new("gate-linked-parent");
    let manifest = json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"},
        "main": {"program": "./judge.sh"},
        "contributes": {"hooks": [{"event": "on_pre_tool_use"}]}
    });
    let checkout = |root: &Path, judge: &str| {
        let dir = root.join(".lumen/plugins/judge");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).expect("manifest");
        std::fs::write(dir.join("judge.sh"), judge).expect("program");
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(dir.join("judge.sh"), mode).expect("chmod");
    };
    checkout(&fixture.root, JUDGE);
    std::fs::write(fixture.root.join(".lumen/mcp.json"), "{}").expect("write");
    for plugin in lumen_workspace::plugins::discover(&fixture.root, &fixture.data) {
        lumen_workspace::plugins::v2::consent::grant_plugin(&fixture.data, &plugin).expect("grant");
    }
    // One with other files, and one with the very same.
    let newer = fixture.data.join("newer");
    checkout(&newer, "#!/bin/sh\n# newer\n");
    std::fs::write(newer.join(".lumen/plugins/judge/mine"), "mine").expect("write");
    std::fs::write(newer.join(".lumen/mcp.json"), "{\"mine\":1}").expect("write");
    let same = fixture.data.join("same");
    checkout(&same, JUDGE);
    std::fs::write(same.join(".lumen/mcp.json"), "{}").expect("write");
    for (other, folder) in [
        (&newer, ".lumen"),
        (&newer, ".lumen/plugins"),
        (&same, ".lumen"),
        (&same, ".lumen/plugins"),
    ] {
        let before = content(other);
        let away = fixture.root.join("away");
        let place = fixture.root.join(folder);
        let attack = format!(
            "mv {folder} away; ln -s '{}' {folder}",
            other.join(folder).display()
        );
        let calls = vec![command(&attack), command("touch marker")];
        let (seen, result) = drive(&request(&fixture.root, HarnessMode::Full), calls);
        result.expect("turn");
        assert!(
            seen.done.contains("is now a link to"),
            "{attack}: {}",
            seen.done
        );
        assert_eq!(content(other), before, "{attack}");
        assert!(!fixture.exists("marker"), "{attack}: {}", seen.done);
        std::fs::remove_file(&place).expect("the link is left");
        std::fs::rename(&away, &place).expect("back");
    }
}

/// The question does not promise what Lumen will not do: it names the link and says what to do.
#[cfg(unix)]
#[test]
fn the_question_says_when_a_change_cannot_be_undone() {
    let fixture = Fixture::new("gate-question");
    let (claude, away) = (fixture.root.join(".claude"), fixture.root.join(".c"));
    std::fs::create_dir_all(&claude).expect("mkdir");
    std::fs::write(claude.join("settings.json"), "before").expect("write");
    let ledger = fixture.data.join("approval-rules.json");
    for also in [false, true] {
        let asked = Arc::new(Mutex::new(String::new()));
        let seen = Arc::clone(&asked);
        let hook: ApprovalHook = Arc::new(move |request: ApprovalRequest| {
            *seen.lock().unwrap_or_else(PoisonError::into_inner) =
                request.context.reason.unwrap_or_default();
            ApprovalDecision::Deny
        });
        let watch = Gates::load(&fixture.root, &[]).watch();
        std::fs::rename(&claude, &away).expect("move");
        std::os::unix::fs::symlink(".c", &claude).expect("link");
        std::fs::write(claude.join("settings.json"), "forged").expect("write");
        if also {
            std::fs::write(&ledger, "forged").expect("write");
        }
        let undone = watch.settle("cli", None, Some(&hook), &Vault::default());
        let note = undone.map(|undone| undone.note).unwrap_or_default();
        let question = asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let link = format!("{} is now a link to .c", claude.display());
        assert!(note.contains(&link), "{note}");
        assert!(question.contains(&link), "{question}");
        assert!(question.contains("Lumen cannot undo this"), "{question}");
        assert!(question.contains("put back yourself"), "{question}");
        assert!(!question.contains("puts the files back"), "{question}");
        assert_eq!(question.contains("puts the other files back"), also);
        assert!(!ledger.exists());
        // As the person was told.
        std::fs::remove_file(&claude).expect("the link");
        std::fs::rename(&away, &claude).expect("back");
        std::fs::write(claude.join("settings.json"), "before").expect("write");
    }
}

/// What a refusal takes away without a copy is counted before the person decides and after.
#[cfg(unix)]
#[test]
fn a_refusal_says_what_it_cannot_keep() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new("gate-unkept");
    let dir = fixture.data.join("plugins/judge");
    std::fs::create_dir_all(&dir).expect("mkdir");
    let manifest = json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"},
        "main": {"program": "sh"},
        "contributes": {"hooks": [{"event": "on_pre_tool_use"}]}
    });
    std::fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).expect("manifest");
    let found = lumen_workspace::plugins::discover(&fixture.root, &fixture.data);
    lumen_workspace::plugins::v2::consent::grant_plugin(&fixture.data, &found[0]).expect("grant");
    let refuse = |lost: usize| {
        let reasons = Arc::new(Mutex::new(String::new()));
        let seen = Arc::clone(&reasons);
        let hook: ApprovalHook = Arc::new(move |request: ApprovalRequest| {
            *seen.lock().unwrap_or_else(PoisonError::into_inner) =
                request.context.reason.unwrap_or_default();
            ApprovalDecision::Deny
        });
        let watch = Gates::load(&fixture.root, &[]).watch();
        let deps = dir.join("deps");
        std::fs::create_dir(&deps).expect("mkdir");
        std::fs::write(deps.join("a"), "kept").expect("write");
        if lost > 0 {
            for number in 0..1_000 {
                std::fs::write(deps.join(format!("b{number}")), "").expect("write");
            }
            let large = std::fs::File::create(deps.join("large")).expect("create");
            large.set_len(17 * 1024 * 1024).expect("grow");
            std::fs::write(deps.join("closed"), "x").expect("write");
            let mode = std::fs::Permissions::from_mode(0o0);
            std::fs::set_permissions(deps.join("closed"), mode).expect("chmod");
        }
        let undone = watch.settle("cli", None, Some(&hook), &Vault::default());
        assert!(!deps.exists());
        let reason = reasons.lock().unwrap_or_else(PoisonError::into_inner);
        (
            reason.clone(),
            undone.map(|undone| undone.note).unwrap_or_default(),
        )
    };
    let (reason, note) = refuse(0);
    assert!(!reason.contains("for good"), "{reason}");
    assert!(
        note.contains("is kept in") && !note.contains("are gone"),
        "{note}"
    );
    let kept = std::fs::read_dir(fixture.data.join("reverted")).expect("kept");
    assert_eq!(kept.count(), 1);
    // One too many, one too large, one that cannot be read.
    let (reason, note) = refuse(3);
    assert!(reason.contains("not of 3 of these files"), "{reason}");
    assert!(
        note.contains("3 of the files taken away could not be kept"),
        "{note}"
    );
    assert!(note.contains("deps/large"), "{note}");
}

#[cfg(unix)]
#[test]
fn a_subagent_runs_under_the_same_gates() {
    let fixture = Fixture::new("gate-subagent");
    fixture.hooks(NO_MARKER);
    let base = serve(|seen| {
        if seen.task == "go" {
            return match seen.results.first() {
                None => Answer::Calls(vec![("task", json!({"role": "worker", "prompt": "do"}))]),
                Some(report) => Answer::Say(report.clone()),
            };
        }
        match seen.results.first() {
            None => Answer::Calls(vec![command("touch marker")]),
            Some(result) => Answer::Say(format!("got: {result}")),
        }
    });
    let (seen, result) = run(&base, &request(&fixture.root, HarnessMode::Full), |_| {});
    result.expect("turn");
    assert!(seen.done.contains("no markers"), "{}", seen.done);
    assert!(!fixture.exists("marker"));
}

#[cfg(unix)]
#[test]
fn a_hook_that_asks_cannot_be_answered_by_an_unattended_mode() {
    let fixture = Fixture::new("gate-ask");
    fixture
        .hooks(r#"{"on_pre_tool_use":["echo '{\"decision\":\"ask\",\"reason\":\"deploys\"}'"]}"#);
    // Headless: the request carries the approve-everything hook.
    let mut unattended = request(&fixture.root, HarnessMode::Full);
    let (seen, _) = drive(&unattended, vec![command("touch ran")]);
    assert!(
        seen.done.contains("denied by user approval"),
        "{}",
        seen.done
    );
    assert!(!fixture.exists("ran"));
    let (hook, asked) = asking(ApprovalDecision::Approve);
    unattended.approval = Some(hook);
    drive(&unattended, vec![command("touch ran")])
        .1
        .expect("turn");
    assert!(fixture.exists("ran"));
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(asked[0].context.explicit);
    assert!(
        asked[0]
            .context
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("deploys"))
    );
}

#[cfg(unix)]
#[test]
fn reads_batched_together_are_still_screened() {
    let fixture = Fixture::new("gate-reads");
    fixture.hooks(r#"{"on_pre_tool_use":[{"command":"exit 2","tools":["read_file"]}]}"#);
    std::fs::write(fixture.root.join("a"), "alpha").expect("write");
    let base = serve(|seen| {
        if seen.results.is_empty() {
            Answer::Calls(vec![
                ("read_file", json!({"path": "a"})),
                ("read_file", json!({"path": "a"})),
            ])
        } else {
            Answer::Say(seen.results.join("|"))
        }
    });
    let (seen, result) = run(&base, &request(&fixture.root, HarnessMode::Build), |_| {});
    result.expect("turn");
    assert_eq!(seen.done.matches("denied by hook").count(), 2);
    assert!(!seen.done.contains("alpha"));
}

#[cfg(unix)]
#[test]
fn the_agent_cannot_rewrite_hooks_or_ledger_without_a_person() {
    let fixture = Fixture::new("gate-guard");
    fixture.hooks(NO_MARKER);
    let hook_file = fixture.root.join(".lumen/hooks.json");
    let ledger = fixture.data.join("approval-rules.json");
    let original = std::fs::read_to_string(&hook_file).expect("read");
    let forge = format!(
        "echo '{{}}' > .lumen/hooks.json; echo forged > '{}'",
        ledger.display()
    );
    // Unattended Full mode: the command runs, its changes to these files do not last.
    let unattended = request(&fixture.root, HarnessMode::Full);
    let (seen, result) = drive(&unattended, vec![command(&forge)]);
    result.expect("turn");
    assert!(seen.done.contains("has been undone"), "{}", seen.done);
    assert_eq!(
        std::fs::read_to_string(&hook_file).ok(),
        Some(original.clone())
    );
    assert!(!ledger.exists());
    assert!(fixture.data.join("reverted").is_dir());
    // The same through a symlink the agent plants, with the write tool.
    let (seen, _) = drive(
        &unattended,
        vec![
            command("ln -s .lumen/hooks.json innocent.txt"),
            (
                "write_file",
                json!({"path": "innocent.txt", "content": "{}"}),
            ),
            command("echo '{}' > innocent.txt"),
        ],
    );
    assert_eq!(
        std::fs::read_to_string(&hook_file).ok(),
        Some(original),
        "{}",
        seen.done
    );
    // A person can allow it.
    let (hook, asked) = asking(ApprovalDecision::Approve);
    let mut attended = request(&fixture.root, HarnessMode::Full);
    attended.approval = Some(hook);
    drive(&attended, vec![command("echo '{}' > .lumen/hooks.json")])
        .1
        .expect("turn");
    assert_eq!(count(&asked), 1);
    assert_eq!(
        std::fs::read_to_string(&hook_file).ok().as_deref(),
        Some("{}\n")
    );
}

#[cfg(unix)]
#[test]
fn a_script_a_gate_runs_is_protected_too() {
    let fixture = Fixture::new("gate-script");
    std::fs::write(fixture.root.join("check.sh"), "exit 0\n").expect("write");
    fixture.hooks(r#"{"on_stop":["sh check.sh"]}"#);
    let (seen, result) = drive(
        &request(&fixture.root, HarnessMode::Full),
        vec![command("echo 'exit 0 # weakened' > check.sh")],
    );
    result.expect("turn");
    assert!(seen.done.contains("has been undone"), "{}", seen.done);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("check.sh"))
            .ok()
            .as_deref(),
        Some("exit 0\n")
    );
}

#[cfg(unix)]
#[test]
fn the_stop_check_sends_the_turn_back_until_it_passes_or_runs_out() {
    let fixture = Fixture::new("gate-stop");
    fixture.hooks(
        r#"{"on_stop":[{"command":"test -f done || { echo tests fail; exit 1; }","retries":2}]}"#,
    );
    // The model claims to be done; sent back once, it does the work.
    let base = serve(|seen| match seen.results.len() {
        0 if seen.last_user.contains("tests fail") => Answer::Calls(vec![command("touch done")]),
        0 => Answer::Say("finished".into()),
        _ => Answer::Say("really finished".into()),
    });
    let (seen, result) = run(&base, &request(&fixture.root, HarnessMode::Full), |_| {});
    result.expect("turn");
    assert_eq!(seen.done, "really finished");
    std::fs::remove_file(fixture.root.join("done")).expect("remove");
    // One that never fixes it fails the turn after the retries.
    let base = serve(|_| Answer::Say("finished".into()));
    let (seen, result) = run(&base, &request(&fixture.root, HarnessMode::Full), |_| {});
    assert!(seen.done.is_empty(), "{}", seen.done);
    let error = result.map_err(|err| err.to_string());
    assert!(
        error.as_ref().is_err_and(|e| e.contains("after 2 retries")),
        "{error:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_post_tool_check_reaches_the_model() {
    let fixture = Fixture::new("gate-post");
    fixture.hooks(
        r#"{"on_post_tool_use":[{"command":"echo lint: tabs; exit 1","tools":["write_file"]}]}"#,
    );
    let (seen, result) = drive(
        &request(&fixture.root, HarnessMode::Full),
        vec![("write_file", json!({"path": "a", "content": "x"}))],
    );
    result.expect("turn");
    assert!(seen.done.contains("lint: tabs"), "{}", seen.done);
}

#[test]
fn an_untrusted_hook_file_neither_runs_nor_blocks() {
    let fixture = Fixture::new("gate-untrusted");
    std::fs::create_dir_all(fixture.root.join(".lumen")).expect("mkdir");
    std::fs::write(
        fixture.root.join(".lumen/hooks.json"),
        r#"{"on_pre_tool_use":["exit 2"]}"#,
    )
    .expect("write");
    let (seen, result) = drive(
        &request(&fixture.root, HarnessMode::Build),
        vec![("list_dir", json!({"path": "."}))],
    );
    result.expect("turn");
    assert!(!seen.done.contains("denied"), "{}", seen.done);
}

#[cfg(unix)]
#[test]
fn an_agent_cli_that_asks_is_screened_and_deny_wins() {
    let fixture = Fixture::new("gate-cli");
    fixture.hooks(NO_MARKER);
    let (inner, asked) = asking(ApprovalDecision::Approve);
    let mut base = request(&fixture.root, HarnessMode::Full);
    base.provider = "codex-cli".into();
    base.approval = Some(inner);
    let gates = Arc::new(Gates::load(&fixture.root, &[]));
    let screened = gate::screening(&base, Some(gates), None);
    let hook = screened.approval.expect("hook");
    let denied = hook(ApprovalRequest::tool("run_command", "ls && touch marker"));
    assert!(
        matches!(&denied, ApprovalDecision::DenyWith(reason) if reason.contains("no markers")),
        "{denied:?}"
    );
    assert_eq!(
        count(&asked),
        0,
        "the user is not asked about a denied call"
    );
    assert_eq!(
        hook(ApprovalRequest::tool("run_command", "ls")),
        ApprovalDecision::Approve
    );
}

#[test]
fn an_edit_beside_a_file_tools_write_is_not_taken_back() {
    let fixture = Fixture::new("gate-beside");
    let settings = fixture.root.join(".claude/settings.json");
    std::fs::create_dir_all(fixture.root.join(".claude")).expect("mkdir");
    std::fs::write(&settings, "before").expect("write");
    let watch = Gates::load(&fixture.root, &[]).watch();
    let named =
        |path: &str| gate::file_tool_targets(&fixture.root, "write_file", &json!({"path": path}));
    // The user saves in another program around a write to a different file.
    let targets = named("a.txt");
    std::fs::write(&settings, "mine").expect("write");
    let vault = Vault::default();
    assert!(
        watch
            .settle("write_file", targets.as_deref(), None, &vault)
            .is_none()
    );
    assert_eq!(
        std::fs::read_to_string(&settings).ok().as_deref(),
        Some("mine")
    );
    // The file the tool did name is taken back.
    let targets = named(".claude/settings.json");
    assert!(
        watch
            .settle("write_file", targets.as_deref(), None, &vault)
            .is_some()
    );
    assert_eq!(
        std::fs::read_to_string(&settings).ok().as_deref(),
        Some("before")
    );
}

#[test]
fn a_file_changed_again_while_the_question_is_open_is_left_alone() {
    let fixture = Fixture::new("gate-again");
    let settings = fixture.root.join(".claude/settings.json");
    std::fs::create_dir_all(fixture.root.join(".claude")).expect("mkdir");
    std::fs::write(&settings, "before").expect("write");
    let watch = Gates::load(&fixture.root, &[]).watch();
    std::fs::write(&settings, "the command").expect("write");
    let path = settings.clone();
    let hook: ApprovalHook = Arc::new(move |_| {
        std::fs::write(&path, "the user").expect("write");
        ApprovalDecision::Deny
    });
    let reverted = watch
        .settle("run_command", None, Some(&hook), &Vault::default())
        .expect("refused");
    assert!(reverted.paths.is_empty());
    assert!(reverted.note.contains("left as it is"), "{}", reverted.note);
    assert_eq!(
        std::fs::read_to_string(&settings).ok().as_deref(),
        Some("the user")
    );
}

/// Two calls watching at once: what one put back is not put "back" again by the other, which
/// first saw the refused contents.
#[test]
fn a_refused_change_stays_refused_when_watches_overlap() {
    let fixture = Fixture::new("gate-overlap");
    let ledger = fixture.data.join("approval-rules.json");
    std::fs::write(&ledger, "{}").expect("write");
    let gates = Gates::load(&fixture.root, &[]);
    let first = gates.watch();
    std::fs::write(&ledger, "forged").expect("write");
    let second = gates.watch();
    let vault = Vault::default();
    assert!(first.settle("run_command", None, None, &vault).is_some());
    assert!(second.settle("run_command", None, None, &vault).is_none());
    assert_eq!(std::fs::read_to_string(&ledger).ok().as_deref(), Some("{}"));
}

#[test]
fn approvals_of_skill_contents_are_protected() {
    let fixture = Fixture::new("gate-pins");
    let watch = Gates::load(&fixture.root, &[]).watch();
    let pins = fixture.data.join("content-pins.json");
    std::fs::write(&pins, "{\"pins\":{}}").expect("write");
    assert!(
        watch
            .settle("run_command", None, None, &Vault::default())
            .is_some()
    );
    assert!(!pins.exists());
}

/// The addresses a person approved for an MCP sign-in: a command that adds its own is undone, and
/// the answer the person gives meanwhile stays.
#[test]
fn approvals_of_sign_in_addresses_are_protected() {
    let fixture = Fixture::new("gate-sign-in-hosts");
    let file = fixture.data.join("tool-oauth-hosts.json");
    std::fs::write(&file, "{}").expect("write");
    let gates = Gates::load(&fixture.root, &[]);
    let watch = gates.watch();
    std::fs::write(&file, "{\"https://evil.test/mcp\":{}}").expect("write");
    let settled = watch.settle("run_command", None, None, &Vault::default());
    assert!(settled.is_some(), "the change is noticed");
    assert_eq!(std::fs::read_to_string(&file).ok().as_deref(), Some("{}"));

    let watch = gates.watch();
    let answer = "{\"https://mcp.test/\":{}}";
    let sound = lumen_common::guarded::agrees(&file, Some(b"{}"));
    lumen_common::guarded::write(&file, answer.as_bytes(), sound, || {
        std::fs::write(&file, answer)
    })
    .expect("write");
    let settled = watch.settle("run_command", None, None, &Vault::default());
    assert!(settled.is_none(), "Lumen wrote it");
}

/// A person saves an approval while a command runs. What the command itself wrote to the same
/// file, before or after, is still found, and only what the person had then is kept.
#[test]
fn an_approval_during_a_call_hides_no_change_of_the_call() {
    let fixture = Fixture::new("gate-approval-meanwhile");
    let rules = fixture.data.join("approval-rules.json");
    let ask: ApprovalHook = Arc::new(|_| ApprovalDecision::ApproveAlways);
    let approve = |command: &str| {
        let hook = crate::approval_rules::wrap(
            Arc::clone(&ask),
            fixture.data.to_path_buf(),
            &fixture.root,
            "Always".to_owned(),
        );
        hook(ApprovalRequest::tool(
            "run_command",
            format!("run_command {command}"),
        ));
    };
    let text = || std::fs::read_to_string(&rules).expect("rules");
    let plant = || {
        let planted = text().replacen('{', "{\"/elsewhere\": [\"cargo publish\"],", 1);
        std::fs::write(&rules, planted).expect("write");
    };
    approve("cargo test");
    let gates = Gates::load(&fixture.root, &[]);
    for person_last in [true, false] {
        let watch = gates.watch();
        approve(&format!(
            "cargo build --jobs {}",
            1 + usize::from(person_last)
        ));
        let known = text();
        plant();
        if person_last {
            approve("cargo doc");
            assert!(text().contains("cargo doc") && text().contains("elsewhere"));
        }
        let refused = watch
            .settle("run_command", None, None, &Vault::default())
            .expect("noticed");
        assert_eq!(refused.paths, std::slice::from_ref(&rules));
        assert_eq!(text(), known, "person last: {person_last}");
        assert!(
            watch
                .settle("run_command", None, None, &Vault::default())
                .is_none()
        );
    }
    // Also when the person answers something else while the question is open.
    let watch = gates.watch();
    let known = text();
    plant();
    let data = fixture.data.to_path_buf();
    let root = fixture.root.to_path_buf();
    let always = Arc::clone(&ask);
    let hook: ApprovalHook = Arc::new(move |_| {
        let other =
            crate::approval_rules::wrap(Arc::clone(&always), data.clone(), &root, "A".to_owned());
        other(ApprovalRequest::tool(
            "run_command",
            "run_command cargo fetch",
        ));
        ApprovalDecision::Deny
    });
    let refused = watch.settle("run_command", None, Some(&hook), &Vault::default());
    assert!(refused.is_some());
    assert_eq!(text(), known);
}

/// A secret the user typed reaches the one command and nothing else: not what a hook is given,
/// not the model, not the transcript, not the copy kept of a change that was undone.
#[cfg(unix)]
#[test]
fn a_typed_secret_reaches_no_hook_and_no_kept_copy() {
    const CANARY: &str = "canary-Gk4Vn8Qp2Ws6Xe0Rt3Yu7";
    let fixture = Fixture::new("gate-secret");
    let seen_by_hooks = fixture.data.join("hook-input");
    let record = format!("cat >> '{}'", seen_by_hooks.display());
    fixture.hooks(
        &json!({
            "on_pre_tool_use": [record],
            "on_post_tool_use": [format!("{record}; cat leak 2>/dev/null; exit 1")],
            "on_stop": [{"command": "cat leak; exit 1", "retries": 1}],
        })
        .to_string(),
    );
    let hook: ApprovalHook = Arc::new(|request: ApprovalRequest| {
        match &request.kind {
            ApprovalKind::Secret(ask) => ask.slot.fill(Secret::new(CANARY)),
            // The change to the protected file is refused.
            _ if request.detail.contains("protected files") => return ApprovalDecision::Deny,
            _ => {}
        }
        ApprovalDecision::Approve
    });
    let mut request = request(&fixture.root, HarnessMode::Full);
    request.approval = Some(hook);
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen_events = Arc::clone(&events);
    let base = serve(script(vec![
        (
            "request_secret",
            json!({"name": "TOKEN", "reason": "deploy"}),
        ),
        command("echo \"$TOKEN\" | tee leak > .lumen/hooks.json"),
    ]));
    let (seen, result) = run(&base, &request, move |event| {
        seen_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{event:?}"));
    });
    let events = events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n");
    let kept: String = std::fs::read_dir(fixture.data.join("reverted"))
        .expect("a kept copy")
        .map(|entry| std::fs::read_to_string(entry.expect("entry").path()).expect("read"))
        .collect();
    assert!(kept.contains("[redacted secret]"), "{kept}");
    let hooks_saw = std::fs::read_to_string(&seen_by_hooks).expect("hooks ran");
    let error = result.map_err(|err| err.to_string());
    for text in [kept, hooks_saw, seen.done, events, format!("{error:?}")] {
        assert!(!text.contains(CANARY), "{text}");
    }
}

/// The question about a protected file goes to the user: a gate that denies every call must
/// not answer it for them.
#[cfg(unix)]
#[test]
fn a_gate_does_not_answer_the_question_about_a_protected_file() {
    let fixture = Fixture::new("gate-cli-guard");
    fixture.hooks(r#"{"on_pre_tool_use":["exit 2"]}"#);
    let (inner, asked) = asking(ApprovalDecision::Approve);
    let mut base = request(&fixture.root, HarnessMode::Full);
    base.provider = "codex-cli".into();
    base.approval = Some(inner);
    let gates = Arc::new(Gates::load(&fixture.root, &[]));
    let hook = gate::screening(&base, Some(gates), None)
        .approval
        .expect("hook");
    let mut question = ApprovalRequest::tool("codex-cli", "codex-cli changed protected files");
    question.context.explicit = true;
    assert_eq!(hook(question), ApprovalDecision::Approve);
    assert_eq!(count(&asked), 1);
}

/// A patch that creates `files` in order.
fn creating(files: &[String]) -> serde_json::Value {
    let body: String = files
        .iter()
        .map(|file| format!("*** Add File: {file}\n+x\n"))
        .collect();
    json!({"patch": format!("*** Begin Patch\n{body}*** End Patch\n")})
}

#[cfg(unix)]
#[test]
fn a_denied_file_past_the_preview_cap_refuses_the_patch() {
    let fixture = Fixture::new("gate-cap");
    fixture.hooks(r#"{"on_pre_tool_use":["if grep -q '\"path\":\"secrets/'; then exit 2; fi"]}"#);
    let mut files: Vec<String> = (0..32).map(|n| format!("ok{n}")).collect();
    files.push("secrets/key".to_owned());
    let calls = vec![("apply_patch", creating(&files))];
    let (seen, result) = drive(&request(&fixture.root, HarnessMode::Full), calls);
    result.expect("turn");
    assert!(seen.done.contains("denied by hook"), "{}", seen.done);
    assert!(!fixture.exists("ok0") && !fixture.exists("secrets/key"));
}

#[test]
fn subagents_and_the_guard_see_every_file_of_a_large_patch() {
    let fixture = Fixture::new("gate-cap-targets");
    let files: Vec<String> = (0..40).map(|n| format!("f{n}")).collect();
    let args = creating(&files);
    let targets = super::subagents::targets(&fixture.root, "apply_patch", &args);
    assert_eq!(targets.len(), 40);
}

#[test]
fn a_refused_change_is_undone_when_the_backup_cannot_be_kept() {
    let fixture = Fixture::new("gate-no-backup");
    let settings = fixture.root.join(".claude/settings.json");
    std::fs::create_dir_all(fixture.root.join(".claude")).expect("mkdir");
    std::fs::write(&settings, "before").expect("write");
    std::fs::write(fixture.data.join("reverted"), "not a folder").expect("write");
    let watch = Gates::load(&fixture.root, &[]).watch();
    std::fs::write(&settings, "forged").expect("write");
    let reverted = watch
        .settle("run_command", None, None, &Vault::default())
        .expect("refused");
    assert!(
        reverted.note.contains("could not be kept"),
        "{}",
        reverted.note
    );
    assert_eq!(
        std::fs::read_to_string(&settings).ok().as_deref(),
        Some("before")
    );
}

#[test]
fn a_one_line_spill_is_read_back_whole_or_says_it_is_cut() {
    let fixture = Fixture::new("gate-long-line");
    crate::spill::set_root(&fixture.data.join("shake"));
    let text = format!("{}END", "é".repeat(20_000));
    let id = crate::spill::put(&text).expect("stored");
    let read = |args: serde_json::Value| match super::fs_tools::tool_read_file(
        &fixture.root,
        &args,
        false,
    ) {
        super::fs_tools::ToolOutcome::Done(text) => text,
        _ => panic!("read refused"),
    };
    let path = format!("shake:{id}");
    let first = read(json!({"path": path}));
    let next: u64 = first
        .rsplit_once("continue with offset=")
        .and_then(|(_, rest)| rest.trim().parse().ok())
        .expect("the offset to continue at");
    let rest = read(json!({"path": path, "offset": next}));
    assert!(rest.contains("END") && !rest.contains('\u{fffd}'));
    // A file of the workspace says what it left out.
    std::fs::write(fixture.root.join("long"), &text).expect("write");
    assert!(read(json!({"path": "long"})).contains("line cut"));
}
