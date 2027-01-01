//! The Seatbelt profile: everything is denied unless listed.

use std::path::Path;
use std::process::Stdio;

use super::{Policy, Support, refusal, resolved};

pub(super) const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Rules every command gets. Deny-by-default closes the ways out that a profile starting from
/// "allow" leaves open: Apple events, `open`, `launchctl`, preference writes and the keychain
/// service. The list follows Chrome's and the Codex CLI's base policies.
const BASE: &str = r##"(version 1)
(deny default)
(allow process-exec)
(allow process-fork)
(allow signal (target same-sandbox))
(allow process-info* (target same-sandbox))
(allow sysctl-read)
(allow sysctl-write (sysctl-name "kern.grade_cputype"))
(allow file-read*)
(allow file-write* (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty"))
(allow pseudo-tty)
(allow file-write* file-ioctl (literal "/dev/ptmx"))
(allow file-write* (require-all (regex #"^/dev/ttys[0-9]+") (extension "com.apple.sandbox.pty")))
(allow file-ioctl (regex #"^/dev/ttys[0-9]+"))
(allow ipc-posix-sem)
(allow ipc-posix-shm*)
(allow iokit-open (iokit-registry-entry-class "RootDomainUserClient"))
(allow mach-lookup
  (global-name "com.apple.system.opendirectoryd.libinfo")
  (global-name "com.apple.system.opendirectoryd.membership")
  (global-name "com.apple.PowerManagement.control")
  (global-name "com.apple.system.logger")
  (global-name "com.apple.system.notification_center")
  (global-name "com.apple.bsd.dirhelper")
  (global-name "com.apple.trustd.agent"))
(allow system-socket (socket-domain AF_UNIX))
"##;

/// Added when the command may use the network. Unix sockets stay closed apart from name
/// lookup: agent sockets, terminal multiplexers and container daemons would be ways out.
const NETWORK: &str = r#"(allow network-outbound)
(allow network-inbound)
(allow network-bind)
(allow system-socket)
(allow mach-lookup
  (global-name "com.apple.networkd")
  (global-name "com.apple.ocspd")
  (global-name "com.apple.SystemConfiguration.DNSConfiguration")
  (global-name "com.apple.SystemConfiguration.configd"))
(deny network-outbound (remote unix-socket))
(allow network-outbound (remote unix-socket (path-literal "/private/var/run/mDNSResponder")))
"#;

pub(super) fn probe() -> Support {
    let works = crate::proc::command(SANDBOX_EXEC)
        .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if works {
        Support::Seatbelt
    } else {
        Support::Unavailable("sandbox-exec does not work here (is Lumen itself sandboxed?)")
    }
}

/// `text` as a quoted string of the profile language. Control characters are dropped, so a
/// path holding one must be refused before it is quoted.
#[must_use]
pub fn sbpl_quote(path: &Path) -> String {
    let mut out = String::from("\"");
    for ch in path.to_string_lossy().chars() {
        match ch {
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A path the profile can name exactly.
fn quoted(path: &Path) -> Result<String, String> {
    match path.to_str() {
        Some(text) if !text.chars().any(char::is_control) => Ok(sbpl_quote(path)),
        _ => Err(refusal(
            "a folder name cannot be written in the sandbox profile",
        )),
    }
}

/// A regular expression matching `path` and nothing else.
fn literal_regex(path: &Path) -> Result<String, String> {
    let text = path
        .to_str()
        .filter(|text| !text.chars().any(|c| c.is_control() || c == '"'))
        .ok_or_else(|| refusal("a folder name cannot be written in the sandbox profile"))?;
    let mut out = String::new();
    for ch in text.chars() {
        if "\\^$.|?*+()[]{}".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    Ok(out)
}

/// Entries of a project folder whose content an editor, agent or shell runs by itself.
const RUN_LATER: [&str; 10] = [
    ".agents",
    ".claude",
    ".codex",
    ".cursor",
    ".envrc",
    ".gemini",
    ".husky",
    ".lumen",
    ".mcp.json",
    ".vscode",
];

/// `name` in any spelling the file system takes for the same entry.
fn any_case(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '.' => "\\.".to_owned(),
            // The long s and the Kelvin sign fold to these two letters.
            's' => "([sS]|\u{17f})".to_owned(),
            'k' => "([kK]|\u{212a})".to_owned(),
            c => format!("[{c}{}]", c.to_ascii_uppercase()),
        })
        .collect()
}

/// Deny the [`RUN_LATER`] entries of every writable folder, present or not, and moving a
/// folder that leads to one.
fn deny_later_run(text: &mut String, policy: &Policy) -> Result<(), String> {
    let names = RUN_LATER.map(any_case).join("|");
    for root in std::iter::once(&policy.workspace).chain(&policy.writable) {
        let base = literal_regex(root)?;
        text.push_str(&format!(
            "(deny file-write* (regex #\"^{base}/({names})(/|$)\"))\n"
        ));
        for folder in root.ancestors() {
            text.push_str(&format!(
                "(deny file-write-unlink (literal {}))\n",
                quoted(folder)?
            ));
        }
        // An entry that is a link is closed where it leads, too.
        for name in RUN_LATER {
            let entry = root.join(name);
            if entry.is_symlink() {
                let target = quoted(&resolved(&entry))?;
                text.push_str(&format!(
                    "(deny file-write* (literal {target}) (subpath {target}))\n"
                ));
            }
        }
    }
    Ok(())
}

/// The profile for `policy`. Later rules win, so the denials come last.
///
/// # Errors
///
/// A path cannot be written in the profile language.
pub fn profile(policy: &Policy) -> Result<String, String> {
    let mut text = String::from(BASE);
    if policy.network {
        text.push_str(NETWORK);
    } else if let Some(port) = policy.proxy {
        // `remote`, not `local`: a `local` address filter admits every outbound connection.
        text.push_str(&format!(
            "(allow network-outbound (remote tcp \"localhost:{port}\"))\n"
        ));
    }
    let mut writable = String::new();
    for path in std::iter::once(&policy.workspace).chain(&policy.writable) {
        writable.push_str(&format!(" (subpath {})", quoted(path)?));
    }
    text.push_str(&format!("(allow file-write*{writable})\n"));
    // Sockets a build or test creates for itself, inside the workspace or its temporary folder.
    for path in [&policy.workspace, &policy.tmpdir] {
        let dir = quoted(path)?;
        text.push_str(&format!(
            "(allow network-bind (local unix-socket (subpath {dir})))\n\
             (allow network-inbound (local unix-socket (subpath {dir})))\n\
             (allow network-outbound (remote unix-socket (subpath {dir})))\n"
        ));
    }
    for dir in &policy.git_dirs {
        // Not the folder itself: a command must not move it aside and put another in its place.
        text.push_str(&format!("(deny file-write* (literal {}))\n", quoted(dir)?));
        let base = literal_regex(dir)?;
        text.push_str(&format!(
            "(deny file-write* (regex #\"^{base}/((modules|worktrees)/.+/)?\
             ([hH][oO][oO][kK][sS](/|$)|[cC][oO][nN][fF][iI][gG](\\.[wW][oO][rR][kK][tT][rR][eE][eE])?$)\"))\n"
        ));
    }
    if policy.guard_later_run {
        deny_later_run(&mut text, policy)?;
    }
    for path in &policy.locked {
        let path = quoted(path)?;
        text.push_str(&format!("(deny file-write* (subpath {path}))\n"));
    }
    for path in &policy.hidden {
        let path = quoted(path)?;
        text.push_str(&format!(
            "(deny file-read* file-write* (literal {path}) (subpath {path}))\n"
        ));
    }
    for path in &policy.revealed {
        let path = quoted(path)?;
        text.push_str(&format!("(allow file-read* (subpath {path}))\n"));
    }
    Ok(text)
}
