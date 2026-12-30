//! A new worktree starts with a copy-on-write clone of the main checkout's Cargo build cache, so
//! its first build compiles the workspace's own crates and not every dependency again.
//!
//! Only where the file system shares blocks (APFS, or a Linux reflink); elsewhere nothing is
//! done. Every file of the new worktree is stamped after the clone, so Cargo never takes a cloned
//! artifact for newer than a source it was not built from. The clone is put together beside the
//! worktree and moved in with one rename: a failure or a quit leaves no half cache in it.

use std::fs::{self, File};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use lumen_core::proc::{CaptureLimits, WaitOutcome};

/// The profile `cargo check`, `build` and `test` use.
const PROFILE: &str = "target/debug";
/// Left behind: incremental state is often most of the files and a new checkout cannot use it.
const SKIPPED: [&str; 2] = ["incremental", "examples"];
/// A cache that takes longer than this to clone is given up: the first build would not wait.
const CLONE_TIMEOUT: Duration = Duration::from_secs(120);

/// Clone the build cache of `main` into `worktree` when that is cheap and safe. Blocks while it
/// copies: call it off the UI thread. A failure only leaves the worktree without the cache.
pub(crate) fn share(main: &Path, worktree: &Path) {
    // One shared folder for all checkouts already.
    if lumen_common::proc::login_env::var_os("CARGO_TARGET_DIR").is_none() {
        clone_cache(main, worktree);
    }
}

fn clone_cache(main: &Path, worktree: &Path) -> bool {
    let source = main.join(PROFILE);
    let target = worktree.join("target");
    if !worktree.join("Cargo.toml").is_file()
        || target.symlink_metadata().is_ok()
        || !ignored_by_git(worktree)
        || !can_clone(&source, worktree)
    {
        return false;
    }
    let Some(name) = worktree.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let staging = worktree.with_file_name(format!(".{name}.build-cache"));
    // What a quit in the middle of an earlier clone left.
    let _ = fs::remove_dir_all(&staging);
    // Cargo holds this lock while it builds: a half-written cache is not copied.
    let Ok(lock) = File::options().write(true).open(source.join(".cargo-lock")) else {
        return false;
    };
    if lock.try_lock().is_err() {
        return false;
    }
    let done = fs::create_dir(&staging).is_ok()
        && clone_profile(&source, &staging.join("debug"))
        && stamp(worktree, &target, SystemTime::now()).is_ok()
        && fs::rename(&staging, &target).is_ok();
    if !done {
        let _ = fs::remove_dir_all(&staging);
    }
    done
}

/// `target` must not show up as changes in the new worktree.
fn ignored_by_git(worktree: &Path) -> bool {
    lumen_core::proc::git_command()
        .arg("-C")
        .arg(worktree)
        .args(["check-ignore", "--quiet", "target/"])
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "macos")]
fn can_clone(source: &Path, worktree: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    // `cp -c` silently copies where it cannot clone, so ask first: same volume, and APFS.
    let device = |path: &Path| path.metadata().map(|meta| meta.dev()).ok();
    device(source).is_some_and(|of| Some(of) == device(worktree))
        && lumen_core::proc::command("/bin/df")
            .args(["-T", "apfs"])
            .arg(source)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}

#[cfg(not(target_os = "macos"))]
fn can_clone(source: &Path, _worktree: &Path) -> bool {
    // `--reflink=always` fails by itself where blocks cannot be shared.
    cfg!(target_os = "linux") && source.is_dir()
}

