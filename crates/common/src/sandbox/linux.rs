//! The bubblewrap arguments: the system read-only, the writable folders bound back over it, what
//! stays closed in them, and the hidden paths covered last.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::holds::{Hold, StandIn, Wanted};
use super::policy::{GIT_TRUSTED, GIT_UNFINISHED, RUN_LATER};
use super::{Confined, Missing, Policy, Support};

/// Only system locations: a `bwrap` found through `PATH` could be a file the agent wrote.
const BWRAP: [&str; 4] = [
    "/usr/bin/bwrap",
    "/bin/bwrap",
    "/usr/local/bin/bwrap",
    "/run/current-system/sw/bin/bwrap",
];

/// The installed `bwrap`.
#[must_use]
pub fn bwrap() -> Option<&'static str> {
    BWRAP.into_iter().find(|path| {
        crate::paths::canonicalize(path).is_ok_and(|real| {
            real.is_file() && belongs_to_the_system(&real) && {
                real.parent().is_some_and(belongs_to_the_system)
            }
        })
    })
}

/// Whether no program of this user can put something else at `path`: `bwrap` runs outside the
/// sandbox, and `/usr/local/bin` belongs to the user on some computers.
#[cfg(unix)]
fn belongs_to_the_system(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let us = rustix::process::geteuid().as_raw();
    std::fs::metadata(path)
        .is_ok_and(|meta| (us == 0 || meta.uid() != us) && meta.mode() & 0o022 == 0)
}

#[cfg(not(unix))]
fn belongs_to_the_system(_path: &Path) -> bool {
    false
}

/// `1` while the AppArmor restriction is in force.
const APPARMOR_RESTRICTION: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";

/// Why a probe that printed `stderr` failed, `restriction` being the content of
/// [`APPARMOR_RESTRICTION`]. The restriction shows as a refused uid map or, with a new network
/// namespace, as `loopback: Failed RTM_NEWADDR: Operation not permitted`.
fn why_not(stderr: &str, restriction: Option<&str>) -> Missing {
    let refused =
        stderr.contains("Permission denied") || stderr.contains("Operation not permitted");
    if refused && restriction.is_some_and(|value| value.trim() == "1") {
        Missing::AppArmor
    } else {
        Missing::NoNamespaces
    }
}

/// Where `/etc/resolv.conf` points on the common distributions; `/run` is otherwise hidden.
const RESOLVERS: [&str; 3] = [
    "/run/systemd/resolve",
    "/run/NetworkManager",
    "/run/resolvconf",
];

/// The namespaces every command gets; `--new-session` leaves it no terminal to type into.
const NAMESPACES: [&str; 6] = [
    "--die-with-parent",
    "--new-session",
    "--unshare-user",
    "--unshare-pid",
    "--unshare-ipc",
    "--unshare-uts",
];

/// Starts a command with what every command gets, the system call filter included: what the
/// interface says must be what worked here.
pub(super) fn probe() -> Support {
    let Some(bwrap) = bwrap() else {
        return Support::Unavailable(Missing::NoBubblewrap);
    };
    #[cfg(target_os = "linux")]
    if !super::seccomp::known() {
        return Support::Unavailable(Missing::NoMechanism);
    }
    let mut args: Vec<OsString> = NAMESPACES.map(OsString::from).to_vec();
    args.extend(
        [
            "--unshare-net",
            "--ro-bind",
            "/",
            "/",
            "--dev",
            "/dev",
            "--proc",
            "/proc",
            "--tmpfs",
            "/run",
            "--",
            "/bin/sh",
            "-c",
            ":",
        ]
        .map(OsString::from),
    );
    let started = helper(bwrap, args).and_then(|helper| {
        crate::proc::command(helper.program)
            .args(helper.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()
            .map_err(|err| err.to_string())
    });
    match started {
        Ok(out) if out.status.success() => Support::Bubblewrap(bwrap),
        Ok(out) => Support::Unavailable(why_not(
            &String::from_utf8_lossy(&out.stderr),
            std::fs::read_to_string(APPARMOR_RESTRICTION)
                .ok()
                .as_deref(),
        )),
        Err(_) => Support::Unavailable(Missing::NoNamespaces),
    }
}

/// `bwrap args` with the system call filter. The standard library cannot hand a program an open
/// file under a number of its own, so the system's shell opens it and becomes `bwrap`; if it
/// cannot open it, nothing runs.
#[cfg(target_os = "linux")]
pub(super) fn helper(bwrap: &str, args: Vec<OsString>) -> Result<Confined, String> {
    let filter = super::seccomp::file()?;
    let mut all: Vec<OsString> = vec![
        "-c".into(),
        r#"exec "$@" 9<"$0""#.into(),
        filter.into(),
        bwrap.into(),
        "--seccomp".into(),
        "9".into(),
    ];
    all.extend(args);
    Ok(Confined {
        program: PathBuf::from("/bin/sh"),
        args: all,
        hold: Hold::default(),
    })
}

#[cfg(not(target_os = "linux"))]
pub(super) fn helper(bwrap: &str, args: Vec<OsString>) -> Result<Confined, String> {
    Ok(Confined {
        program: PathBuf::from(bwrap),
        args,
        hold: Hold::default(),
    })
}

/// Whether `dir` is a repository, as opposed to a file, a link, nothing or an empty folder that
/// a command could turn into one.
fn is_repository(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir())
        && std::fs::symlink_metadata(dir.join("HEAD")).is_ok()
}

