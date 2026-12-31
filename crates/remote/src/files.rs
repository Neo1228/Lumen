//! Host key, password and authorized_keys files.

use std::fs;
use std::path::Path;

use lumen_common::fs_atomic::write_private;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey, PublicKey};

use crate::RemoteError;

/// Load or create a persistent Ed25519 SSH host key.
/// Random bytes backing a generated login password.
const PASSWORD_BYTES: usize = 16;

pub fn ensure_host_key(path: &Path) -> Result<PrivateKey, RemoteError> {
    if path.exists() {
        require_private(path, "host key")?;
        let text = fs::read_to_string(path)?;
        let key = PrivateKey::from_openssh(text.trim())
            .map_err(|err| RemoteError::Key(format!("could not parse host key: {err}")))?;
        return Ok(key);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)
        .map_err(|err| RemoteError::Key(format!("could not generate host key: {err}")))?;
    key.set_comment("lumen-remote-host");
    let pem = key
        .to_openssh(LineEnding::LF)
        .map_err(|err| RemoteError::Key(format!("could not encode host key: {err}")))?;
    write_private(path, pem.as_bytes())?;
    Ok(key)
}

/// Refuse a secret file that other users can read (OpenSSH does the same for private keys): whoever could
/// read it could log in, or impersonate the server. Unix only; elsewhere the profile ACL is the guard.
fn require_private(path: &Path, what: &str) -> Result<(), RemoteError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)?.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(RemoteError::Key(format!(
                "{what} {} is accessible by other users (mode {mode:o}); run: chmod 600 {}",
                path.display(),
                lumen_common::proc::shell_word(&path.to_string_lossy())
            )));
        }
    }
    #[cfg(not(unix))]
    let _ = (path, what);
    Ok(())
}

/// Load OpenSSH authorized_keys lines. Missing files yield an empty list.
///
/// # Errors
/// [`RemoteError::Key`] when other users can write the file (they could add their own key), and
/// [`RemoteError::Io`] when it cannot be read.
pub fn load_authorized_keys(path: &Path) -> Result<Vec<PublicKey>, RemoteError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err.into()),
    };
    // Checked on the open file, so the mode read belongs to the bytes read.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = file.metadata()?.permissions().mode() & 0o777;
        if mode & 0o022 != 0 {
            return Err(RemoteError::Key(format!(
                "authorized keys file {} can be written by other users (mode {mode:o}); run: chmod 600 {}",
                path.display(),
                lumen_common::proc::shell_word(&path.to_string_lossy())
            )));
        }
    }
    Ok(load_keys_from_text(&std::io::read_to_string(file)?))
}

fn load_keys_from_text(text: &str) -> Vec<PublicKey> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(parse_authorized_line)
        .collect()
}

/// Options this server satisfies by construction: it offers one shell REPL and nothing else (no PTY
/// features, forwarding, agent or X11 channels, rc files).
const HARMLESS_OPTIONS: [&str; 6] = [
    "restrict",
    "no-pty",
    "no-port-forwarding",
    "no-agent-forwarding",
    "no-x11-forwarding",
    "no-user-rc",
];

/// A bare `type blob` line, or one with leading options: try each adjacent type+blob pair.
///
/// Options that restrict a key but are not enforced here (`from=`, `command=`, `environment=`,
/// `principals=`, `cert-authority`, `expiry-time=`, ...) make the line **unusable**: silently dropping a
/// restriction would give the key more power than its owner wrote into the file.
fn parse_authorized_line(line: &str) -> Option<PublicKey> {
    if let Ok(key) = PublicKey::from_openssh(line) {
        return Some(key);
    }
    let parts: Vec<&str> = line.split_whitespace().collect();
    let key_at = parts.iter().position(|part| {
        part.starts_with("ssh-") || part.starts_with("ecdsa-") || part.starts_with("sk-")
    })?;
    let options = parts[..key_at].join(" ");
    if options_unsupported(&options) {
        eprintln!(
            "lumen-remote: ignoring an authorized key with options this server cannot enforce: {options}"
        );
        return None;
    }
    PublicKey::from_openssh(&format!("{} {}", parts[key_at], parts.get(key_at + 1)?)).ok()
}

/// True when the comma-separated `options` (quotes may hide commas) contain anything but [`HARMLESS_OPTIONS`].
fn options_unsupported(options: &str) -> bool {
    let mut names = Vec::new();
    let (mut current, mut quoted) = (String::new(), false);
    for ch in options.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            ',' if !quoted => names.push(std::mem::take(&mut current)),
            ch => current.push(ch),
        }
    }
    names.push(current);
    names
        .iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .any(|name| !HARMLESS_OPTIONS.contains(&name.as_str()))
}

/// Load or generate a persistent random login password with 0600 permissions.
pub fn ensure_password_file(path: &Path) -> Result<String, RemoteError> {
    if path.exists() {
        require_private(path, "password file")?;
        let text = fs::read_to_string(path)?;
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let password = lumen_common::random::hex(PASSWORD_BYTES);
    write_private(path, format!("{password}\n").as_bytes())?;
    Ok(password)
}
