//! Which workspace paths hold credentials and must never reach the model or the viewer.
//!
//! The rule is by path component, so it is checked on the *canonical* path relative to the
//! workspace root: a link named `notes.txt` that points at `.env` is still refused, and so is
//! anything below `.ssh/`.

use std::path::Path;

/// Directories that hold credentials; everything below them is secret.
const SECRET_DIRS: [&str; 6] = [".git", ".ssh", ".aws", ".gnupg", ".kube", ".azure"];

/// File names that are credentials by themselves.
const SECRET_FILES: [&str; 6] = [
    ".npmrc",
    ".netrc",
    ".pypirc",
    ".git-credentials",
    ".htpasswd",
    "terraform.tfvars",
];

/// File extensions of key material and key stores.
const SECRET_EXTENSIONS: [&str; 8] = ["pem", "key", "p12", "pfx", "jks", "keystore", "kdbx", "ppk"];

/// True when one path component names a secret: a credentials directory, an `.env` file, an SSH
/// private key (`id_*`, not the public half), key material by extension or a `credentials*` file.
#[must_use]
pub fn is_secret_component(part: &str) -> bool {
    // Windows opens `key.pem::$DATA` and `key.pem. ` as `key.pem`: judge the file it opens.
    let part = if cfg!(windows) {
        windows_file_name(part)
    } else {
        part
    };
    let lower = part.to_ascii_lowercase();
    if SECRET_DIRS.contains(&lower.as_str()) || SECRET_FILES.contains(&lower.as_str()) {
        return true;
    }
    if lower == ".env" || lower.starts_with(".env.") {
        return true;
    }
    if lower.starts_with("id_") && !lower.ends_with(".pub") {
        return true;
    }
    if lower.starts_with("credentials") {
        return true;
    }
    Path::new(&lower)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SECRET_EXTENSIONS.contains(&ext))
}

/// The part of a Windows name that selects the file: no stream suffix, no trailing dots or spaces.
fn windows_file_name(part: &str) -> &str {
    let file = part.split_once(':').map_or(part, |(file, _stream)| file);
    file.trim_end_matches(['.', ' '])
}

/// True when any component of `rel` (a path relative to the workspace root) names a secret.
#[must_use]
pub fn is_secret_path(rel: &Path) -> bool {
    rel.components()
        .any(|part| part.as_os_str().to_str().is_some_and(is_secret_component))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_recognised_by_component_not_by_substring() {
        for secret in [
            ".env",
            ".ENV",
            ".env.production",
            ".git",
            ".ssh",
            ".aws",
            ".gnupg",
            ".npmrc",
            ".netrc",
            "id_rsa",
            "id_ed25519",
            "server.pem",
            "TLS.KEY",
            "credentials",
            "credentials.json",
            "cert.p12",
        ] {
            assert!(is_secret_component(secret), "{secret}");
        }
        for fine in [
            "environment.rs",
            "envelope.txt",
            "id_rsa.pub",
            "identity.rs",
            "keyboard.rs",
            "monkey",
            "src",
            "README.md",
            ".gitignore",
            ".github",
            "pem.rs",
        ] {
            assert!(!is_secret_component(fine), "{fine}");
        }
    }

    #[test]
    fn windows_stream_and_trailing_dot_spellings_name_the_same_file() {
        for (spelled, file) in [
            (".env::$DATA", ".env"),
            ("server.pem:other", "server.pem"),
            ("id_rsa. ", "id_rsa"),
            ("main.rs", "main.rs"),
        ] {
            assert_eq!(windows_file_name(spelled), file, "{spelled}");
        }
    }

    #[test]
    fn a_path_is_secret_when_any_directory_on_it_is() {
        assert!(is_secret_path(Path::new("home/.ssh/config")));
        assert!(is_secret_path(Path::new("app/.git/HEAD")));
        assert!(is_secret_path(Path::new("deploy/credentials.json")));
        assert!(!is_secret_path(Path::new("src/main.rs")));
    }
}
