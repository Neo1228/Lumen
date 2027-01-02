//! Who gets a temporary folder, who may remove it, and what a name planted before proves nothing.

use std::fs;

use super::*;
use crate::testutil::{TestDir, rerun_with_env};

const SELF: &str = module_path!();

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read folder")
        .map(|entry| {
            let name = entry.expect("entry").file_name();
            name.to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

/// The variables that name the temporary folder on every system.
fn temp_vars(temp: &Path) -> [(&'static str, &std::ffi::OsStr); 3] {
    ["TMPDIR", "TEMP", "TMP"].map(|name| (name, temp.as_os_str()))
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    let meta = fs::symlink_metadata(path).expect("metadata");
    meta.permissions().mode() & 0o7777
}

#[test]
fn a_folder_that_exists_is_refused() {
    let temp = TestDir::with_prefix("lumen-scratch", "planted");
    let dir = temp.join("lumen-command-home-0123456789ab");
    fs::create_dir(&dir).expect("plant");
    fs::write(dir.join(".profile"), "planted").expect("plant");
    let refused = make(dir.clone()).expect_err("an existing folder");
    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(names(&dir), [".profile"]);
    assert_eq!(names(&temp).len(), 1, "no lock file is left");

    let fresh = make_in(&temp, Folder::CommandHome).expect("another name");
    assert!(names(&fresh.dir).is_empty());
}

#[cfg(unix)]
#[test]
fn a_planted_link_is_refused_and_nothing_is_written_through_it() {
    use std::os::unix::fs::symlink;
    let temp = TestDir::with_prefix("lumen-scratch", "links");
    let victim = temp.join("victim");
    fs::create_dir(&victim).expect("victim");
    fs::write(victim.join("file"), "kept").expect("victim");
    let exists = |refused: io::Error| refused.kind() == io::ErrorKind::AlreadyExists;

    let dir = temp.join("lumen-sandbox-0123456789ab");
    symlink(&victim, &dir).expect("link to a folder");
    assert!(make(dir.clone()).is_err_and(exists));
    assert!(create_folder(&dir).is_err_and(exists));

    let locked = temp.join("lumen-secret-0123456789ab");
    symlink(victim.join("file"), lock_path(&locked)).expect("link to a file");
    assert!(make(locked.clone()).is_err_and(exists));
    assert!(!locked.exists());

    let dangling = temp.join("0.log");
    symlink(victim.join("new"), &dangling).expect("dangling link");
    assert!(create_file(&dangling).is_err_and(exists));

    assert_eq!(names(&victim), ["file"]);
    assert_eq!(fs::read(victim.join("file")).expect("read"), b"kept");
}

#[cfg(unix)]
#[test]
fn folders_and_files_are_private_under_a_wide_umask() {
    // The umask belongs to the whole process.
    if rerun_with_env(
        SELF,
        "folders_and_files_are_private_under_a_wide_umask",
        &[],
    ) {
        return;
    }
    let _held = ProcessFolders::hold();
    let umask = rustix::process::umask(rustix::fs::Mode::empty());
    let made = Folder::ALL.map(|folder| folder.path().expect("folder"));
    let file = made[0].join("file");
    let written = create_file(&file);
    let inner = made[0].join("inner");
    let created = create_folder(&inner);
    rustix::process::umask(umask);
    written.expect("file");
    created.expect("folder");
    for dir in made.iter().chain([&inner]) {
        assert_eq!(mode(dir), 0o700, "{}", dir.display());
    }
    for file in made.iter().map(|dir| lock_path(dir)).chain([file]) {
        assert_eq!(mode(&file), 0o600, "{}", file.display());
    }
}

#[test]
fn the_sweep_keeps_a_held_folder_and_removes_an_abandoned_one() {
    let temp = TestDir::with_prefix("lumen-scratch", "sweep");
    // Nothing in these names says which process made them, or whether it can be seen from here.
    let live = make_in(&temp, Folder::CommandHome).expect("folder");
    let dead = make_in(&temp, Folder::Secret).expect("folder");
    fs::create_dir_all(dead.dir.join("0")).expect("content");
    fs::write(dead.dir.join("0/key"), "secret").expect("content");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&live.dir, dead.dir.join("link")).expect("link");
    fs::write(live.dir.join("file"), "used").expect("content");
    let Kept { dir, lock, .. } = dead;

    sweep_in(&temp);
    assert!(dir.join("0/key").exists(), "its owner holds the lock");
    drop(lock);
    sweep_in(&temp);
    assert!(!dir.exists() && !lock_path(&dir).exists(), "abandoned");
    assert!(live.stands());
    assert_eq!(names(&live.dir), ["file"], "a link is not followed");
}

/// A process that ended between the two steps leaves a lock file without a folder.
#[test]
fn an_abandoned_lock_file_alone_is_removed() {
    let temp = TestDir::with_prefix("lumen-scratch", "lone-lock");
    let lock = lock_path(&temp.join("lumen-sandbox-0123456789ab"));
    drop(create_file(&lock).expect("lock file"));
    sweep_in(&temp);
    assert!(names(&temp).is_empty());
}

#[test]
fn the_sweep_leaves_every_name_it_did_not_make() {
    let temp = TestDir::with_prefix("lumen-scratch", "odd");
    let odd = [
        "lumen-sandbox--5",
        "lumen-sandbox-0",
        "lumen-sandbox-",
        "lumen-secret-2147483647",
        "lumen-secret-99999999999999999999999999",
        "lumen-secret--9999999999999999999999999",
        "lumen-command-home-0123456789AB",
        "lumen-command-output-0123456789ab-1",
        "lumen-other-0123456789ab",
        "other-sandbox-0123456789ab",
    ];
    for name in odd {
        fs::create_dir(temp.join(name)).expect("folder");
        fs::write(lock_path(&temp.join(name)), "").expect("lock file");
    }
    // No lock file: nothing says that its owner ended.
    fs::create_dir(temp.join("lumen-sandbox-aaaaaaaaaaaa")).expect("folder");
    // A folder where the lock file should be.
    fs::create_dir_all(temp.join("lumen-sandbox-bbbbbbbbbbbb")).expect("folder");
    fs::create_dir_all(temp.join("lumen-sandbox-bbbbbbbbbbbb.lock/inner")).expect("folder");
    // macOS accepts only UTF-8 names.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let name = std::ffi::OsStr::from_bytes(b"lumen-sandbox-\xff\xfe.lock");
        fs::write(temp.join(name), "").expect("file");
    }
    let before = names(&temp);
    sweep_in(&temp);
    assert_eq!(names(&temp), before);
    sweep_in(&temp.join("missing"));
}

#[cfg(unix)]
#[test]
fn the_sweep_follows_no_link() {
    use std::os::unix::fs::symlink;
    let temp = TestDir::with_prefix("lumen-scratch", "sweep-links");
    let outside = TestDir::with_prefix("lumen-scratch", "outside");
    fs::write(outside.join("file"), "kept").expect("file");
    // A free lock beside a link instead of a folder.
    let dir = temp.join("lumen-sandbox-0123456789ab");
    symlink(&*outside, &dir).expect("link");
    fs::write(lock_path(&dir), "").expect("lock file");
    // A link instead of a lock file.
    let other = temp.join("lumen-secret-0123456789ab");
    fs::create_dir(&other).expect("folder");
    symlink(outside.join("file"), lock_path(&other)).expect("link");
    let before = names(&temp);
    sweep_in(&temp);
    assert_eq!(names(&temp), before);
    assert_eq!(names(&outside), ["file"]);
}

#[cfg(unix)]
#[test]
fn a_folder_of_another_user_is_not_ours() {
    let root = fs::symlink_metadata("/").expect("metadata");
    assert_eq!(is_own_folder(&root), rustix::process::geteuid().is_root());
    let temp = TestDir::with_prefix("lumen-scratch", "own");
    assert!(is_own_folder(
        &fs::symlink_metadata(&*temp).expect("metadata")
    ));
}

#[test]
fn a_folder_made_during_a_sweep_stays() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let temp = TestDir::with_prefix("lumen-scratch", "race");
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                sweep_in(&temp);
            }
        });
        let made: Vec<_> = (0..200).map(|_| make_in(&temp, Folder::Sandbox)).collect();
        let standing = made
            .iter()
            .filter(|kept| {
                kept.as_ref()
                    .is_ok_and(|kept| kept.stands() && lock_path(&kept.dir).exists())
            })
            .count();
        done.store(true, Ordering::Relaxed);
        assert_eq!(standing, made.len());
    });
}

