//! Where the running app listens: the `runtime/` directory, the `ipc.json` metadata file and the
//! stream type that hides the Unix-socket/TCP difference.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::protocol::PROTOCOL;
use crate::error::{PlatformError, Result};

/// `sockaddr_un` paths are limited to about 104 bytes on macOS; longer ones use TCP instead.
pub const MAX_SOCKET_PATH: usize = 100;

/// Where to connect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    #[cfg(unix)]
    Unix(PathBuf),
    Tcp(SocketAddr),
}

/// The metadata of a running endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub transport: Transport,
    pub pid: u32,
    pub version: String,
    /// Build channel reported by the running app (`stable`, `beta`, `dev`).
    pub channel: String,
    /// Source commit when the build embedded one.
    pub commit: String,
}

#[derive(Serialize, Deserialize)]
struct Meta {
    protocol: u32,
    pid: u32,
    version: String,
    transport: String,
    address: String,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    commit: String,
}

/// The private directory holding the metadata, socket and tokens.
#[must_use]
pub fn runtime_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("runtime")
}

fn meta_path(data_dir: &Path) -> PathBuf {
    runtime_dir(data_dir).join("ipc.json")
}

/// True when `dir` is owner-only (Unix) and not a symlink; elsewhere the data directory's own
/// protection applies.
#[must_use]
pub fn runtime_dir_trusted(dir: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::symlink_metadata(dir).is_ok_and(|meta| {
            meta.is_dir()
                && !meta.file_type().is_symlink()
                && meta.permissions().mode() & 0o077 == 0
        })
    }
    #[cfg(not(unix))]
    {
        dir.is_dir()
    }
}

impl Endpoint {
    /// Publish the metadata (0600).
    pub fn write(&self, data_dir: &Path) -> Result<()> {
        let (transport, address) = match &self.transport {
            #[cfg(unix)]
            Transport::Unix(path) => ("unix", path.to_string_lossy().into_owned()),
            Transport::Tcp(addr) => ("tcp", addr.to_string()),
        };
        let meta = Meta {
            protocol: PROTOCOL,
            pid: self.pid,
            version: self.version.clone(),
            transport: transport.to_owned(),
            address,
            channel: self.channel.clone(),
            commit: self.commit.clone(),
        };
        lumen_core::fsutil::ensure_private_dir(&runtime_dir(data_dir))?;
        lumen_core::fsutil::write_private(&meta_path(data_dir), serde_json::to_vec_pretty(&meta)?)?;
        Ok(())
    }

    /// Read the published metadata of the app using `data_dir`; `None` when absent, from another
    /// protocol version, or when the runtime directory is not private.
    #[must_use]
    pub fn read(data_dir: &Path) -> Option<Self> {
        if !runtime_dir_trusted(&runtime_dir(data_dir)) {
            return None;
        }
        let meta: Meta =
            serde_json::from_str(&std::fs::read_to_string(meta_path(data_dir)).ok()?).ok()?;
        if meta.protocol != PROTOCOL {
            return None;
        }
        let transport = match meta.transport.as_str() {
            #[cfg(unix)]
            "unix" => Transport::Unix(PathBuf::from(meta.address)),
            "tcp" => Transport::Tcp(
                meta.address
                    .parse()
                    .ok()
                    .filter(|addr: &SocketAddr| addr.ip().is_loopback())?,
            ),
            _ => return None,
        };
        Some(Self {
            transport,
            pid: meta.pid,
            version: meta.version,
            channel: meta.channel,
            commit: meta.commit,
        })
    }

    /// Remove the metadata (and the socket file).
    pub fn remove(&self, data_dir: &Path) {
        let _ = std::fs::remove_file(meta_path(data_dir));
        #[cfg(unix)]
        if let Transport::Unix(path) = &self.transport {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Open a connection.
    pub fn connect(&self, timeout: Duration) -> Result<Stream> {
        let stream = match &self.transport {
            #[cfg(unix)]
            Transport::Unix(path) => Stream::Unix(std::os::unix::net::UnixStream::connect(path)?),
            Transport::Tcp(addr) => Stream::Tcp(TcpStream::connect_timeout(addr, timeout)?),
        };
        stream.set_timeouts(Some(timeout))?;
        Ok(stream)
    }
}

/// A connected stream of either kind.
#[derive(Debug)]
pub enum Stream {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    Tcp(TcpStream),
}

impl Stream {
    /// Set read and write timeouts.
    pub fn set_timeouts(&self, timeout: Option<Duration>) -> Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => {
                stream.set_read_timeout(timeout)?;
                stream.set_write_timeout(timeout)?;
            }
            Self::Tcp(stream) => {
                stream.set_read_timeout(timeout)?;
                stream.set_write_timeout(timeout)?;
            }
        }
        Ok(())
    }

    /// A second handle to the same connection.
    pub fn try_clone(&self) -> Result<Self> {
        Ok(match self {
            #[cfg(unix)]
            Self::Unix(stream) => Self::Unix(stream.try_clone()?),
            Self::Tcp(stream) => Self::Tcp(stream.try_clone().map_err(PlatformError::from)?),
        })
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buf),
            Self::Tcp(stream) => stream.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buf),
            Self::Tcp(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
            Self::Tcp(stream) => stream.flush(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_round_trips_and_refuses_non_loopback_tcp() {
        let data = lumen_common::testutil::temp_dir("ipc-endpoint");
        let endpoint = Endpoint {
            transport: Transport::Tcp("127.0.0.1:4455".parse().expect("addr")),
            pid: 7,
            version: "0.1.0".to_owned(),
            channel: "dev".to_owned(),
            commit: "test".to_owned(),
        };
        endpoint.write(&data).expect("write");
        assert_eq!(Endpoint::read(&data), Some(endpoint.clone()));
        let text = std::fs::read_to_string(data.join("runtime/ipc.json"))
            .expect("meta")
            .replace("127.0.0.1", "10.1.2.3");
        std::fs::write(data.join("runtime/ipc.json"), text).expect("tamper");
        assert_eq!(Endpoint::read(&data), None);
        endpoint.remove(&data);
        assert_eq!(Endpoint::read(&data), None);
    }

    #[cfg(unix)]
    #[test]
    fn an_open_runtime_directory_is_not_trusted() {
        use std::os::unix::fs::PermissionsExt;
        let data = lumen_common::testutil::temp_dir("ipc-untrusted");
        let endpoint = Endpoint {
            transport: Transport::Tcp("127.0.0.1:4455".parse().expect("addr")),
            pid: 7,
            version: "0.1.0".to_owned(),
            channel: "dev".to_owned(),
            commit: "test".to_owned(),
        };
        endpoint.write(&data).expect("write");
        assert!(Endpoint::read(&data).is_some());
        std::fs::set_permissions(data.join("runtime"), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        assert_eq!(Endpoint::read(&data), None);
    }
}