/// What must be there and read-only while a command runs, in folders it can otherwise write.
pub(super) fn kept_closed(policy: &Policy) -> Vec<Wanted> {
    let mut wanted = Vec::new();
    if policy.read_only {
        return wanted;
    }
    let mut want = |path: PathBuf, stand_in| wanted.push(Wanted { path, stand_in });
    for dir in &policy.git_dirs {
        if is_repository(dir) {
            for name in GIT_TRUSTED {
                want(dir.join(name), git_stand_in(name));
            }
            for name in GIT_UNFINISHED {
                let path = dir.join(name);
                if std::fs::symlink_metadata(&path).is_ok() {
                    want(path, StandIn::Folder);
                }
            }
        } else {
            want(dir.clone(), StandIn::Folder);
        }
    }
    if let Some(own) = &policy.git_worktree {
        for name in ["commondir", "config.worktree", "gitdir"] {
            want(own.join(name), git_stand_in(name));
        }
        for name in GIT_UNFINISHED {
            let path = own.join(name);
            if std::fs::symlink_metadata(&path).is_ok() {
                want(path, StandIn::Folder);
            }
        }
    }
    for named in &policy.git_named {
        // Where the folder around it is missing too, the first missing one is closed.
        let missing = named
            .path
            .ancestors()
            .take_while(|path| std::fs::symlink_metadata(path).is_err())
            .last();
        match missing {
            Some(path) if path != named.path => want(path.to_path_buf(), StandIn::Folder),
            _ if named.folder => want(named.path.clone(), StandIn::Folder),
            _ => want(named.path.clone(), StandIn::File("")),
        }
    }
    for root in policy.open() {
        // `/tmp` is a folder of Lumen's in there, and no program opens a git directory.
        if root.as_path() != Path::new("/tmp") && !policy.git_dirs.contains(root) {
            for name in RUN_LATER {
                want(root.join(name), StandIn::Folder);
            }
        }
    }
    // Two rules may name the same entry. The first stays: a git directory is named before all.
    let mut seen = std::collections::BTreeSet::new();
    wanted.retain(|entry| seen.insert(entry.path.clone()));
    wanted
}

/// What means nothing to git in the place of an entry of [`GIT_TRUSTED`].
fn git_stand_in(name: &str) -> StandIn {
    match name {
        // Git refuses an empty one; this says what its absence says.
        "commondir" => StandIn::File(".\n"),
        "hooks" | "modules" | "worktrees" => StandIn::Folder,
        _ => StandIn::File(""),
    }
}

