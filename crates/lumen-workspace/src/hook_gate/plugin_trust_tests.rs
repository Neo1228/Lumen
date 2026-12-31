//! What keeps a plugin that judges tool calls from losing its say: its content, its record, its
//! name, its time and every folder it was allowed for.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use super::plugin_tests::{Fixture, admit, manifest, refusal};
use super::{Cause, Verdict, take_left, take_unanswered};
use crate::plugins::v2::consent;
use crate::plugins::v2::contrib::OnError;
use crate::plugins::v2::runtime::TEST_SPEC;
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
fn scripted(on_error: &str) -> (Fixture, PathBuf) {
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

fn copies() -> usize {
    let made = lumen_common::scratch::Folder::Plugin.made();
    made.and_then(|dir| fs::read_dir(dir).ok())
        .map_or(0, Iterator::count)
}

#[test]
fn every_start_runs_the_files_the_user_allowed() {
    let (fixture, program) = scripted("deny");
    let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
    let reason = refusal(admit(&pipeline, &fixture.work, "ls"));
    assert!(reason.contains("run from "), "{reason}");
    let live = fixture.data.to_string_lossy().into_owned();
    assert!(!reason.contains(&live), "runs from a copy: {reason}");
    assert_eq!(copies(), 1);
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
    assert_eq!(copies(), 0, "the copy goes with the turn");
}

#[test]
fn a_rewritten_plugin_that_did_not_start_yet_is_passed_over_in_the_open() {
    let (fixture, program) = scripted("pass");
    let pipeline = pipeline(fixture.gates(Duration::from_secs(20)));
    write_program(&program, PASS_ALL);
    assert_eq!(admit(&pipeline, &fixture.work, "ls"), Verdict::Allow);
    let notes = take_unanswered();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(
        (notes[0].plugin.as_str(), notes[0].cause),
        ("judge", Cause::Changed)
    );
    // No app shows it in this process, so the running one finds it in the data folder, once.
    assert_eq!(admit(&pipeline, &fixture.work, "ls"), Verdict::Allow);
    assert_eq!(take_left(&fixture.data), notes);
    assert_eq!(take_left(&fixture.data), []);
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
        assert!(reason.contains("/plugins untrust all"), "{reason}");
        assert!(
            take_unanswered()
                .iter()
                .all(|note| note.cause == Cause::Record)
        );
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

/// The key of the plugin `judge` that is listed in the work folder.
fn listed(fixture: &Fixture) -> PluginKey {
    let found = discover(&fixture.work, &fixture.data);
    named(&fixture.data, &fixture.work, &found, "judge").expect("a plugin")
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
    let theirs = listed(&fixture);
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
    for (on_error, refused) in [("pass", false), ("deny", true)] {
        let fixture = Fixture::new("gate-silent", Some(on_error)).trust();
        let pipeline = pipeline(fixture.gates(LIMIT));
        let paths: Vec<String> = (0..6).map(|n| format!("f{n}")).collect();
        let args = json!({"patch": "x"});
        let patch = ToolCall {
            agent: "lumen",
            subagent: false,
            name: "apply_patch",
            args: &args,
            paths: &paths,
            root: &fixture.work,
        };
        let started = Instant::now();
        assert_eq!(matches!(pipeline.admit(&patch), Verdict::Deny(_)), refused);
        assert!(started.elapsed() < LIMIT * 2, "{:?}", started.elapsed());
        let again = Instant::now();
        let verdict = admit(&pipeline, &fixture.work, "ls");
        assert!(again.elapsed() < LIMIT / 2, "{:?}", again.elapsed());
        let notes = take_unanswered();
        if refused {
            let reason = refusal(verdict);
            assert!(reason.contains("not asked again in this turn"), "{reason}");
            assert_eq!(notes, []);
        } else {
            assert_eq!(verdict, Verdict::Allow);
            assert!(!notes.is_empty() && notes.iter().all(|note| note.cause == Cause::Late));
        }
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
    let notes = take_unanswered();
    assert!(notes[0].reason.chars().count() <= 1_000, "{notes:?}");
    assert!(!notes[0].reason.contains(char::is_control));
}
