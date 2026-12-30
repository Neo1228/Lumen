//! A blocking, cloneable byte stream over an asynchronous one, with the parts of
//! `UnixStream` the daemon uses: clones share the connection, timeouts apply to all of them and
//! closing one ends the reads of the others.
//!
//! Windows named pipes need it: a synchronous pipe handle serialises a blocked read with every
//! write, so the daemon talks to overlapped pipes through this.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::runtime::Handle;

/// How soon a blocked read notices that a clone closed the stream.
const CLOSE_POLL: Duration = Duration::from_millis(50);

/// What the bridge can carry.
pub(super) trait Pipe: AsyncRead + AsyncWrite + Send {}
impl<T: AsyncRead + AsyncWrite + Send> Pipe for T {}

/// `None` once the stream is closed.
type Half<T> = Mutex<Option<T>>;

struct Inner {
    runtime: Handle,
    reader: Half<ReadHalf<Box<dyn Pipe + Unpin>>>,
    writer: Half<WriteHalf<Box<dyn Pipe + Unpin>>>,
    closed: AtomicBool,
    read_timeout: Mutex<Option<Duration>>,
    write_timeout: Mutex<Option<Duration>>,
}

/// One end of a connection. Clones refer to the same connection.
#[derive(Clone)]
pub(crate) struct Bridge(Arc<Inner>);

fn guard<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Bridge {
    /// Carry `pipe`, driven by `runtime`. `runtime` must outlive the bridge and drive its own
    /// I/O (a multi-thread runtime).
    pub(super) fn new(runtime: Handle, pipe: impl Pipe + Unpin + 'static) -> Self {
        let boxed: Box<dyn Pipe + Unpin> = Box::new(pipe);
        let (reader, writer) = tokio::io::split(boxed);
        Self(Arc::new(Inner {
            runtime,
            reader: Mutex::new(Some(reader)),
            writer: Mutex::new(Some(writer)),
            closed: AtomicBool::new(false),
            read_timeout: Mutex::new(None),
            write_timeout: Mutex::new(None),
        }))
    }

    // The next three keep the signatures of `UnixStream`, whose calls can fail.

    #[expect(clippy::unnecessary_wraps, reason = "same signature as `UnixStream`")]
    pub(super) fn try_clone(&self) -> io::Result<Self> {
        Ok(self.clone())
    }

    #[expect(clippy::unnecessary_wraps, reason = "same signature as `UnixStream`")]
    pub(super) fn set_read_timeout(&self, limit: Option<Duration>) -> io::Result<()> {
        *guard(&self.0.read_timeout) = limit;
        Ok(())
    }

    #[expect(clippy::unnecessary_wraps, reason = "same signature as `UnixStream`")]
    pub(super) fn set_write_timeout(&self, limit: Option<Duration>) -> io::Result<()> {
        *guard(&self.0.write_timeout) = limit;
        Ok(())
    }

    /// End the connection for every clone: reads return end of file and writes fail.
    pub(super) fn close(&self) {
        self.0.closed.store(true, Ordering::Release);
        // The connection closes once both halves are gone, so the peer sees the end now and not
        // when the last clone goes. A blocked read lets go within `CLOSE_POLL`; a write still
        // running drops its half itself when it returns.
        guard(&self.0.reader).take();
        if let Ok(mut writer) = self.0.writer.try_lock() {
            writer.take();
        }
    }
}

impl Read for Bridge {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let deadline = guard(&self.0.read_timeout).map(|limit| Instant::now() + limit);
        let mut slot = guard(&self.0.reader);
        loop {
            if self.0.closed.load(Ordering::Acquire) {
                return Ok(0);
            }
            let Some(reader) = slot.as_mut() else {
                return Ok(0);
            };
            // `read` is cancel safe: giving up after a poll loses no bytes.
            let polled = self
                .0
                .runtime
                .block_on(async { tokio::time::timeout(CLOSE_POLL, reader.read(buf)).await });
            match polled {
                // A pipe the peer closed reports an error where a socket reports the end.
                Ok(Err(err)) if err.kind() == io::ErrorKind::BrokenPipe => return Ok(0),
                Ok(result) => return result,
                Err(_) if deadline.is_some_and(|at| Instant::now() >= at) => {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                Err(_) => {}
            }
        }
    }
}

