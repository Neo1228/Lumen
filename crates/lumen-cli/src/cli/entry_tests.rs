//! What each way into Lumen makes of a store an earlier release wrote. That no way in is missed
//! is for the compiler: a headless state does not open without a [`HeadlessRun`].

use std::path::Path;

use lumen_common::testutil::TestDir;
use lumen_state::{ApprovalMode, HeadlessRun, Permission, State};

use super::run_permission::RunPermission;

/// A store of the earlier release, with the pair given and a newer value when one is.
fn store(data: &Path, mode: &str, approval: &str, newer: Option<&str>) {
    let text = include_str!("../../../lumen-state/src/tests/golden/store_v4_two_settings.json");
    let mut store: serde_json::Value = serde_json::from_str(text).expect("json");
    store["mode"] = mode.into();
    store["approval"] = approval.into();
    if let Some(newer) = newer {
        store["permission"] = newer.into();
    }
    std::fs::create_dir_all(data).expect("data folder");
    std::fs::write(data.join("sessions.json"), store.to_string()).expect("store");
}

#[test]
fn no_start_without_a_person_runs_more_than_the_stored_pair_or_asks() {
    for mode in ["plan", "build", "accept-edits", "full"] {
        for approval in ["auto", "ask", "deny"] {
            for newer in [None, Some("full"), Some("plan")] {
                let dir = TestDir::with_prefix("lumen-cli", "entry");
                let data = dir.join("data");
                store(&data, mode, approval, newer);
                let what = format!("{mode} + {approval} + {newer:?}");
                let stored = Permission::from_store(newer.unwrap_or_default(), mode, approval);
                let open = |run| State::headless_with_data_dir(data.clone(), run);
                let plain = open(HeadlessRun::STORED);
                assert_eq!(plain.permission(), stored, "{what}: the state");

                // `lumen ask` and `worktree create --prompt`.
                let rights = |stored| RunPermission::Stored.unattended(stored);
                let ask = open(HeadlessRun::Agents(&rights));
                assert!(ask.permission() <= stored, "{what}: ask");
                assert!(ask.permission() <= Permission::Ask, "{what}: ask");

                // `lumen serve`, with and without the older flag.
                for flag in [RunPermission::Stored, RunPermission::Old(ApprovalMode::Ask)] {
                    let serve = flag.apply(stored);
                    assert!(serve <= Permission::Ask, "{what}: serve {flag:?}");
                }
                assert!(
                    RunPermission::Stored.apply(stored) <= stored,
                    "{what}: serve"
                );
                let denied = RunPermission::Old(ApprovalMode::Deny).apply(stored);
                assert_eq!(
                    denied.approval(),
                    ApprovalMode::Deny,
                    "{what}: an explicit deny"
                );
            }
        }
    }
    for named in Permission::ALL {
        assert_eq!(RunPermission::Named(named).apply(Permission::Plan), named);
    }
}

/// What the help says is what the code does.
#[test]
fn the_help_names_the_true_default() {
    for command in ["ask", "serve"] {
        let (command, _) = super::spec::find(&[command.to_owned()]).expect("a command");
        let flag = command
            .flags
            .iter()
            .find(|flag| flag.long == "--permission")
            .expect("the flag");
        assert!(
            flag.help
                .contains("default: ask, or the stored permission when that is stricter"),
            "{}",
            flag.help
        );
    }
    for stored in Permission::ALL {
        assert_eq!(
            RunPermission::Stored.apply(stored),
            stored.min(Permission::Ask)
        );
    }
}
