//! Plugins that judge tool calls in the sandbox of the system, which the other tests leave out.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use serde_json::json;

use super::plugin_tests::{manifest, refusal};
use super::plugin_trust_tests::scripted;
use super::{Cause, take_unanswered};
use crate::plugins::v2::process::SpawnSpec;
use crate::plugins::v2::runtime::TEST_SPEC;
use crate::plugins::v2::sandbox::{Mechanism, SandboxMode, detect};

/// Start plugins as a product build does. `false` where the system confines no files.
fn sandboxed() -> bool {
    let found = detect();
    if !matches!(found.mechanism, Mechanism::SandboxExec | Mechanism::Bwrap) {
        let required = lumen_common::proc::login_env::var_os("LUMEN_REQUIRE_SANDBOX").is_some();
        assert!(!required && !cfg!(target_os = "macos"), "{found:?}");
        eprintln!("skipped, no sandbox for files here: {}", found.summary);
        return false;
    }
    TEST_SPEC.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(|real| SpawnSpec {
            sandbox: SandboxMode::Auto,
            ..real
        }));
    });
    true
}

#[test]
fn a_fresh_plugin_judges_in_the_real_sandbox() {
    for on_error in ["pass", "deny"] {
        let (fixture, _) = scripted(on_error);
        if !sandboxed() {
            return;
        }
        let data = fixture.data.join("plugins-data/judge");
        assert!(!data.exists(), "nothing was written for it yet");
        let reason = refusal(fixture.admit("ls"));
        assert!(reason.contains("run from "), "{reason}");
        let mode = fs::symlink_metadata(&data).map(|meta| meta.permissions().mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o700));
    }
}

#[test]
fn without_its_data_folder_a_plugin_refuses_in_the_real_sandbox() {
    for on_error in ["pass", "deny"] {
        let (fixture, _) = scripted(on_error);
        if !sandboxed() {
            return;
        }
        let elsewhere = fixture.root.join("elsewhere");
        assert!(fs::create_dir_all(&elsewhere).is_ok());
        let data = fixture.data.join("plugins-data");
        assert!(fs::create_dir_all(&data).is_ok());
        assert!(std::os::unix::fs::symlink(&elsewhere, data.join("judge")).is_ok());
        let reason = refusal(fixture.admit("ls"));
        assert!(reason.contains("is not a folder"), "{reason}");
        assert_eq!(take_unanswered().is_empty(), on_error == "deny");
    }
}

/// The launcher starts and finds nothing to run: its exit code is its own.
#[test]
fn a_program_that_is_nowhere_refuses_in_the_real_sandbox() {
    for on_error in ["pass", "deny"] {
        let (fixture, _) = scripted(on_error);
        if !sandboxed() {
            return;
        }
        let mut manifest = manifest(Some(on_error));
        manifest["main"] = json!({"program": "lumen-no-such-judge"});
        fixture.write(&fixture.data.join("plugins/judge"), &manifest);
        let fixture = fixture.trust();
        let reason = refusal(fixture.admit("ls"));
        assert!(reason.contains("did not initialize"), "{reason}");
        let notes = take_unanswered();
        assert_eq!(notes.is_empty(), on_error == "deny");
        assert!(notes.iter().all(|note| note.cause != Cause::BadAnswer));
    }
}