#[test]
fn a_process_keeps_one_folder_until_it_is_lost() {
    // No other test may use this process's folders meanwhile.
    if rerun_with_env(SELF, "a_process_keeps_one_folder_until_it_is_lost", &[]) {
        return;
    }
    let held = ProcessFolders::hold();
    assert_eq!(Folder::Sandbox.made(), None);
    let first = Folder::Sandbox.path().expect("folder");
    assert_eq!(Folder::Sandbox.path().expect("folder"), first);
    assert_eq!(Folder::Sandbox.made(), Some(first.clone()));

    fs::remove_dir(&first).expect("remove");
    // Another folder under the known name is not taken for ours.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::create_dir(&first).expect("replace");
        // Open to others, as a folder made without care is; Linux gives it the old number.
        fs::set_permissions(&first, fs::Permissions::from_mode(0o755)).expect("replace");
        fs::write(first.join("planted"), "").expect("replace");
    }
    assert_eq!(Folder::Sandbox.made(), None);
    let second = Folder::Sandbox.path().expect("folder");
    assert_ne!(second, first);
    assert!(names(&second).is_empty());

    let inner = ProcessFolders::hold();
    drop(inner);
    assert!(second.exists(), "still held");
    drop(held);
    assert!(!second.exists() && !lock_path(&second).exists());
}

