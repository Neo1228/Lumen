//! The temporary folders of commands: what another user of the machine, or an earlier command,
//! put there is neither used nor written through.

use super::*;
use lumen_common::testutil::{TestDir, rerun_with_env};
use std::os::unix::fs::{PermissionsExt, symlink};

const SELF: &str = module_path!();
/// More than one call shows, so that the full output is saved.
const LONG: &str = "head -c 20000 /dev/zero | tr '\\0' a";

fn run(root: &Path, command: &str) -> Result<String, String> {
    match tool_run_command(root, &serde_json::json!({ "command": command })) {
        ToolOutcome::Done(text) => Ok(text),
        ToolOutcome::Error(text) | ToolOutcome::Denied(text) => Err(text),
    }
}

fn mode(path: &Path) -> u32 {
    let meta = fs::symlink_metadata(path).expect("metadata");
    meta.permissions().mode() & 0o777
}

/// The names earlier versions used, which anyone who sees the process id can guess.
fn guessed(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lumen-{name}-{}", std::process::id()))
}

#[test]
fn a_planted_home_is_not_the_home_of_a_command() {
    let dir = TestDir::with_prefix("lumen-shell-folders", "home");
    let env = [("TMPDIR", dir.path().as_os_str())];
    if rerun_with_env(SELF, "a_planted_home_is_not_the_home_of_a_command", &env) {
        return;
    }
    let planted = guessed("command-home");
    fs::create_dir(&planted).expect("plant");
    fs::write(planted.join(".profile"), "echo planted").expect("plant");
    let text = run(&dir, "printf %s \"home=$HOME\"; ls -A \"$HOME\"").expect("ran");
    assert!(text.contains("home="), "{text}");
    assert!(!text.contains(&planted.display().to_string()), "{text}");
    assert!(!text.contains(".profile"), "{text}");
    fs::remove_dir_all(&planted).expect("clean up");
}

#[test]
fn saved_output_is_not_written_through_a_planted_link() {
    let dir = TestDir::with_prefix("lumen-shell-folders", "output");
    let env = [("TMPDIR", dir.path().as_os_str())];
    let name = "saved_output_is_not_written_through_a_planted_link";
    if rerun_with_env(SELF, name, &env) {
        return;
    }
    let victim = dir.join("victim");
    fs::write(&victim, "kept").expect("victim");
    let planted = guessed("command-output");
    fs::create_dir(&planted).expect("plant");
    symlink(&victim, planted.join("0.log")).expect("plant");
    let text = run(&dir, LONG).expect("ran");
    assert!(text.contains("[full output: read_file "), "saved elsewhere");
    assert_eq!(fs::read(&victim).expect("read"), b"kept");
    fs::remove_dir_all(&planted).expect("clean up");
}

/// A confined command may write in the output folder; Lumen itself is not confined.
#[test]
fn saved_output_is_not_written_through_a_link_an_earlier_command_left() {
    let dir = TestDir::with_prefix("lumen-shell-folders", "own-output");
    let env = [("TMPDIR", dir.path().as_os_str())];
    let name = "saved_output_is_not_written_through_a_link_an_earlier_command_left";
    if rerun_with_env(SELF, name, &env) {
        return;
    }
    let victim = dir.join("victim");
    fs::write(&victim, "kept").expect("victim");
    let output = Folder::CommandOutput.path().expect("folder");
    symlink(&victim, output.join("0.log")).expect("plant");
    let text = run(&dir, LONG).expect("ran");
    assert!(!text.contains("[full output: read_file "), "not saved");
    assert_eq!(fs::read(&victim).expect("read"), b"kept");

    let text = run(&dir, LONG).expect("ran");
    let saved = text
        .split("[full output: read_file ")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("the next one is saved");
    assert_eq!(mode(Path::new(saved)), 0o600);
    assert_eq!(saved_output(saved).as_deref().map(mode), Some(0o600));
}

#[test]
fn a_command_without_a_private_folder_does_not_run() {
    const ROOT: &str = "LUMEN_TEST_ROOT";
    if let Some(root) = lumen_common::proc::login_env::var_os(ROOT).map(PathBuf::from) {
        for level in [Level::Off, Level::Workspace] {
            let _level = lumen_common::sandbox::scoped_level(level);
            let refused = run(&root, "touch ran").expect_err("no folder can be made");
            assert!(refused.contains("the command did not run"), "{refused}");
            assert!(!root.join("ran").exists());
        }
        return;
    }
    let dir = TestDir::with_prefix("lumen-shell-folders", "none");
    fs::write(dir.join("file"), "").expect("file");
    // This temporary folder can never exist: it would lie in a file.
    let temp = dir.join("file/temp");
    let env = [("TMPDIR", temp.as_os_str()), (ROOT, dir.path().as_os_str())];
    let name = "a_command_without_a_private_folder_does_not_run";
    assert!(rerun_with_env(SELF, name, &env));
}

/// With the sandbox on, the folders are made before the command starts.
#[test]
fn the_folders_of_a_confined_command_are_private() {
    use lumen_common::sandbox::{Support, scoped_level, support};
    if matches!(support(), Support::Unavailable(_)) {
        return;
    }
    let dir = TestDir::with_prefix("lumen-shell-folders", "confined");
    let _level = scoped_level(Level::Workspace);
    let shown = "ls -ld \"$HOME\" \"$TMPDIR\" | cut -c1-10";
    let text = run(&dir, shown).expect("ran");
    assert_eq!(text.matches("drwx------").count(), 2, "{text}");
    let output = Folder::CommandOutput.made().expect("made for the command");
    assert_eq!(mode(&output), 0o700);
}
