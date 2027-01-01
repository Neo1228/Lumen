//! What the sandbox really does for a command here: one answer for every place that says it.

use super::{Level, Options, Support};

/// Why this system has no sandbox for commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// Linux without `bwrap`.
    NoBubblewrap,
    /// AppArmor keeps `bwrap` from using user namespaces.
    AppArmor,
    /// The kernel, or the container Lumen runs in, refuses what `bwrap` needs.
    NoNamespaces,
    /// `sandbox-exec` does not start, as inside another sandbox.
    NoSeatbelt,
    /// Windows without Microsoft's `wxc-exec.exe`.
    NoHelper,
    /// A `wxc-exec.exe` is there and did not pass Lumen's check.
    BadHelper(&'static str),
    /// Lumen knows no sandbox for this system or processor.
    NoMechanism,
}

/// How to let `bwrap` work where Ubuntu 23.10 and later keep unprivileged programs without an
/// AppArmor profile from using user namespaces. It loads the profile AppArmor provides for
/// `bwrap`, which leaves the restriction in force for everything else, unlike turning the
/// sysctl off.
pub const APPARMOR_FIX: &str = "sudo apt install apparmor-profiles && sudo install -m 644 \
    /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/ && \
    sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict";

/// Where Lumen looks for Microsoft's helper, and nowhere else.
pub const WINDOWS_HELPER: &str = r"C:\Program Files\MXC\wxc-exec.exe";

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBubblewrap => {
                f.write_str("bubblewrap (bwrap) is not installed; install the package bubblewrap")
            }
            Self::AppArmor => write!(
                f,
                "AppArmor blocks bubblewrap here; allow it with: {APPARMOR_FIX}"
            ),
            Self::NoNamespaces => f.write_str(
                "this system or container does not allow the namespaces bubblewrap needs",
            ),
            Self::NoSeatbelt => {
                f.write_str("sandbox-exec does not work here (is Lumen itself sandboxed?)")
            }
            Self::NoHelper => write!(
                f,
                "Windows has no command sandbox by itself; Lumen uses Microsoft's wxc-exec.exe \
                 when it is at {WINDOWS_HELPER}"
            ),
            Self::BadHelper(why) => write!(f, "{WINDOWS_HELPER} is not used: {why}"),
            Self::NoMechanism => {
                f.write_str("Lumen has no command sandbox for this system or processor")
            }
        }
    }
}

/// What a confined command may reach over the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Nothing,
    /// The hosts of the user's list, through the proxy.
    Listed,
    Everything,
}

/// What holds for a command: derived from the mechanism that started a confined command on this
/// system ([`super::support`]), not from the setting alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It runs with the user's full access; the reason when a sandbox could not be had either.
    Open(Option<Missing>),
    /// A level is chosen that cannot be enforced, so it does not run.
    Refused(Missing),
    /// It runs inside the sandbox of `by`.
    Confined {
        by: &'static str,
        reach: Reach,
        /// Commands run without a question, and a person is asked to let one out.
        unasked: bool,
    },
}

impl Standing {
    /// What `options` come to on a system that offers `support`.
    #[must_use]
    pub fn of(options: &Options, support: Support) -> Self {
        let by = match support {
            Support::Unavailable(missing) if options.level == Level::Off => {
                return Self::Open(Some(missing));
            }
            Support::Unavailable(missing) => return Self::Refused(missing),
            _ if options.level == Level::Off => return Self::Open(None),
            Support::Seatbelt => "macOS Seatbelt",
            Support::Bubblewrap(_) => "bubblewrap",
            Support::ProcessContainer => "Microsoft MXC",
        };
        let reach = match options.level {
            Level::Offline if options.allowed_hosts.is_empty() || !support.lists_hosts() => {
                Reach::Nothing
            }
            Level::Offline => Reach::Listed,
            Level::Off | Level::Workspace => Reach::Everything,
        };
        Self::Confined {
            by,
            reach,
            unasked: options.ask_only_to_leave
                && options.level == Level::Offline
                && support.guards_later_run(),
        }
    }

    /// The same once a person let the command use the network.
    #[must_use]
    pub fn with_network(self) -> Self {
        match self {
            Self::Confined { by, unasked, .. } => Self::Confined {
                by,
                reach: Reach::Everything,
                unasked,
            },
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_follows_what_the_system_can_do() {
        let chosen = |level, ask_only_to_leave, hosts: &[&str]| Options {
            level,
            ask_only_to_leave,
            allowed_hosts: hosts.iter().map(|host| (*host).to_owned()).collect(),
        };
        let bwrap = Support::Bubblewrap("/usr/bin/bwrap");
        let confined = |by, reach, unasked| Standing::Confined { by, reach, unasked };
        for (options, support, expected) in [
            (
                chosen(Level::Off, true, &["a.test"]),
                bwrap,
                Standing::Open(None),
            ),
            (
                chosen(Level::Off, false, &[]),
                Support::Unavailable(Missing::NoHelper),
                Standing::Open(Some(Missing::NoHelper)),
            ),
            (
                chosen(Level::Workspace, false, &["a.test"]),
                Support::Unavailable(Missing::NoNamespaces),
                Standing::Refused(Missing::NoNamespaces),
            ),
            (
                chosen(Level::Workspace, true, &["a.test"]),
                Support::Seatbelt,
                confined("macOS Seatbelt", Reach::Everything, false),
            ),
            (
                chosen(Level::Offline, true, &["a.test"]),
                bwrap,
                confined("bubblewrap", Reach::Listed, true),
            ),
            (
                chosen(Level::Offline, false, &[]),
                bwrap,
                confined("bubblewrap", Reach::Nothing, false),
            ),
            // Not verified there, so neither offered nor claimed.
            (
                chosen(Level::Offline, true, &["a.test"]),
                Support::ProcessContainer,
                confined("Microsoft MXC", Reach::Nothing, false),
            ),
        ] {
            assert_eq!(
                Standing::of(&options, support),
                expected,
                "{options:?} {support:?}"
            );
        }
        let granted = Standing::of(&chosen(Level::Offline, false, &[]), bwrap).with_network();
        assert_eq!(granted, confined("bubblewrap", Reach::Everything, false));
        let refused = Standing::Refused(Missing::NoBubblewrap);
        assert_eq!(refused.with_network(), refused);
    }
}