/// Arguments for `bwrap` that enforce `policy`, ending with `--`. `closed` are the paths of
/// `kept_closed`, which are there.
///
/// `/tmp` is private, so that other programs' files there are out of reach, and `/run` is empty
/// for the same reason. A hidden path that does not exist is not covered. A hidden path reached
/// through a link is covered at its target, which the policy lists too.
#[must_use]
pub fn bwrap_args(policy: &Policy, closed: &[PathBuf]) -> Vec<OsString> {
    let mut args: Vec<OsString> = NAMESPACES.map(OsString::from).to_vec();
    if !policy.network {
        args.push("--unshare-net".into());
    }
    let mut add = |flag: &str, paths: &[&Path]| {
        args.push(flag.into());
        args.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    };
    let root = Path::new("/");
    add("--ro-bind", &[root, root]);
    add("--dev", &[Path::new("/dev")]);
    add("--proc", &[Path::new("/proc")]);
    add("--tmpfs", &[Path::new("/run")]);
    if policy.network {
        for resolver in RESOLVERS.map(Path::new) {
            add("--ro-bind-try", &[resolver, resolver]);
        }
    }
    let tmp = Path::new("/tmp");
    // Kept between commands, unlike a fresh tmpfs.
    add("--bind", &[&policy.tmpdir, tmp]);
    let mut folders: Vec<(&PathBuf, &str)> = policy
        .open()
        .filter(|path| path.as_path() != tmp)
        .map(|path| (path, "--bind"))
        .collect();
    if policy.read_only {
        // Said for itself: it may lie in a folder mounted above.
        let git_dirs = policy.git_dirs.iter().filter(|dir| dir.is_dir());
        let read = std::iter::once(&policy.workspace).chain(git_dirs);
        folders.extend(read.map(|path| (path, "--ro-bind")));
    }
    // Parents before children, so a later bind does not cover an earlier one.
    folders.sort();
    folders.dedup();
    for (path, flag) in folders {
        add(flag, &[path, path]);
    }
    // A mount point cannot be renamed: otherwise the command could move the whole folder away
    // and write a new one with its own hooks. `worktrees` is closed but for the workspace's own.
    let repositories = policy.git_dirs.iter().filter(|dir| is_repository(dir));
    let repositories = repositories
        .chain(&policy.git_worktree)
        .filter(|_| !policy.read_only);
    // So are the folders above what the git configuration names.
    let above: Vec<PathBuf> = policy
        .git_named
        .iter()
        .flat_map(|named| {
            let inside = |path: &&Path| *path != named.root && path.is_dir();
            let folders = named.path.ancestors().skip(1);
            folders
                .take_while(|path| *path != named.root)
                .filter(inside)
                .map(Path::to_path_buf)
        })
        .filter(|path| !closed.contains(path))
        .collect();
    let mut git: Vec<(&PathBuf, &str)> = repositories
        .filter(|dir| !closed.contains(dir))
        .map(|dir| (dir, "--bind"))
        .chain(above.iter().map(|path| (path, "--bind")))
        .chain(closed.iter().map(|path| (path, "--ro-bind")))
        .collect();
    git.sort();
    git.dedup();
    for (path, flag) in git {
        add(flag, &[path, path]);
    }
    for path in &policy.locked {
        add("--ro-bind-try", &[path, path]);
    }
    let hidden: Vec<&PathBuf> = policy
        .hidden
        .iter()
        .filter(|path| path.exists() && super::resolved(path) == **path)
        .collect();
    for path in &hidden {
        // Gone with the folder around it, in which nothing can be mounted any more.
        let covered = hidden
            .iter()
            .any(|outer| *outer != *path && path.starts_with(outer) && outer.is_dir());
        if covered && !policy.revealed.iter().any(|own| path.starts_with(own)) {
            continue;
        }
        if path.is_dir() {
            add("--tmpfs", &[path]);
            // Bound before the remount: bwrap cannot make a mount point in a read-only tmpfs.
            for own in policy.revealed.iter().filter(|own| own.starts_with(path)) {
                add("--ro-bind", &[own, own]);
            }
            add("--remount-ro", &[path]);
        } else {
            add("--ro-bind", &[Path::new("/dev/null"), path]);
        }
    }
    add("--chdir", &[&policy.cwd]);
    args.push("--".into());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apparmor_fix_is_named_only_when_the_restriction_refused_bwrap() {
        for stderr in [
            "bwrap: setting up uid map: Permission denied\n",
            "bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted\n",
        ] {
            assert_eq!(why_not(stderr, Some("1\n")), Missing::AppArmor);
            // Without the restriction the same error has another cause.
            assert_eq!(why_not(stderr, Some("0\n")), Missing::NoNamespaces);
            assert_eq!(why_not(stderr, None), Missing::NoNamespaces);
        }
        let other = "bwrap: Can't mount proc on /newroot/proc: Invalid argument\n";
        assert_eq!(why_not(other, Some("1")), Missing::NoNamespaces);
    }
}
