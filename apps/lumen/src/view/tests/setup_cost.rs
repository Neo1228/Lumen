//! What drawing one scene costs the machine, held to fixed numbers. The scene sweeps draw the
//! whole catalogue several times over, and starting git for the folder of the test binary and
//! writing a store that nothing reads was most of what they did besides drawing.

use super::*;
use lumen_common::fs_atomic::files_written_for_tests;
use lumen_common::proc::login_env::commands_made_for_tests;
use lumen_common::testutil::{rerun_with_env, short_temp_dir};

/// macOS asks `df` once whether the folder a state watches is on a network drive.
const WATCH_PROBE: u64 = if cfg!(target_os = "macos") { 1 } else { 0 };

#[test]
fn a_drawn_scene_runs_no_git_and_writes_a_few_files() {
    // In a process of its own, where the counts are those of this test alone.
    if rerun_with_env(
        module_path!(),
        "a_drawn_scene_runs_no_git_and_writes_a_few_files",
        &[],
    ) {
        return;
    }
    let root = short_temp_dir();
    let draw = || {
        drop(rule_support::render(&root, "home", rule_support::SIZE));
        robustness::dimensions_sweep(&["home"]);
    };
    // The first scene on a machine makes the folder that all scenes share.
    draw();
    let before = (commands_made_for_tests(), files_written_for_tests());
    draw();
    let commands = commands_made_for_tests() - before.0;
    let files = files_written_for_tests() - before.1;
    println!("{commands} commands, {files} files");
    // One watch for each of the two states, and nothing else.
    assert_eq!(
        commands.saturating_sub(2 * WATCH_PROBE),
        0,
        "{commands} commands"
    );
    // Agent tools and the window list as each state comes and goes, and the setup guide of the
    // desktop one: none of the store, the phone snapshot or the draft.
    assert!(files <= 7, "{files} files");
}
