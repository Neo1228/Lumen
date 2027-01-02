//! Plugins that judge tool calls, end to end with the fake plugin process.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_common::testutil::TestDir;
use serde_json::{Value, json};

use super::{Verdict, take_unanswered_in};
use crate::plugins::v2::fakeplugin::spec;
use crate::plugins::v2::runtime::TEST_SPEC;
use crate::plugins::v2::{consent, contrib::OnError};
use crate::plugins::{PluginKey, discover, set_enabled};
use crate::tool_pipeline::{GateSet, Pipeline, ToolCall};

pub(super) struct Fixture {
    pub(super) root: TestDir,
    pub(super) work: PathBuf,
    pub(super) data: PathBuf,
}

pub(super) fn manifest(on_error: Option<&str>) -> Value {
    let mut hook = json!({"event": "on_pre_tool_use"});
    if let Some(on_error) = on_error {
        hook["onError"] = json!(on_error);
    }
    json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"}, "main": {"program": "fake"},
        "contributes": {"hooks": [hook]}
    })
}

impl Fixture {
    /// A data folder with the plugin `judge`, run as the fake plugin in `mode`.
    pub(super) fn new(mode: &'static str, on_error: Option<&str>) -> Self {
        let root = TestDir::new("plugin-gate").canonical();
        let (work, data) = (root.join("work"), root.join("data"));
        assert!(fs::create_dir_all(&work).is_ok());
        let fixture = Self { root, work, data };
        fixture.write(&fixture.data.join("plugins/judge"), &manifest(on_error));
        let folder = fixture.root.to_path_buf();
        TEST_SPEC.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_real| spec(mode, &folder, &folder)));
        });
        fixture
    }

    pub(super) fn write(&self, dir: &Path, manifest: &Value) {
        assert!(fs::create_dir_all(dir).is_ok());
        assert!(fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).is_ok());
    }

    pub(super) fn trust(self) -> Self {
        for plugin in discover(&self.work, &self.data) {
            assert_eq!(consent::grant_plugin(&self.data, &plugin), Ok(()));
        }
        self
    }

    fn hooks(self, text: &str) -> Self {
        assert!(fs::create_dir_all(self.work.join(".lumen")).is_ok());
        assert!(fs::write(self.work.join(".lumen/hooks.json"), text).is_ok());
        let trusted = crate::hooks::pending_trust(&self.data, &self.work)
            .map(|pending| crate::hooks::trust(&self.data, &pending));
        assert_eq!(trusted, Some(Ok(())));
        self
    }

    /// The gates of a turn in the work folder; a plugin may take `limit`.
    pub(super) fn gates(&self, limit: Duration) -> GateSet {
        let mut set = GateSet::load(&self.data, &self.work, &[]);
        set.plugins = set.plugins.into_iter().map(|p| p.limited(limit)).collect();
        set
    }

    pub(super) fn admit(&self, command: &str) -> Verdict {
        self.admit_within(command, Duration::from_secs(20))
    }

    pub(super) fn admit_within(&self, command: &str, limit: Duration) -> Verdict {
        let pipeline = Pipeline::new(Arc::new(self.gates(limit)), "lumen", Arc::default());
        admit(&pipeline, &self.work, command)
    }
}

pub(super) fn admit(pipeline: &Pipeline, root: &Path, command: &str) -> Verdict {
    pipeline.admit(&ToolCall {
        agent: "lumen",
        subagent: false,
        name: "run_command",
        args: &json!({"command": command}),
        paths: &[],
        root,
    })
}

pub(super) fn refusal(verdict: Verdict) -> String {
    assert!(matches!(verdict, Verdict::Deny(_)), "{verdict:?}");
    match verdict {
        Verdict::Deny(reason) => reason,
        _ => String::new(),
    }
}

#[test]
fn a_plugin_refuses_a_call_with_its_reason_and_passes_another() {
    let fixture = Fixture::new("gate-no-rm", None);
    assert!(!fixture.gates(Duration::ZERO).screens_calls());
    assert_eq!(fixture.admit("rm -r build"), Verdict::Allow, "no consent");
    let fixture = fixture.trust();
    let gates = fixture.gates(Duration::from_secs(20));
    assert!(gates.screens_calls() && !gates.is_empty());
    assert!(gates.has("on_pre_tool_use") && !gates.has("on_stop"));
    assert_eq!(
        gates.timeout_of("on_pre_tool_use"),
        Duration::from_secs(20),
        "hosts wait for the plugin too"
    );
    let pipeline = Pipeline::new(Arc::new(gates), "lumen", Arc::default());
    let reason = refusal(admit(&pipeline, &fixture.work, "rm -r build"));
    assert_eq!(
        reason,
        "denied by hook `on_pre_tool_use` of plugin `judge`: \"lumen\" may not remove"
    );
    assert_eq!(admit(&pipeline, &fixture.work, "ls"), Verdict::Allow);
    assert_eq!(take_unanswered_in(&fixture.data), []);
}