/// The lock works between processes: this one holds a folder while another sweeps, uses its own
/// and ends.
#[test]
fn two_processes_neither_share_nor_remove_folders() {
    const THEIRS: &str = "LUMEN_TEST_THEIRS";
    let temp = TestDir::with_prefix("lumen-scratch", "two");
    if let Some(theirs) = crate::proc::login_env::var_os(THEIRS).map(PathBuf::from) {
        let shared = theirs.parent().expect("parent").to_path_buf();
        let held = ProcessFolders::hold();
        let own = Folder::Sandbox.path().expect("folder");
        assert_eq!(own.parent(), Some(shared.as_path()));
        assert_ne!(own, theirs);
        sweep_in(&shared);
        assert!(own.exists() && theirs.join("file").exists());
        drop(held);
        drop(temp);
        assert!(!own.exists() && theirs.join("file").exists());
        return;
    }
    let ours = make_in(&temp, Folder::Sandbox).expect("folder");
    fs::write(ours.dir.join("file"), "used").expect("content");
    let mut env = temp_vars(&temp).to_vec();
    env.push((THEIRS, ours.dir.as_os_str()));
    assert!(rerun_with_env(
        SELF,
        "two_processes_neither_share_nor_remove_folders",
        &env
    ));
    assert!(ours.stands());
    assert_eq!(names(&temp).len(), 2, "the folder and its lock file");
}

/// `exit` leaves nothing; a process that ends without it leaves a folder the next sweep takes.
#[test]
fn an_ended_process_leaves_nothing_for_good() {
    const HOW: &str = "LUMEN_TEST_END";
    if let Some(how) = crate::proc::login_env::var_os(HOW) {
        let _held = ProcessFolders::hold();
        let dir = Folder::Secret.path().expect("folder");
        fs::write(dir.join("key"), "secret").expect("content");
        if how == "clean" {
            exit(3);
        }
        std::process::exit(3);
    }
    let temp = TestDir::with_prefix("lumen-scratch", "ended");
    let run = |how: &str| {
        let module = SELF.split_once("::").map_or("", |(_, module)| module);
        let status = crate::proc::command(std::env::current_exe().expect("test binary"))
            .args([
                &format!("{module}::an_ended_process_leaves_nothing_for_good"),
                "--exact",
            ])
            .envs(temp_vars(&temp))
            .env(HOW, how)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("run the test binary");
        assert_eq!(status.code(), Some(3));
        names(&temp)
    };
    assert!(run("clean").is_empty());
    assert_eq!(run("killed").len(), 2, "the folder and its lock file");
    sweep_in(&temp);
    assert!(names(&temp).is_empty());
}

#[test]
fn a_wiped_file_is_overwritten_and_a_link_in_its_place_is_not_followed() {
    let temp = TestDir::with_prefix("lumen-scratch", "wipe");
    let file = temp.join("key");
    fs::write(&file, "secret").expect("file");
    let same = temp.join("second-name");
    fs::hard_link(&file, &same).expect("hard link");
    wipe_file(&file, 6);
    assert!(!file.exists());
    assert_eq!(fs::read(&same).expect("read"), [0; 6]);
    #[cfg(unix)]
    {
        fs::write(&same, "kept").expect("file");
        std::os::unix::fs::symlink(&same, &file).expect("link");
        wipe_file(&file, 6);
        assert!(fs::symlink_metadata(&file).is_err());
        assert_eq!(fs::read(&same).expect("read"), b"kept");
    }
}

#[test]
fn a_copy_folder_goes_with_its_owner_and_an_abandoned_one_with_the_next() {
    let data = TestDir::with_prefix("lumen-scratch", "copies");
    let root = data.join(PLUGIN_COPIES);
    let live = CopyFolder::make(&data).expect("folder");
    assert!(live.path().starts_with(&root));
    let mut dead = CopyFolder::make(&data).expect("folder");
    let Some(Kept { dir, lock, .. }) = dead.0.take() else {
        panic!("a folder is held");
    };
    fs::write(dir.join("left"), "x").expect("content");
    // A crash lets go of the lock. Closing the file here would not where another thread is
    // starting a program, which holds a copy of it until it runs.
    let copy = lock.try_clone().expect("copy");
    lock.unlock().expect("unlocked");
    drop(lock);
    let next = CopyFolder::make(&data).expect("folder");
    assert!(!dir.exists(), "abandoned by a crash");
    assert!(live.path().is_dir() && next.path().is_dir());
    drop((copy, live, next));
    assert!(names(&root).is_empty());
}

#[cfg(unix)]
#[test]
fn only_a_regular_file_is_opened_and_a_pipe_is_not_waited_for() {
    let dir = TestDir::with_prefix("lumen-scratch", "regular");
    fs::write(dir.join("file"), "x").expect("file");
    assert!(open_regular(&dir.join("file")).is_ok());
    let pipe = dir.join("pipe");
    let made = crate::proc::command("/usr/bin/mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    assert!(open_regular(&pipe).is_err());
    assert!(open_regular(&dir).is_err());
}