impl Write for Bridge {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let limit = *guard(&self.0.write_timeout);
        let mut slot = guard(&self.0.writer);
        let Some(writer) = slot.as_mut() else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let deadline = limit.map(|limit| Instant::now() + limit);
        let written = self.0.runtime.block_on(async {
            // One future, looked at between polls, so that a close ends a blocked write.
            let mut write = std::pin::pin!(writer.write(buf));
            loop {
                if let Ok(written) = tokio::time::timeout(CLOSE_POLL, &mut write).await {
                    return written;
                }
                if self.0.closed.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                if deadline.is_some_and(|at| Instant::now() >= at) {
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
        });
        // A write given up half way leaves the frames out of step: nothing more may be sent.
        let failed = written.is_err();
        if failed || self.0.closed.load(Ordering::Acquire) {
            slot.take();
        }
        drop(slot);
        if failed {
            self.close();
        }
        written
    }

    fn flush(&mut self) -> io::Result<()> {
        match guard(&self.0.writer).as_mut() {
            Some(writer) => self.0.runtime.block_on(writer.flush()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (tokio::runtime::Runtime, Bridge, Bridge) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime");
        let (a, b) = tokio::io::duplex(64);
        let handle = runtime.handle().clone();
        (
            runtime,
            Bridge::new(handle.clone(), a),
            Bridge::new(handle, b),
        )
    }

    #[test]
    fn close_ends_a_blocked_write() {
        let (_runtime, mut near, far) = pair();
        let closer = near.clone();
        let writer = std::thread::spawn(move || near.write_all(&[0; 4096]));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!writer.is_finished(), "the pipe holds only 64 bytes");
        closer.close();
        assert!(writer.join().expect("writer").is_err());
        drop(far);
    }

    #[test]
    fn clones_read_and_write_at_once_and_close_ends_a_blocked_read() {
        let (_runtime, mut here, mut there) = pair();
        let mut reading = here.try_clone().expect("clone");
        let (arrived, has_arrived) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut first = [0u8; 2];
            reading.read_exact(&mut first).expect("read");
            arrived.send(()).expect("the test waits for this");
            let mut rest = [0u8; 8];
            (first, reading.read(&mut rest).expect("end after close"))
        });
        // The clone is blocked reading while this end writes.
        here.write_all(b"out").expect("write");
        let mut got = [0u8; 3];
        there.read_exact(&mut got).expect("read");
        assert_eq!(&got, b"out");
        there.write_all(b"in").expect("write");
        // A close drops what the clone has not read yet, so it waits until both bytes are in.
        has_arrived
            .recv_timeout(Duration::from_secs(10))
            .expect("the clone reads both bytes");
        here.close();
        assert_eq!(reader.join().expect("reader"), (*b"in", 0));
        assert!(here.write_all(b"late").is_err());
        // The other side sees the end although this side's clones are still alive.
        there
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("limit");
        assert_eq!(there.read(&mut got).expect("peer sees the end"), 0);
    }

    #[test]
    fn a_read_and_a_write_nobody_serves_time_out() {
        let (_runtime, mut here, _there) = pair();
        here.set_read_timeout(Some(Duration::from_millis(60)))
            .expect("set");
        here.set_write_timeout(Some(Duration::from_millis(60)))
            .expect("set");
        let err = here.read(&mut [0u8; 4]).expect_err("nothing to read");
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        // The buffer holds 64 bytes and nobody drains it.
        assert!(here.write_all(&[0u8; 256]).is_err());
    }
}
