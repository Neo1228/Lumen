//! Masking secrets and personal paths before text is stored, shown or sent. One module serves
//! crash reports, breadcrumbs, the telemetry preview and diagnostics.

use std::path::Path;

use lumen_common::secrets::scan;

/// Mask credentials (see [`scan::redact_loose`]), URL passwords and user directories.
#[must_use]
pub fn scrub_secrets(text: &str) -> String {
    scrub_user_paths(&scan::redact_loose(text, "***"))
}

/// Replace the home directory with `~` (both separators) so a report does not name the user.
#[must_use]
pub(crate) fn scrub_home(text: &str, home: Option<&Path>) -> String {
    let Some(home) = home.map(|path| path.to_string_lossy().into_owned()) else {
        return scrub_user_paths(text);
    };
    let home = home.trim_end_matches(['/', '\\']);
    if home.len() < 3 {
        return scrub_user_paths(text);
    }
    let scrubbed = text
        .replace(home, "~")
        .replace(&home.replace('\\', "/"), "~");
    scrub_user_paths(&scrubbed)
}

/// Mask `scheme://user:pass@host` credentials and Windows/WSL user directories.
fn scrub_user_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let after_scheme = at + 3;
        let tail = &rest[after_scheme..];
        let authority_end = tail
            .find(['/', '?', '#', ' ', '"', '\'', '\n'])
            .unwrap_or(tail.len());
        let authority = &tail[..authority_end];
        if let Some((userinfo, host)) = authority.rsplit_once('@')
            && userinfo.contains(':')
        {
            out.push_str(&rest[..after_scheme]);
            out.push_str("***@");
            out.push_str(host);
            rest = &tail[authority_end..];
            continue;
        }
        out.push_str(&rest[..after_scheme]);
        rest = tail;
    }
    out.push_str(rest);
    // Windows and WSL user directories: C:\Users\<name> and /mnt/c/Users/<name>.
    let mut masked = String::with_capacity(out.len());
    let mut rest = out.as_str();
    for marker in ["\\Users\\", "/Users/", "\\users\\", "/users/"] {
        while let Some(at) = rest.find(marker) {
            let start = at + marker.len();
            let name_len = rest[start..]
                .find(['\\', '/', ' ', '"', '\'', '\n'])
                .unwrap_or(rest.len() - start);
            masked.push_str(&rest[..start]);
            masked.push('~');
            rest = &rest[start + name_len..];
        }
    }
    masked.push_str(rest);
    masked
}

/// The current user's home directory from the environment.
#[must_use]
pub fn home_dir() -> Option<std::path::PathBuf> {
    lumen_core::proc::home_dir()
}

/// Full redaction for text that leaves the process or lands in a report.
#[must_use]
pub fn redact(text: &str) -> String {
    scrub_secrets(&scrub_home(text, home_dir().as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_and_markers_are_masked() {
        let text = "Authorization: Bearer abcdef123456 and api_key=sk-ABCDEF0123456789XYZ plus ghp_0123456789abcdefABCDEF end";
        let out = scrub_secrets(text);
        for secret in [
            "abcdef123456",
            "sk-ABCDEF0123456789XYZ",
            "ghp_0123456789abcdefABCDEF",
        ] {
            assert!(!out.contains(secret), "{out}");
        }
        assert!(out.contains("***"));
        assert_eq!(scrub_secrets("nothing secret here"), "nothing secret here");
        assert_eq!(scrub_secrets("task-list"), "task-list");
    }

    #[test]
    fn url_credentials_and_user_dirs_are_masked() {
        let out = scrub_secrets("postgres://alice:hunter2@db.internal/lumen");
        assert!(!out.contains("hunter2"), "{out}");
        assert!(out.contains("***@db.internal"), "{out}");
        let paths = scrub_home(r"C:\Users\alice\x.rs and /mnt/c/Users/bob/y", None);
        assert!(
            !paths.contains("alice") && !paths.contains("bob"),
            "{paths}"
        );
    }

    #[test]
    fn home_paths_become_tilde() {
        let home = Path::new("/Users/alice");
        assert_eq!(
            scrub_home("at /Users/alice/code/x.rs:1", Some(home)),
            "at ~/code/x.rs:1"
        );
        assert_eq!(scrub_home("at /x", None), "at /x");
        assert_eq!(scrub_home("a", Some(Path::new("/"))), "a");
    }
}
