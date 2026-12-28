//! The bubblewrap arguments: the system read-only, the writable folders bound back over it and
//! the hidden paths covered last.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Policy, Support};

/// Only system locations: a `bwrap` found through `PATH` could be a file the agent wrote.
const BWRAP: [&str; 4] = [
    "/usr/bin/bwrap",
    "/bin/bwrap",
    "/usr/local/bin/bwrap",
    "/run/current-system/sw/bin/bwrap",
];

/// Where `/etc/resolv.conf` points on the common distributions; `/run` is otherwise hidden.
const RESOLVERS: [&str; 3] = [
    "/run/systemd/resolve",
    "/run/NetworkManager",
    "/run/resolvconf",
];

pub(super) fn probe() -> Support {
    let Some(bwrap) = BWRAP.into_iter().find(|path| Path::new(path).is_file()) else {
        return Support::Unavailable("bubblewrap (bwrap) is not installed");
    };
    let works = Command::new(bwrap)
        .args([
            "--unshare-user",
            "--unshare-pid",
            "--unshare-net",
            "--ro-bind",
            "/",
            "/",
            "--dev",
            "/dev",
            "--proc",
            "/proc",
            "--",
            "/bin/sh",
            "-c",
            ":",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if works {
        Support::Bubblewrap(bwrap)
    } else {
        Support::Unavailable(
            "bubblewrap cannot create namespaces here (Ubuntu 23.10 and later may need an \
             AppArmor profile for bwrap)",
        )
    }
}

/// Arguments for `bwrap` that enforce `policy`, ending with `--`. `is_dir` tells a folder from
/// a file for the paths that exist.
///
/// `/tmp` is private, so that other programs' sockets there (terminal multiplexers, SSH agents,
/// the X server) are out of reach, and `/run` is empty for the same reason. A hidden path that
/// does not exist is not covered. A hidden path reached through a link is covered at its
/// target, which the policy lists too.
#[must_use]
pub fn bwrap_args(policy: &Policy, is_dir: impl Fn(&Path) -> bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--die-with-parent",
        "--new-session",
        "--unshare-user",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
    ]
    .map(OsString::from)
    .to_vec();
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
    let mut writable: Vec<&PathBuf> = policy
        .writable
        .iter()
        .filter(|path| path.as_path() != tmp)
        .chain([&policy.workspace])
        .collect();
    // Parents before children, so a later bind does not cover an earlier one.
    writable.sort();
    writable.dedup();
    for path in writable {
        add("--bind", &[path, path]);
    }
    for dir in &policy.git_dirs {
        if is_dir(dir) {
            // A mount point cannot be renamed: otherwise the command could move the whole
            // folder away and write a new one with its own hooks.
            add("--bind", &[dir, dir]);
            // `modules` holds the submodules' own configuration and hooks, at any depth.
            for name in ["config", "config.worktree", "hooks", "modules"] {
                let kept = dir.join(name);
                add("--ro-bind-try", &[&kept, &kept]);
            }
        } else {
            add("--ro-bind-try", &[dir, dir]);
        }
    }
    for path in &policy.hidden {
        if !path.exists() || super::resolved(path) != *path {
            continue;
        }
        if is_dir(path) {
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
    add("--chdir", &[&policy.workspace]);
    args.push("--".into());
    args
}
