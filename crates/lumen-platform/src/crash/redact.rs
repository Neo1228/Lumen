//! Masking secrets and personal paths before text is stored, shown or sent. One module serves
//! crash reports, breadcrumbs, the telemetry preview and diagnostics.

use std::path::Path;

/// Mask marker-prefixed tokens and `name=value` credential pairs.
#[must_use]
pub fn scrub_secrets(text: &str) -> String {
    const MARKERS: [&str; 12] = [
        "bearer ",
        "sk-",
        "sk_live_",
        "ghp_",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "github_pat_",
        "glpat-",
        "AIza",
        "AKIA",
        "npm_",
    ];
    const WORDS: [&str; 6] = [
        "authorization",
        "api_key",
        "apikey",
        "token",
        "password",
        "secret",
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let hit = MARKERS
            .iter()
            .filter_map(|marker| lower.find(marker).map(|at| (at, *marker)))
            .min_by_key(|(at, _)| *at);
        let Some((at, marker)) = hit else {
            out.push_str(rest);
            break;
        };
        let value_start = at + if marker == "bearer " { marker.len() } else { 0 };
        let tail = &rest[value_start..];
        let len = tail
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';' | ')'))
            .unwrap_or(tail.len());
        if marker != "bearer " && len < 16 {
            out.push_str(&rest[..at + marker.len()]);
            rest = &rest[at + marker.len()..];
            continue;
        }
        out.push_str(&rest[..value_start]);
        out.push_str("***");
        rest = &tail[len..];
    }
    let mut masked = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let hit = WORDS
            .iter()
            .filter_map(|word| lower.find(word).map(|at| (at, word.len())))
            .min_by_key(|(at, _)| *at);
        let Some((at, word_len)) = hit else {
            masked.push_str(rest);
            break;
        };
        let after = at + word_len;
        let tail = &rest[after..];
        let trimmed = tail.trim_start_matches(['"', '\'', ' ']);
        let Some(separator) = trimmed.chars().next().filter(|ch| matches!(ch, '=' | ':')) else {
            masked.push_str(&rest[..after]);
            rest = tail;
            continue;
        };
        let value = trimmed[separator.len_utf8()..].trim_start_matches([' ', '"', '\'']);
        let value_start = rest.len() - value.len();
        let len = value
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';' | '&' | '}'))
            .unwrap_or(value.len());
        masked.push_str(&rest[..value_start]);
        masked.push_str("***");
        rest = &value[len..];
    }
    scrub_user_paths(&masked)
}

/// Replace the home directory with `~` (both separators) so a report does not name the user.
#[must_use]
pub fn scrub_home(text: &str, home: Option<&Path>) -> String {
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
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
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
