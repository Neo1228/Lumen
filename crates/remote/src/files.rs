//! Host key, password and authorized_keys files.

use std::fs;
use std::io::Write as _;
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
                path.display()
            )));
        }
    }
    #[cfg(not(unix))]
    let _ = (path, what);
    Ok(())
}

fn private_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

/// Load OpenSSH authorized_keys lines. Missing files yield an empty list.
pub fn load_authorized_keys(path: &Path) -> Result<Vec<PublicKey>, RemoteError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(load_keys_from_text(&text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err.into()),
    }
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

/// Append a public key line to authorized_keys with 0600 permissions.
///
/// Idempotent: a key already listed is not added twice, and a file that does not end in a
/// newline is not glued onto its last entry.
pub fn add_authorized_key(path: &Path, public_key: &PublicKey) -> Result<(), RemoteError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let line = public_key
        .to_openssh()
        .map_err(|err| RemoteError::Key(format!("could not encode public key: {err}")))?;
    let existing = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err.into()),
    };
    if load_keys_from_text(&existing)
        .iter()
        .any(|key| key.key_data() == public_key.key_data())
    {
        return Ok(());
    }
    let mut file = private_options().create(true).append(true).open(path)?;
    let separator = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    write!(file, "{separator}")?;
    writeln!(file, "{line}")?;
    Ok(())
}
