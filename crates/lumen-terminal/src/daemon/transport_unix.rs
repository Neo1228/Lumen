//! The daemon's endpoint on Unix: a socket in the data folder, mode `0600`.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

use super::socket_path;

pub(crate) type Stream = UnixStream;

/// End the connection for every clone of `stream`.
pub(crate) fn close(stream: &Stream) {
    let _ = stream.shutdown(Shutdown::Both);
}

/// Connect to the daemon of `data_dir`, if the socket there can be trusted with the token.
pub(crate) fn connect(data_dir: &Path) -> Result<Stream, String> {
    let socket = socket_path(data_dir);
    // Only a socket the data directory's owner made, closed to everyone else, may get the token.
    if !crate::terminal_store::socket_is_trusted(data_dir, &socket) {
        return Err("no trusted daemon socket".to_owned());
    }
    UnixStream::connect(&socket).map_err(|err| format!("cannot reach the daemon: {err}"))
}

/// Start `launch` in its own process group, so it outlives this process and its terminal.
pub(super) fn start_detached(command: &mut Command) -> std::io::Result<Child> {
    command.process_group(0).spawn()
}

pub(super) fn protect_dir(dir: &Path) -> std::io::Result<()> {
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// 192 random bits as hex, from the OS.
pub(super) fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|err| format!("cannot read randomness: {err}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}

pub(super) struct Listener(UnixListener);

impl Listener {
    /// Listen on the socket of `data_dir`. The caller holds the daemon lock.
    pub(super) fn bind(data_dir: &Path) -> Result<Self, String> {
        let socket = socket_path(data_dir);
        // sockaddr_un is short (104 bytes on macOS): a longer path cannot be bound.
        if socket.as_os_str().len() >= 100 {
            return Err(format!("socket path too long: {}", socket.display()));
        }
        // The lock proves no daemon runs: whatever socket is left is stale.
        let _ = fs::remove_file(&socket);
        let listener =
            UnixListener::bind(&socket).map_err(|err| format!("cannot bind the socket: {err}"))?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
            .map_err(|err| format!("cannot protect the socket: {err}"))?;
        Ok(Self(listener))
    }

    pub(super) fn accept(&mut self) -> std::io::Result<Stream> {
        self.0.accept().map(|(stream, _)| stream)
    }
}

/// Wake a blocked [`Listener::accept`].
pub(super) fn wake(data_dir: &Path) -> bool {
    UnixStream::connect(socket_path(data_dir)).is_ok()
}

/// Prepare an accepted stream: the listener may hand on its non-blocking flag (macOS).
pub(super) fn set_blocking(stream: &Stream) -> std::io::Result<()> {
    stream.set_nonblocking(false)
}