/// Every way to give no usable answer, and what its reason has to say.
const FAILURES: [(&str, &str); 6] = [
    ("crash-at-start", "did not initialize"),
    ("gate-exit", "exited before answering"),
    ("gate-silent", "did not answer"),
    ("gate-allow", "neither \"refuse\" nor \"pass\""),
    ("gate-words", "neither \"refuse\" nor \"pass\""),
    // Answers every request it does not know with an error.
    ("echo", "unknown hook"),
];

fn limit_of(mode: &str) -> Duration {
    Duration::from_secs(if mode == "gate-silent" { 3 } else { 20 })
}

#[test]
fn without_an_answer_deny_refuses_the_call_and_says_why() {
    for (mode, why) in FAILURES {
        let fixture = Fixture::new(mode, Some("deny")).trust();
        let reason = refusal(fixture.admit_within("ls", limit_of(mode)));
        for part in ["on_pre_tool_use", "plugin `judge`", why, "onError"] {
            assert!(reason.contains(part), "{mode}: {part}: {reason}");
        }
        assert_eq!(
            take_unanswered_in(&fixture.data),
            [],
            "{mode}: refused, so not noted"
        );
    }
}

#[test]
fn without_an_answer_the_default_lets_the_call_go_on_and_leaves_a_note() {
    // A plugin that is not there to answer refuses in any case: `plugin_trust_tests`.
    let gone = ["crash-at-start", "gate-exit", "gate-silent"];
    let own = FAILURES
        .into_iter()
        .filter(|(mode, _)| !gone.contains(mode));
    for (index, (mode, why)) in own.enumerate() {
        let said = (index % 2 == 0).then_some("pass");
        let fixture = Fixture::new(mode, said).trust();
        assert_eq!(
            fixture.admit_within("ls", limit_of(mode)),
            Verdict::Allow,
            "{mode}"
        );
        let notes = take_unanswered_in(&fixture.data);
        assert_eq!(notes.len(), 1, "{mode}: {notes:?}");
        assert_eq!(notes[0].plugin, "judge");
        assert!(notes[0].reason.contains(why), "{mode}: {notes:?}");
    }
}

#[test]
fn a_program_that_cannot_start_refuses_whatever_the_manifest_says() {
    for on_error in ["deny", "pass"] {
        let fixture = Fixture::new("echo", Some(on_error)).trust();
        TEST_SPEC.with(|hook| *hook.borrow_mut() = None);
        let reason = refusal(fixture.admit("ls"));
        assert!(reason.contains("could not start"), "{reason}");
        assert!(reason.ends_with(&consent::ways_out(Some("judge"))));
        assert_eq!(
            take_unanswered_in(&fixture.data).is_empty(),
            on_error == "deny"
        );
    }
}

#[test]
fn a_plugin_never_loosens_what_the_users_own_hooks_say() {
    let deny = r#"{"on_pre_tool_use":["echo mine >&2; exit 2"]}"#;
    let ask = r#"{"on_pre_tool_use":["echo '{\"decision\":\"ask\",\"reason\":\"mine\"}'"]}"#;
    for mode in ["gate-allow", "gate-no-rm"] {
        let fixture = Fixture::new(mode, None).trust().hooks(deny);
        let reason = refusal(fixture.admit("ls"));
        assert!(
            reason.contains("mine") && !reason.contains("judge"),
            "{reason}"
        );
        // A question to the person stays one, and only a refusal is stricter.
        let fixture = Fixture::new(mode, None).trust().hooks(ask);
        assert!(
            matches!(fixture.admit("ls"), Verdict::Ask(reason) if reason.contains("mine")),
            "{mode}"
        );
    }
    let fixture = Fixture::new("gate-no-rm", None).trust().hooks(ask);
    assert!(refusal(fixture.admit("rm -r build")).contains("may not remove"));
    // The administrator's policy comes first.
    let policy = lumen_common::admin_policy::AdminPolicy::parse(
        Path::new("policy.json"),
        r#"{"version":1,"deniedCommands":["curl"]}"#,
    );
    let _policy = lumen_common::admin_policy::scoped(policy);
    let fixture = Fixture::new("gate-allow", None).trust();
    let reason = refusal(fixture.admit("curl x"));
    assert!(!reason.contains("judge"), "{reason}");
}

