//! A repository's hooks see the user's environment but none of Lumen's secrets.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Duration;

use super::{
    APP_SECRET_VARS, INJECTED_SECRET_VARS, command, git_command, login_env, run_posix_bounded,
};
use crate::testutil::{TestDir, git, rerun_with_env};

const PROBE: &str = "LUMEN_GIT_ENV_PROBE";

/// The environment the `pre-commit` hook of `repo` recorded during `commit`; empty when the
/// hook did not run.
fn hook_environment(repo: &Path, commit: impl FnOnce()) -> String {
    let seen = repo.join(".git/seen");
    let _ = std::fs::remove_file(&seen);
    commit();
    std::fs::read_to_string(seen).unwrap_or_default()
}

fn assert_clean(env: &str) {
    assert!(env.contains("MY_PROJECT_VAR=kept"), "no hook ran: {env}");
    for secret in INJECTED_SECRET_VARS.into_iter().chain(APP_SECRET_VARS) {
        assert!(!env.contains(secret), "{secret} reached the hook");
    }
}

/// Started from a git hook, or with `GIT_DIR` set, Lumen must act on the folder it names.
#[test]
fn ambient_location_variables_do_not_move_git_to_another_repository() {
    let dir = TestDir::with_prefix("lumen-git-env", "location");
    let (here, other) = (dir.join("here"), dir.join("other"));
    for repo in [&here, &other] {
        std::fs::create_dir_all(repo).expect("folder");
        git(repo, &["init", "-q"]);
    }
    let (ambient, index) = (other.join(".git"), other.join(".git/index"));
    if rerun_with_env(
        module_path!(),
        "ambient_location_variables_do_not_move_git_to_another_repository",
        &[
            ("LUMEN_TEST_HERE", here.as_os_str()),
            ("GIT_DIR", ambient.as_os_str()),
            ("GIT_WORK_TREE", other.as_os_str()),
            ("GIT_INDEX_FILE", index.as_os_str()),
        ],
    ) {
        return;
    }
    let here = std::path::PathBuf::from(login_env::var_os("LUMEN_TEST_HERE").expect("folder"));
    let out = git_command()
        .arg("-C")
        .arg(&here)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .expect("git");
    let script = "git rev-parse --show-toplevel";
    let (_, shell, _) = run_posix_bounded(&here, script, Duration::from_secs(60)).expect("shell");
    for top in [String::from_utf8_lossy(&out.stdout).into_owned(), shell] {
        assert_eq!(
            crate::paths::canonicalize(top.trim()).expect("top"),
            crate::paths::canonicalize(&here).expect("here"),
        );
    }
}

/// Runs itself again in a process holding planted secrets, standing in for Lumen.
#[test]
fn a_git_hook_sees_no_lumen_secret() {
    if login_env::var_os(PROBE).is_none() {
        let module = module_path!();
        let module = module.split_once("::").map_or("", |(_, module)| module);
        let mut outer = command(std::env::current_exe().expect("test binary"));
        outer
            .args([
                &format!("{module}::a_git_hook_sees_no_lumen_secret"),
                "--exact",
            ])
            .env(PROBE, "1")
            .env("MY_PROJECT_VAR", "kept")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        for secret in INJECTED_SECRET_VARS.into_iter().chain(APP_SECRET_VARS) {
            outer.env(secret, "planted");
        }
        let out = outer.output().expect("run the test binary");
        let report = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && report.contains("1 passed"),
            "{report}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let repo = TestDir::with_prefix("lumen-git-env", "hook");
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@host.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    let hook = repo.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(repo.join(".git/hooks")).expect("hooks folder");
    std::fs::write(&hook, "#!/bin/sh\nenv > .git/seen\n").expect("hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    assert_clean(&hook_environment(&repo, || {
        let status = git_command()
            .current_dir(&*repo)
            .args(["commit", "-q", "--allow-empty", "-m", "direct"])
            .status()
            .expect("git");
        assert!(status.success());
    }));
    // The source-control panel commits through a shell script.
    assert_clean(&hook_environment(&repo, || {
        let script = "git commit -q --allow-empty -m shell";
        let (code, _, stderr) =
            run_posix_bounded(&repo, script, Duration::from_secs(60)).expect("shell");
        assert_eq!(code, Some(0), "{stderr}");
    }));
}

/// A temporary folder may lie inside a checkout, and a run started in it then made branches there.
#[test]
fn a_test_build_finds_no_repository_around_the_scratch_folder() {
    let dir = TestDir::with_prefix("lumen-git-env", "ceiling");
    let scratch = dir.join("tmp");
    std::fs::create_dir_all(scratch.join("work")).expect("folder");
    git(&dir, &["init", "-q"]);
    if rerun_with_env(
        module_path!(),
        "a_test_build_finds_no_repository_around_the_scratch_folder",
        &[
            ("TMPDIR", scratch.as_os_str()),
            ("LUMEN_TEST_HERE", scratch.as_os_str()),
        ],
    ) {
        return;
    }
    let work = std::path::PathBuf::from(login_env::var_os("LUMEN_TEST_HERE").expect("folder"))
        .join("work");
    let script = "git rev-parse --show-toplevel";
    let out = git_command()
        .current_dir(&work)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .expect("git");
    assert!(!out.status.success(), "{out:?}");
    let (code, _, _) = run_posix_bounded(&work, script, Duration::from_secs(60)).expect("shell");
    assert_ne!(code, Some(0));
}
