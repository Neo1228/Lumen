use super::error::ToolError;
use crate::config::truncate_chars;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub(crate) fn is_within(root: &Path, candidate: &Path) -> bool {
    candidate.starts_with(root)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn canonicalize_lenient(path: &Path) -> Option<PathBuf> {
    let mut remaining: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(canonical) = fs::canonicalize(&current) {
            let mut out = canonical;
            for part in remaining.iter().rev() {
                out.push(part);
            }
            return Some(out);
        }
        let name = current.file_name()?.to_os_string();
        remaining.push(name);
        if !current.pop() {
            return None;
        }
    }
}

/// Resolve a tool-supplied path against the canonical workspace root.
/// Rejects paths that escape the root unless `allow_outside` is true.
pub(crate) fn resolve_tool_path(
    root: &Path,
    requested: &str,
    allow_outside: bool,
) -> Result<PathBuf, ToolError> {
    if requested.contains('\0') {
        return Err(ToolError::Message("path contains NUL byte".to_string()));
    }
    let raw = Path::new(requested);
    if requested.trim().is_empty() {
        return Err(ToolError::Message("path is empty".to_string()));
    }
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let normalized = normalize_lexical(&joined);
    let resolved =
        canonicalize_lenient(&normalized).ok_or_else(|| "unable to resolve path".to_string())?;
    if !allow_outside && !is_within(root, &resolved) {
        return Err(format!(
            "path escapes workspace root: {}",
            truncate_chars(requested, 120)
        )
        .into());
    }
    Ok(resolved)
}

/// Workspace metadata an agent must not write: git internals and Lumen's own configuration (hooks and
/// MCP servers named there would run on the next start). Judged on the **resolved** path, ignoring ASCII
/// case, so `.GIT/config` on a case-insensitive filesystem and a symlink pointing into `.git` are both
/// caught; `requested` is checked as well in case resolution followed a link away from the name.
pub(crate) fn protected_write_target(
    root: &Path,
    requested: &str,
    resolved: &Path,
) -> Option<String> {
    const PROTECTED_DIRS: [&str; 2] = [".git", ".lumen"];
    const PROTECTED_FILES: [&str; 3] = [".gitmodules", ".git-credentials", ".worktreeinclude"];
    let names = |path: &Path| -> Vec<String> {
        path.components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name.to_string_lossy().to_ascii_lowercase()),
                _ => None,
            })
            .collect()
    };
    let relative = resolved.strip_prefix(root).unwrap_or(resolved);
    for name in names(relative)
        .into_iter()
        .chain(names(Path::new(requested)))
    {
        if let Some(hit) = PROTECTED_DIRS
            .iter()
            .chain(PROTECTED_FILES.iter())
            .find(|protected| **protected == name)
        {
            return Some((*hit).to_string());
        }
    }
    None
}

/// Files that usually hold credentials. Reading them hands the secret to the model (and its provider), so
/// the read tools refuse them outside Full mode.
pub(crate) fn is_secret_path(path: &Path) -> bool {
    let lower: Vec<String> = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    let Some(file) = lower.last() else {
        return false;
    };
    let in_dir = |dir: &str| lower.iter().rev().skip(1).any(|part| part == dir);
    let env_file = file == ".env"
        || (file.starts_with(".env.")
            && !["example", "sample", "template", "dist"]
                .iter()
                .any(|suffix| file.ends_with(suffix)));
    env_file
        || matches!(
            file.as_str(),
            ".netrc"
                | "_netrc"
                | ".npmrc"
                | ".pypirc"
                | ".pgpass"
                | ".git-credentials"
                | "secrets.json"
        )
        || file.starts_with("id_rsa")
        || file.starts_with("id_ed25519")
        || file.starts_with("id_ecdsa")
        || file.starts_with("id_dsa")
        || [".pem", ".key", ".p12", ".pfx", ".kdbx"]
            .iter()
            .any(|ext| file.ends_with(ext))
        || in_dir(".ssh")
        || in_dir(".gnupg")
        || (in_dir(".aws") && file == "credentials")
        || (in_dir(".kube") && file == "config")
        || (in_dir(".docker") && file == "config.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_targets_ignore_case_and_see_through_resolution() {
        let root = Path::new("/w");
        assert_eq!(
            protected_write_target(root, ".GIT/config", Path::new("/w/.GIT/config")).as_deref(),
            Some(".git")
        );
        assert_eq!(
            protected_write_target(
                root,
                "a/.Lumen/hooks.json",
                Path::new("/w/a/.Lumen/hooks.json")
            )
            .as_deref(),
            Some(".lumen")
        );
        // `link` resolves into .git: the resolved path gives it away although the request does not.
        assert_eq!(
            protected_write_target(root, "link/HEAD", Path::new("/w/.git/HEAD")).as_deref(),
            Some(".git")
        );
        assert_eq!(
            protected_write_target(root, ".gitmodules", Path::new("/w/.gitmodules")).as_deref(),
            Some(".gitmodules")
        );
        assert_eq!(
            protected_write_target(root, "src/main.rs", Path::new("/w/src/main.rs")),
            None
        );
        assert_eq!(
            protected_write_target(root, ".github/ci.yml", Path::new("/w/.github/ci.yml")),
            None
        );
    }

    #[test]
    fn credential_files_are_recognised() {
        for secret in [
            ".env",
            "app/.ENV",
            ".env.production",
            "home/.ssh/config",
            "id_ed25519",
            "k/server.pem",
            ".aws/credentials",
            ".npmrc",
            ".kube/config",
        ] {
            assert!(is_secret_path(Path::new(secret)), "{secret}");
        }
        for fine in [
            ".env.example",
            "src/environment.rs",
            "README.md",
            ".github/workflows/ci.yml",
            "keys.rs",
            "monkey.txt",
        ] {
            assert!(!is_secret_path(Path::new(fine)), "{fine}");
        }
    }
}
