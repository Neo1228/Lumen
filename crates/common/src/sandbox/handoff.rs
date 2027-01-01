//! A proxy inside a network of its own.
//!
//! bubblewrap gives a command without network an empty one: no address of this computer can be
//! reached from there, Lumen's proxy included. A socket belongs to the network it was made in,
//! whoever holds it. So Lumen's launcher, the first program inside, opens a loopback port there,
//! hands the listening socket out through its standard input, and becomes the command. Lumen
//! accepts on that socket and connects from its own network. The command has one way out, no
//! other program can use it, and no path of it lies on the disk. Codex routes its proxy this way.

use std::ffi::OsString;
use std::io::{IoSlice, IoSliceMut, Read as _, Write as _};
use std::mem::MaybeUninit;
use std::net::{Ipv4Addr, Shutdown, TcpListener};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};

/// Sent with the socket, and back once it is served.
const READY: u8 = b'+';

/// Lumen's side, for whoever starts the command.
#[derive(Debug)]
pub(super) struct Door {
    line: UnixStream,
    /// The input of the command, until it is started.
    input: Mutex<Option<OwnedFd>>,
    /// The socket, once it is here.
    listener: Arc<Mutex<Option<OwnedFd>>>,
}

/// Lumen's side, for the thread that serves.
pub(super) struct Waiting {
    line: UnixStream,
    listener: Arc<Mutex<Option<OwnedFd>>>,
}

impl Door {
    pub(super) fn new() -> std::io::Result<(Self, Waiting)> {
        let (line, input) = UnixStream::pair()?;
        let listener = Arc::default();
        let waiting = Waiting {
            line: line.try_clone()?,
            listener: Arc::clone(&listener),
        };
        let door = Self {
            line,
            input: Mutex::new(Some(input.into())),
            listener,
        };
        Ok((door, waiting))
    }

    pub(super) fn launch(&self) -> Result<(Stdio, PathBuf, Vec<OsString>), String> {
        let launcher = crate::proc::proxy_launcher()?;
        let input = self
            .input
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or("a proxy serves one command")?;
        Ok((Stdio::from(input), launcher.0, vec![launcher.1.into()]))
    }

    /// Wake the thread that serves, whatever it waits for. True when it will end.
    pub(super) fn close(&self) -> bool {
        let told = self.line.shutdown(Shutdown::Both).is_ok();
        let listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        match listener.as_ref() {
            // A listening socket that is shut down accepts nothing and waits for nothing.
            Some(listener) => rustix::net::shutdown(listener, rustix::net::Shutdown::Both).is_ok(),
            None => told,
        }
    }
}

impl Waiting {
    /// The socket the launcher made, or `None` when the command ended or `stop` was set first.
    pub(super) fn wait_for_listener(mut self, stop: &AtomicBool) -> Option<TcpListener> {
        let received = receive(&self.line)?;
        let listener = TcpListener::from(received);
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(listener.try_clone().ok()?.into());
        // Looked at after the socket is where `close` finds it.
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        self.line.write_all(&[READY]).ok()?;
        Some(listener)
    }
}

fn receive(line: &UnixStream) -> Option<OwnedFd> {
    let mut byte = [0];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let message = rustix::io::retry_on_intr(|| {
        recvmsg(
            line,
            &mut [IoSliceMut::new(&mut byte)],
            &mut control,
            RecvFlags::CMSG_CLOEXEC,
        )
    })
    .ok()?;
    if message.bytes != 1 {
        return None;
    }
    control.drain().find_map(|message| match message {
        RecvAncillaryMessage::ScmRights(mut sockets) => sockets.next(),
        _ => None,
    })
}

/// Inside the sandbox: open the port, hand it out and become `args`. Returns why it could not.
pub(crate) fn become_command(mut args: impl Iterator<Item = OsString>) -> std::io::Error {
    let Some(program) = args.next() else {
        return std::io::ErrorKind::InvalidInput.into();
    };
    let port = match hand_out() {
        Ok(port) => port,
        Err(err) => return err,
    };
    let mut command: Command = crate::proc::login_env::system_command(program);
    command
        .args(args)
        .envs(super::proxy::variables(port))
        .stdin(Stdio::null());
    command.exec()
}

fn hand_out() -> std::io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let mut line = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    let sockets = [listener.as_fd()];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(&sockets)) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    sendmsg(
        &line,
        &[IoSlice::new(&[READY])],
        &mut control,
        SendFlags::NOSIGNAL,
    )?;
    // Without the answer nobody would serve the port, and the command would wait for nothing.
    line.read_exact(&mut [0])?;
    Ok(port)
}