fn clone_profile(source: &Path, destination: &Path) -> bool {
    let Ok(entries) = fs::read_dir(source) else {
        return false;
    };
    let kept: Vec<_> = entries
        .flatten()
        .filter(|entry| !SKIPPED.iter().any(|skipped| entry.file_name() == *skipped))
        .map(|entry| entry.path())
        .collect();
    if kept.is_empty() || fs::create_dir(destination).is_err() {
        return false;
    }
    let flags: &[&str] = if cfg!(target_os = "macos") {
        &["-c", "-R", "-p"]
    } else {
        &["-a", "--reflink=always"]
    };
    let mut copy = lumen_core::proc::command("cp");
    copy.args(flags)
        .args(&kept)
        .arg(destination)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = lumen_core::proc::spawn_group(&mut copy) else {
        return false;
    };
    let captured = lumen_core::proc::capture(
        &mut child,
        CaptureLimits {
            timeout: CLONE_TIMEOUT,
            max_bytes: 4096,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_secs(1),
        },
    );
    matches!(captured.outcome, WaitOutcome::Exited(status) if status.success())
}

/// Give every file of the worktree outside `skip` and `.git` the time `now`.
fn stamp(folder: &Path, skip: &Path, now: SystemTime) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if path == skip || entry.file_name() == ".git" {
            continue;
        }
        if kind.is_dir() {
            stamp(&path, skip, now)?;
        } else if kind.is_file() {
            File::open(&path)?.set_modified(now)?;
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use lumen_common::testutil::TestDir;

    use super::*;

    #[test]
    fn a_new_worktree_gets_the_cache_with_newer_sources_unless_cargo_is_building() {
        let dir = TestDir::new("build-cache");
        let (main, worktree) = (dir.join("main"), dir.join("tree"));
        fs::create_dir_all(main.join(PROFILE)).expect("cache");
        fs::create_dir_all(worktree.join("src")).expect("tree");
        fs::write(main.join(PROFILE).join(".cargo-lock"), "").expect("lock");
        fs::write(main.join(PROFILE).join("lib.rlib"), "built").expect("artifact");
        fs::create_dir(main.join(PROFILE).join("incremental")).expect("incremental");
        fs::write(worktree.join("Cargo.toml"), "").expect("manifest");
        fs::write(worktree.join(".gitignore"), "target/\n").expect("ignore");
        fs::write(worktree.join("src/lib.rs"), "").expect("source");
        let long_ago = SystemTime::now() - Duration::from_secs(3600);
        File::open(worktree.join("src/lib.rs"))
            .and_then(|file| file.set_modified(long_ago))
            .expect("age");
        assert!(
            lumen_core::proc::git_command()
                .arg("-C")
                .arg(&worktree)
                .args(["init", "--quiet"])
                .status()
                .is_ok_and(|status| status.success())
        );

        let building = File::options()
            .write(true)
            .open(main.join(PROFILE).join(".cargo-lock"))
            .expect("lock");
        building.lock().expect("held");
        assert!(!clone_cache(&main, &worktree));
        assert!(!worktree.join("target").exists());
        drop(building);

        // A clone that fails part way leaves neither a cache nor its staging folder.
        let unreadable = main.join(PROFILE).join("unreadable");
        fs::write(&unreadable, "x").expect("file");
        let mode = |bits| fs::set_permissions(&unreadable, fs::Permissions::from_mode(bits));
        mode(0o000).expect("closed");
        assert!(!clone_cache(&main, &worktree));
        assert!(!worktree.join("target").exists() && !dir.join(".tree.build-cache").exists());
        mode(0o600).expect("open");

        // What an interrupted clone left beside the worktree does not stay.
        let staging = dir.join(".tree.build-cache");
        fs::create_dir_all(staging.join("debug")).expect("left");
        fs::write(staging.join("debug/half"), "").expect("half");
        assert!(clone_cache(&main, &worktree));
        assert!(!staging.exists());
        assert!(!worktree.join(PROFILE).join("half").exists());
        let artifact = worktree.join(PROFILE).join("lib.rlib");
        assert_eq!(fs::read_to_string(&artifact).expect("cloned"), "built");
        let time = |path: &Path| {
            fs::metadata(path)
                .and_then(|meta| meta.modified())
                .expect("time")
        };
        assert!(time(&worktree.join("src/lib.rs")) >= time(&artifact));
        assert!(!worktree.join(PROFILE).join("incremental").exists());
        // A cache that is there is left alone.
        assert!(!clone_cache(&main, &worktree));
    }
}
