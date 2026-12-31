//! The watcher on the system's notifications, also for a root the app names differently from the
//! file system: every event still arrives, under the app's name, with entry names as a listing of
//! the folder shows them.
#![allow(clippy::expect_used, reason = "a failed expect is a failed test")]

use super::native::Native;
use super::*;

/// Every batch until `path` is reported.
fn until(watcher: &WatchThread, path: &Path) -> Vec<WatchEvent> {
    let mut seen = Vec::new();
    lumen_common::testutil::wait_for("the change", || {
        seen.extend(watcher.poll());
        seen.iter().any(|event| event.path == path)
    });
    seen
}

#[test]
fn changes_are_notified_from_shown_folders_and_not_from_build_output() {
    let dir = lumen_common::testutil::TestDir::new("watch-native");
    let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
    fs::create_dir(root.join("target")).expect("target");
    let watcher = WatchThread::spawn(root.clone()).expect("thread");
    let marker = root.join("ready");
    lumen_common::testutil::wait_for("the watch", || {
        fs::write(&marker, "x").expect("write");
        !watcher.poll().is_empty()
    });
    fs::write(root.join("target/out"), "x").expect("build output");
    fs::write(root.join("a.txt"), "x").expect("write");
    let seen = until(&watcher, &root.join("a.txt"));
    assert!(
        !seen
            .iter()
            .any(|event| event.path == root.join("target/out"))
    );

    // The root is deleted and made again: changes in the new one still arrive.
    fs::remove_dir_all(&root).expect("remove");
    fs::create_dir(&root).expect("again");
    lumen_common::testutil::wait_for("the new root", || {
        fs::write(root.join("b.txt"), "x").expect("write");
        watcher
            .poll()
            .iter()
            .any(|event| event.path == root.join("b.txt"))
    });
}

/// The per-folder watches inotify needs; run on every system.
/// The new folder may get the old one's inode: the notice alone has to do.
#[test]
fn a_notice_that_the_root_went_away_is_enough_to_watch_again() {
    use notify::event::{EventKind, RemoveKind};
    let dir = lumen_common::testutil::TestDir::new("watch-root-gone");
    let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
    let mut native = Native::start_with(&root, false, 1, |_| {}).expect("watch");
    let removed = |path: &Path| {
        Ok(notify::Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(path.to_path_buf()))
    };
    native.heed_root(&root, &removed(&root.join("src")));
    assert!(!native.root_replaced(&root));
    native.heed_root(&root, &removed(&root));
    assert!(native.root_replaced(&root));
}

#[test]
fn folders_are_watched_one_by_one_without_the_skipped_ones() {
    let dir = lumen_common::testutil::TestDir::new("watch-folders");
    let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
    for folder in [
        "src/deep",
        "node_modules/pkg",
        "target/debug",
        ".git/objects",
    ] {
        fs::create_dir_all(root.join(folder)).expect("folder");
    }
    let mut native = Native::start_with(&root, true, 100, |_| {}).expect("watch");
    let watched = |native: &Native| {
        let folders = native.folders.as_ref().expect("per folder");
        folders
            .iter()
            .map(|folder| folder.strip_prefix(&root).expect("inside").to_path_buf())
            .collect::<Vec<_>>()
    };
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(watched(&native), paths(&["", "src", "src/deep"]));

    // A new folder is watched, and what it already holds is reported.
    fs::create_dir_all(root.join("new/inner")).expect("folder");
    fs::write(root.join("new/inner/a.txt"), "x").expect("file");
    let mut events = vec![WatchEvent {
        path: root.join("new"),
        kind: WatchKind::Created,
    }];
    assert!(native.follow(&mut events));
    assert!(
        events
            .iter()
            .any(|event| event.path == root.join("new/inner/a.txt"))
    );
    assert_eq!(
        watched(&native),
        paths(&["", "new", "new/inner", "src", "src/deep"])
    );

    let mut events = vec![WatchEvent {
        path: root.join("new"),
        kind: WatchKind::Removed,
    }];
    assert!(native.follow(&mut events));
    assert_eq!(watched(&native), paths(&["", "src", "src/deep"]));

    // Past the limit the caller has to poll instead.
    assert!(Native::start_with(&root, true, 2, |_| {}).is_none());
}

#[cfg(unix)]
mod renamed_root {
    use super::*;

    /// Decomposed Hangul, as some programs and drives write it.
    const DECOMPOSED: &str = "\u{1112}\u{1161}\u{11ab}.txt";

    fn seen_under(root: &Path, real: &Path) {
        let watcher = WatchThread::spawn(root.to_path_buf()).expect("thread");
        let marker = real.join("ready");
        lumen_common::testutil::wait_for("the watch", || {
            fs::write(&marker, "x").expect("write");
            !watcher.poll().is_empty()
        });
        fs::write(real.join(DECOMPOSED), "x").expect("write");
        // The name the tree shows: what listing the folder returns.
        let listed = fs::read_dir(real)
            .expect("list")
            .flatten()
            .map(|entry| entry.file_name())
            .find(|name| name != "ready")
            .expect("listed");
        let wanted = root.join(listed);
        let mut seen = Vec::new();
        lumen_common::testutil::wait_for("the event under the app's root", || {
            seen.extend(watcher.poll());
            seen.iter()
                .any(|event: &WatchEvent| event.path.as_os_str() == wanted.as_os_str())
        });
        fs::remove_file(real.join(DECOMPOSED)).expect("remove");
        fs::remove_file(marker).expect("remove");
    }

    #[test]
    fn a_link_another_letter_case_and_the_temporary_folder_report_events() {
        let dir = lumen_common::testutil::TestDir::new("watch-renamed");
        let base = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let real = base.join("Project");
        fs::create_dir(&real).expect("project");
        seen_under(&real, &real);
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        seen_under(&link, &real);
        // The test folder as the system hands it out (`/var/...` is a link on macOS).
        seen_under(&dir.join("Project"), &real);
        // Where the volume ignores letter case.
        let lower = base.join("project");
        if lower.is_dir() {
            seen_under(&lower, &real);
        }
    }
}
