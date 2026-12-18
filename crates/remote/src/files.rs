//! Host key, password and authorized_keys files.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rand::Rng;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey, PublicKey};

use crate::RemoteError;

/// Load or create a persistent Ed25519 SSH host key.
/// Attempts to create a unique temp file before giving up.
const TMP_FILE_ATTEMPTS: u32 = 16;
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
    write_private_file(path, pem.as_bytes())?;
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

/// Create `path` atomically with mode 0600 (never readable by others, not even briefly).
fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), RemoteError> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut opened = None;
    let mut tmp = PathBuf::new();
    for _ in 0..TMP_FILE_ATTEMPTS {
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let mut name = OsString::from(".");
        name.push(path.file_name().unwrap_or_default());
        name.push(format!(".tmp-{}-{sequence}", std::process::id()));
        let candidate = parent.join(name);
        match private_options()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                opened = Some(file);
                tmp = candidate;
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    let Some(mut file) = opened else {
        return Err(RemoteError::Key(
            "could not create a unique temporary file".to_owned(),
        ));
    };
    let outcome = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        sync_parent(path);
        Ok(())
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    outcome.map_err(RemoteError::from)
}

fn sync_parent(target: &Path) {
    #[cfg(unix)]
    if let Some(parent) = target.parent()
        && let Ok(dir) = fs::File::open(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = target;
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
    let mut bytes = [0u8; PASSWORD_BYTES];
    rand::rng().fill_bytes(&mut bytes);
    let mut password = String::with_capacity(PASSWORD_BYTES * 2);
    for byte in bytes {
        // Writing into a String cannot fail.
        let _ = write!(password, "{byte:02x}");
    }
    write_private_file(path, format!("{password}\n").as_bytes())?;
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