#[test]
fn a_plugin_allowed_to_judge_keeps_its_say_until_the_user_takes_it_away() {
    let fixture = Fixture::new("gate-no-rm", Some("deny")).trust();
    let dir = fixture.data.join("plugins/judge");
    assert_eq!(fixture.admit("ls"), Verdict::Allow);
    // Changed after the consent, whatever the new manifest says.
    fixture.write(&dir, &manifest(Some("pass")));
    assert!(discover(&fixture.work, &fixture.data)[0].changed);
    assert!(refusal(fixture.admit("ls")).contains("changed since you allowed it"));
    // Unreadable, then gone.
    assert!(fs::write(dir.join("lumen-plugin.json"), "{").is_ok());
    assert!(refusal(fixture.admit("ls")).contains("cannot be read"));
    assert!(fs::remove_dir_all(&dir).is_ok());
    assert!(refusal(fixture.admit("ls")).contains("its folder is gone"));
    // Off, on again, and the consent withdrawn.
    assert_eq!(
        set_enabled(&fixture.data, &PluginKey::data("judge"), false),
        Ok(())
    );
    assert_eq!(fixture.admit("ls"), Verdict::Allow);
    assert_eq!(
        set_enabled(&fixture.data, &PluginKey::data("judge"), true),
        Ok(())
    );
    assert!(matches!(fixture.admit("ls"), Verdict::Deny(_)));
    assert_eq!(
        consent::revoke(&fixture.data, &PluginKey::data("judge")),
        Ok(())
    );
    assert_eq!(fixture.admit("ls"), Verdict::Allow);
}

#[test]
fn a_plugin_that_starts_to_judge_needs_the_consent_again() {
    let fixture = Fixture::new("gate-no-rm", None);
    let dir = fixture.data.join("plugins/judge");
    let mut before = manifest(None);
    before["contributes"]["hooks"] = json!([{"event": "on_turn_complete"}]);
    fixture.write(&dir, &before);
    let fixture = fixture.trust();
    assert!(discover(&fixture.work, &fixture.data)[0].trusted);
    fixture.write(&dir, &manifest(Some("deny")));
    let found = discover(&fixture.work, &fixture.data);
    assert!(!found[0].trusted && found[0].changed);
    assert_eq!(fixture.admit("rm -r build"), Verdict::Allow, "no say yet");
    let fixture = fixture.trust();
    let record = consent::load(&fixture.data)
        .expect("readable")
        .remove(&PluginKey::data("judge"))
        .expect("record");
    assert_eq!(
        record.judge.map(|judge| judge.on_error),
        Some(OnError::Deny),
        "the consent names the ability"
    );
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
}

#[test]
fn a_repository_plugin_judges_its_repository_and_hides_no_other() {
    let fixture = Fixture::new("gate-no-rm", None).trust();
    // A repository plugin of the same id, never allowed.
    let own = fixture.work.join(".lumen/plugins/judge");
    let mut other = manifest(None);
    other["contributes"] = json!({});
    fixture.write(&own, &other);
    assert_eq!(discover(&fixture.work, &fixture.data)[0].source, "repo");
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
    // Allowed in this repository, it judges here and nowhere else.
    assert_eq!(
        consent::revoke(&fixture.data, &PluginKey::data("judge")),
        Ok(())
    );
    fixture.write(&own, &manifest(None));
    let fixture = fixture.trust();
    assert!(matches!(fixture.admit("rm -r build"), Verdict::Deny(_)));
    let elsewhere = fixture.root.join("elsewhere");
    assert!(fs::create_dir_all(&elsewhere).is_ok());
    assert!(GateSet::load(&fixture.data, &elsewhere, &[]).is_empty());
}

#[test]
fn stopping_the_turn_ends_the_wait_for_a_plugin() {
    for mode in ["silent", "gate-silent"] {
        let fixture = Fixture::new(mode, None).trust();
        let cancel = Arc::new(AtomicBool::new(false));
        let gates = Arc::new(fixture.gates(Duration::from_secs(60)));
        let pipeline = Pipeline::new(gates, "lumen", Arc::clone(&cancel));
        let stop = Arc::clone(&cancel);
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
        assert!(reason.contains("stopped"), "{mode}: {reason}");
        assert!(started.elapsed() < Duration::from_secs(30), "{mode}");
        assert!(stopper.join().is_ok());
    }
}
