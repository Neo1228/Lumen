//! Reading the policy file, and deciding whether only an administrator can change it.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use super::{AdminPolicy, Rules, Status};

/// Name of the policy file.
pub const FILE_NAME: &str = "policy.json";

const MAX_BYTES: u64 = 256 * 1024;

/// Where this operating system keeps the policy.
#[must_use]
pub fn system_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    let dir = PathBuf::from("/Library/Application Support/Lumen");
    #[cfg(all(unix, not(target_os = "macos")))]
    let dir = PathBuf::from("/etc/lumen");
    #[cfg(windows)]
    let dir = {
        // The environment belongs to the user, so the standard location wins when it exists.
        let standard = PathBuf::from(r"C:\ProgramData\Lumen");
        match crate::proc::login_env::var_os("ProgramData") {
            Some(data) if !standard.join(FILE_NAME).exists() => PathBuf::from(data).join("Lumen"),
            _ => standard,
        }
    };
    dir.join(FILE_NAME)
}

/// Whether the file is trustworthy, unprivileged users could change it, or that cannot be told.
pub(super) enum Trust {
    Admin,
    Writable(String),
    Unknown(String),
}

/// Read the system policy.
#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn load_system() -> AdminPolicy {
    load_from(&system_path(), true)
}

/// Read the policy at `path`. With `require_admin_owner` the file and its folders must be
/// changeable by administrators only, as for the system location; tests pass `false`.
#[must_use]
pub fn load_from(path: &Path, require_admin_owner: bool) -> AdminPolicy {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return AdminPolicy::default();
        }
        Err(error) => return invalid(path, format!("cannot inspect it: {error}")),
        Ok(_) => {}
    }
    if require_admin_owner {
        match trust(path) {
            Trust::Admin => {}
            Trust::Writable(reason) => {
                return AdminPolicy::with(path, Status::Ignored(reason), Rules::default());
            }
            Trust::Unknown(reason) => return invalid(path, reason),
        }
    }
    let mut text = String::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut text));
    match read {
        Err(error) => invalid(path, format!("cannot read it: {error}")),
        Ok(_) if text.len() as u64 > MAX_BYTES => invalid(path, "it is too large".to_owned()),
        Ok(_) => AdminPolicy::parse(path, text.trim_start_matches('\u{feff}')),
    }
}

fn invalid(path: &Path, reason: String) -> AdminPolicy {
    AdminPolicy::with(path, Status::Invalid(reason), Rules::default())
}

/// Why a Unix file or folder with this owner and mode is open to unprivileged users. The mode of
/// a symlink means nothing; only its owner counts.
#[cfg(any(unix, test))]
pub(super) fn unix_problem(uid: u32, mode: u32, symlink: bool) -> Option<&'static str> {
    if uid != 0 {
        Some("is not owned by root")
    } else if !symlink && mode & 0o022 != 0 {
        Some("is writable by users other than root")
    } else {
        None
    }
}

#[cfg(unix)]
fn trust(path: &Path) -> Trust {
    use std::os::unix::fs::MetadataExt as _;
    let resolved = match std::fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) => return Trust::Unknown(format!("cannot resolve it: {error}")),
    };
    // Both the path as written and where it leads: either can be swapped by its owner.
    for step in path.ancestors().chain(resolved.ancestors()) {
        if step.as_os_str().is_empty() {
            continue;
        }
        let meta = match std::fs::symlink_metadata(step) {
            Ok(meta) => meta,
            Err(error) => return Trust::Unknown(format!("cannot inspect it: {error}")),
        };
        if let Some(problem) = unix_problem(meta.uid(), meta.mode(), meta.is_symlink()) {
            return Trust::Writable(format!("{} {problem}", step.display()));
        }
    }
    Trust::Admin
}

/// Accounts that already control the machine: SYSTEM, Administrators, TrustedInstaller and the
/// placeholder for a file's creator.
#[cfg(any(windows, test))]
const ADMIN_SIDS: [&str; 4] = [
    "S-1-5-18",
    "S-1-5-32-544",
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
    "S-1-3-0",
];

/// Judge the report of one path: an `O|<sid>` owner line, then `A|<sid>|<rights>|<type>|<flags>`
/// lines.
#[cfg(any(windows, test))]
pub(super) fn windows_problem(report: &str) -> Result<Option<String>, String> {
    // Write, append, delete, change permissions or take ownership, including the generic forms.
    const CHANGES: u32 = 0x2
        | 0x4
        | 0x10
        | 0x40
        | 0x100
        | 0x1_0000
        | 0x4_0000
        | 0x8_0000
        | 0x1000_0000
        | 0x4000_0000;
    let mut owned = false;
    for line in report
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let fields: Vec<&str> = line.split('|').collect();
        match fields.as_slice() {
            ["O", owner] => {
                if !ADMIN_SIDS.contains(owner) {
                    return Ok(Some(format!("is owned by {owner}, not an administrator")));
                }
                owned = true;
            }
            ["A", sid, rights, kind, flags] => {
                let rights = rights
                    .parse::<i64>()
                    .map_err(|error| format!("bad permission report: {error}"))?;
                let flags = flags
                    .parse::<u32>()
                    .map_err(|error| format!("bad permission report: {error}"))?;
                // PowerShell prints the 32-bit mask signed; inherit-only entries do not apply here.
                let mask = u32::try_from(rights & 0xFFFF_FFFF).unwrap_or(u32::MAX);
                if *kind == "Allow"
                    && flags & 2 == 0
                    && mask & CHANGES != 0
                    && !ADMIN_SIDS.contains(sid)
                {
                    return Ok(Some(format!("can be changed by {sid}")));
                }
            }
            _ => return Err("bad permission report".to_owned()),
        }
    }
    if owned {
        Ok(None)
    } else {
        Err("the permission report has no owner".to_owned())
    }
}

#[cfg(windows)]
fn trust(path: &Path) -> Trust {
    const SCRIPT: &str = "$ErrorActionPreference='Stop';\
        $s=[System.Security.Principal.SecurityIdentifier];\
        $a=Get-Acl -LiteralPath $env:LUMEN_ACL_PATH;\
        'O|'+$a.GetOwner($s).Value;\
        $a.GetAccessRules($true,$true,$s)|ForEach-Object{'A|'+$_.IdentityReference.Value+'|'+\
        [int]$_.FileSystemRights+'|'+$_.AccessControlType+'|'+[int]$_.PropagationFlags}";
    let shell = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    for step in [Some(path), path.parent()].into_iter().flatten() {
        let output = crate::proc::command(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .env("LUMEN_ACL_PATH", step)
            .env_remove("PSModulePath")
            .output();
        let output = match output {
            Ok(output) if output.status.success() => output,
            _ => return Trust::Unknown("cannot read its permissions".to_owned()),
        };
        match windows_problem(&String::from_utf8_lossy(&output.stdout)) {
            Ok(None) => {}
            Ok(Some(problem)) => {
                return Trust::Writable(format!("{} {problem}", step.display()));
            }
            Err(reason) => return Trust::Unknown(reason),
        }
    }
    Trust::Admin
}

#[cfg(not(any(unix, windows)))]
fn trust(_path: &Path) -> Trust {
    Trust::Unknown("this system's permissions cannot be checked".to_owned())
}
