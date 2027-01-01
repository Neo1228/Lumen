use lumen_core::proc::{LauncherCause, LauncherProblem};

use crate::State;

#[test]
fn a_missing_launcher_is_said_with_the_remedy_for_its_cause() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-state", "launcher");
    let mut state = State::headless_with_data_dir(dir.join("data"), crate::HeadlessRun::STORED);
    for (cause, refused, remedy) in [
        (LauncherCause::Changed, true, "Restart Lumen"),
        (LauncherCause::Locked, true, "End that process"),
        (LauncherCause::Folder, true, "Free disk space"),
        (LauncherCause::Folder, false, "this terminal"),
    ] {
        lumen_core::proc::stage_launcher_problem(LauncherProblem {
            cause,
            path: "/home/me/.cache/lumen-launcher".into(),
            why: "the disk is full".to_owned(),
            refused,
        });
        state.tick();
        let status = state.status().to_string();
        assert!(
            status.contains("the disk is full") && status.contains(remedy),
            "{status}"
        );
        assert_eq!(
            status.contains("Restart Lumen"),
            cause == LauncherCause::Changed,
            "{status}"
        );
        if refused && cause != LauncherCause::Changed {
            assert!(
                status.contains("/home/me/.cache/lumen-launcher"),
                "{status}"
            );
        }
        assert_eq!(state.attention.inbox[0].body, status);
    }
}
