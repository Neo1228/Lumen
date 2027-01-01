//! The bubblewrap arguments: the system read-only, the writable folders bound back over it and
//! the hidden paths covered last.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::{Policy, Support};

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
    BWRAP.into_iter().find(|path| Path::new(path).is_file())
}

/// Why the sandbox probe refuses where Ubuntu 23.10 and later keep unprivileged programs
/// without an AppArmor profile from using user namespaces. The fix loads the profile AppArmor
/// provides for `bwrap`, which leaves the restriction in force for everything else, unlike
/// turning the sysctl off.
pub const APPARMOR_BLOCKS_BWRAP: &str = "AppArmor blocks bubblewrap here; allow it with: \
    sudo apt install apparmor-profiles && sudo install -m 644 \
    /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/ && \
    sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict";

/// Any other failure to start a sandbox.
const NO_NAMESPACES: &str = "bubblewrap cannot create namespaces here";

/// `1` while the AppArmor restriction is in force.
const APPARMOR_RESTRICTION: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";

/// Why a probe that printed `stderr` failed, `restriction` being the content of
/// [`APPARMOR_RESTRICTION`]. The restriction shows as a refused uid map or, with a new network
/// namespace, as `loopback: Failed RTM_NEWADDR: Operation not permitted`.
fn why_not(stderr: &str, restriction: Option<&str>) -> &'static str {
    let refused =
        stderr.contains("Permission denied") || stderr.contains("Operation not permitted");
    if refused && restriction.is_some_and(|value| value.trim() == "1") {
        APPARMOR_BLOCKS_BWRAP
    } else {
        NO_NAMESPACES
    }
}

/// Where `/etc/resolv.conf` points on the common distributions; `/run` is otherwise hidden.
const RESOLVERS: [&str; 3] = [
    "/run/systemd/resolve",
    "/run/NetworkManager",
    "/run/resolvconf",
];

pub(super) fn probe() -> Support {
    let Some(bwrap) = bwrap() else {
        return Support::Unavailable("bubblewrap (bwrap) is not installed");
    };
    let probe = crate::proc::command(bwrap)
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
        .output();
    match probe {
        Ok(out) if out.status.success() => Support::Bubblewrap(bwrap),
        Ok(out) => Support::Unavailable(why_not(
            &String::from_utf8_lossy(&out.stderr),
            std::fs::read_to_string(APPARMOR_RESTRICTION)
                .ok()
                .as_deref(),
        )),
        Err(_) => Support::Unavailable(NO_NAMESPACES),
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
        // A link that appeared since the policy was made is not followed into a writable bind.
        if is_dir(dir) && !dir.is_symlink() {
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
    for path in &policy.locked {
        add("--ro-bind-try", &[path, path]);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apparmor_fix_is_named_only_when_the_restriction_refused_bwrap() {
        for stderr in [
            "bwrap: setting up uid map: Permission denied\n",
            "bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted\n",
        ] {
            assert_eq!(why_not(stderr, Some("1\n")), APPARMOR_BLOCKS_BWRAP);
            // Without the restriction the same error has another cause.
            assert_eq!(why_not(stderr, Some("0\n")), NO_NAMESPACES);
            assert_eq!(why_not(stderr, None), NO_NAMESPACES);
        }
        let other = "bwrap: Can't mount proc on /newroot/proc: Invalid argument\n";
        assert_eq!(why_not(other, Some("1")), NO_NAMESPACES);
    }
}
