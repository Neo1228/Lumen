use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::config::truncate_bytes;
use crate::types::ProviderError;

const STDERR_LIMIT: usize = 8192;
/// Longest stdout line kept; longer ones are cut so a child cannot grow memory without bound.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
/// Lines buffered between the reader thread and the pump (back-pressure beyond this).
const LINE_QUEUE: usize = 1024;
/// Longest the pump sleeps without output before re-checking cancel and child exit.
const PUMP_INTERVAL: Duration = Duration::from_millis(20);
/// How long cleanup waits for a helper thread after its child tree is gone.
const THREAD_JOIN: Duration = Duration::from_millis(500);

#[cfg(test)]
thread_local! {
    /// Live helpers spawned from this thread, so tests running in parallel do not see each other's.
    static ACTIVE_THREADS: std::sync::Arc<std::sync::atomic::AtomicUsize> =
        std::sync::Arc::default();
}

/// Spawn a helper thread; tests count live helpers so a leak is observable.
fn spawn_counted<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    #[cfg(test)]
    let guard = ActiveThreadGuard::new();
    thread::spawn(move || {
        #[cfg(test)]
        let _guard = guard;
        work()
    })
}

#[cfg(test)]
struct ActiveThreadGuard(std::sync::Arc<std::sync::atomic::AtomicUsize>);

#[cfg(test)]
impl ActiveThreadGuard {
    fn new() -> Self {
        let count = ACTIVE_THREADS.with(std::sync::Arc::clone);
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

#[cfg(test)]
impl Drop for ActiveThreadGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) fn active_threads() -> usize {
    ACTIVE_THREADS.with(|count| count.load(Ordering::SeqCst))
}

pub(crate) struct FinishedProcess {
    pub status: Option<ExitStatus>,
    pub cancelled: bool,
    pub stderr: String,
    pub wait_error: Option<std::io::Error>,
}

/// Owns a child process and kills its whole tree when dropped, unless the caller already reaped it.
///
/// Provider turns keep one of these while streaming. A panic, a dropped receiver or an early return
/// must not leave a CLI agent editing the workspace after the request is gone.
#[derive(Debug)]
pub(crate) struct AbortHandle {
    child: Option<Child>,
}

impl AbortHandle {
    fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    fn get_mut(&mut self) -> &mut Child {
        // The child is present until `take`/reap; no other code can remove it behind `&mut self`.
        match self.child.as_mut() {
            Some(child) => child,
            None => unreachable!("abort handle child already reaped"),
        }
    }

    fn take(&mut self) -> Option<Child> {
        self.child.take()
    }

    /// Kill the child's tree and reap it; a no-op once the child was reaped.
    fn reap(&mut self) {
        if let Some(mut child) = self.child.take() {
            kill_child_tree(&mut child);
            let _ = child.wait();
        }
    }
}

impl std::ops::Deref for AbortHandle {
    type Target = Child;

    fn deref(&self) -> &Self::Target {
        match self.child.as_ref() {
            Some(child) => child,
            None => unreachable!("abort handle child already reaped"),
        }
    }
}

impl std::ops::DerefMut for AbortHandle {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.get_mut()
    }
}

impl Drop for AbortHandle {
    fn drop(&mut self) {
        self.reap();
    }
}

pub(crate) struct StreamingChild {
    child: AbortHandle,
    rx: Receiver<String>,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<String>>,
    /// Prompt writer, when a prompt was given.
    stdin: Option<JoinHandle<()>>,
}

/// Kill what is left in the process group of a child that has already exited.
#[cfg(unix)]
pub(crate) fn kill_process_group(pid: u32) {
    if let Ok(pgid) = i32::try_from(pid) {
        lumen_common::proc::kill_groups(&[pgid]);
    }
}

#[cfg(not(unix))]
pub(crate) fn kill_process_group(_pid: u32) {}

/// Kill the child and every process it started, including orphans and jobs that left its group.
pub(crate) fn kill_child_tree(child: &mut Child) {
    lumen_common::proc::kill_tree(child);
}

impl StreamingChild {
    /// Spawn a command with piped stdio and optional stdin prompt, streaming stdout lines.
    /// Readers start before the prompt is written so large prompts cannot deadlock on full pipes.
    pub(crate) fn spawn(mut cmd: Command, prompt: Option<&str>) -> Result<Self, ProviderError> {
        lumen_common::proc::apply_cwd_env(&mut cmd);
        lumen_common::proc::withhold_lumen_secrets(&mut cmd);
        lumen_common::host::isolate(&mut cmd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().map_err(|source| ProviderError::Io {
            context: "failed to spawn process",
            source,
        })?;
        let stdin = child.stdin.take();
        let Some(stdout) = child.stdout.take() else {
            kill_child_tree(&mut child);
            let _ = child.wait();
            return Err(ProviderError::Other(
                "process stdout was not piped".to_string(),
            ));
        };
        let Some(stderr) = child.stderr.take() else {
            kill_child_tree(&mut child);
            let _ = child.wait();
            return Err(ProviderError::Other(
                "process stderr was not piped".to_string(),
            ));
        };
        let (tx, rx) = mpsc::sync_channel::<String>(LINE_QUEUE);
        let reader = spawn_counted(move || {
            for_each_line(stdout, MAX_LINE_BYTES, |line| tx.send(line).is_ok());
        });
        let stderr_handle = spawn_counted(move || read_capped(stderr, STDERR_LIMIT));
        let stdin_handle = match (stdin, prompt) {
            (Some(mut stdin), Some(text)) => {
                let owned = text.to_owned();
                Some(spawn_counted(move || {
                    let _ = stdin.write_all(owned.as_bytes());
                }))
            }
            _ => None,
        };
        Ok(Self {
            child: AbortHandle::new(child),
            rx,
            reader: Some(reader),
            stderr: Some(stderr_handle),
            stdin: stdin_handle,
        })
    }

    /// Pump stdout lines until exit or cancellation. `on_line` is called for every line.
    pub(crate) fn wait(
        mut self,
        cancel: &AtomicBool,
        mut on_line: impl FnMut(&str),
    ) -> FinishedProcess {
        let mut cancelled = false;
        let mut wait_error: Option<std::io::Error> = None;
        let pid = self.child.id();
        let mut stdout_open = true;
        let status: Option<ExitStatus> = loop {
            // Block on the line channel so output is delivered the moment it
            // arrives; the timeout bounds cancel and exit-detection latency.
            // Once the reader hit EOF the channel is closed and would return
            // immediately, so fall back to a short sleep between polls.
            if stdout_open {
                match self.rx.recv_timeout(PUMP_INTERVAL) {
                    Ok(line) => {
                        on_line(&line);
                        while let Ok(line) = self.rx.try_recv() {
                            on_line(&line);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => stdout_open = false,
                }
            } else {
                thread::sleep(Duration::from_millis(10));
            }
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                kill_child_tree(self.child.get_mut());
                break self.wait_for_exit(Duration::from_secs(2));
            }
            match self.child.try_wait() {
                Ok(Some(done)) => break Some(done),
                Ok(None) => {}
                Err(err) => {
                    wait_error = Some(err);
                    kill_child_tree(self.child.get_mut());
                    break self.child.wait().ok();
                }
            }
        };
        // Clean up lingering descendants so pipe readers can close. Drain the queue while the
        // reader finishes so a full queue cannot park it past the join deadline.
        kill_process_group(pid);
        join_unit(self.stdin.take(), THREAD_JOIN);
        if let Some(handle) = self.reader.take() {
            join_reader(handle, &self.rx, Duration::from_millis(700), &mut on_line);
        } else {
            while let Ok(line) = self.rx.try_recv() {
                on_line(&line);
            }
        }
        let stderr = join_string(self.stderr.take(), Duration::from_millis(500));
        // The child was reaped (or killed) above: do not let `AbortHandle::drop` signal a
        // possibly recycled process group after this function returns.
        let _ = self.child.take();
        FinishedProcess {
            status,
            cancelled,
            stderr,
            wait_error,
        }
    }

    fn wait_for_exit(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for StreamingChild {
    fn drop(&mut self) {
        // Dropping a stream early (a panic, a canceled turn) must reap the process tree and wait
        // for the pipe threads it closes, not leave them behind.
        self.child.reap();
        join_unit(self.stdin.take(), THREAD_JOIN);
        if let Some(handle) = self.reader.take() {
            join_reader(handle, &self.rx, THREAD_JOIN, &mut |_| {});
        }
        let _ = join_string(self.stderr.take(), THREAD_JOIN);
    }
}

/// Wait for the stdout reader, draining its queue so a full channel cannot park it.
fn join_reader(
    handle: JoinHandle<()>,
    rx: &Receiver<String>,
    grace: Duration,
    on_line: &mut dyn FnMut(&str),
) {
    let deadline = Instant::now() + grace;
    while !handle.is_finished() && Instant::now() < deadline {
        while let Ok(line) = rx.try_recv() {
            on_line(&line);
        }
        thread::sleep(Duration::from_millis(2));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
    while let Ok(line) = rx.try_recv() {
        on_line(&line);
    }
}

fn join_unit(handle: Option<JoinHandle<()>>, timeout: Duration) {
    let Some(handle) = handle else {
        return;
    };
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

fn join_string(handle: Option<JoinHandle<String>>, timeout: Duration) -> String {
    let Some(handle) = handle else {
        return String::new();
    };
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        handle.join().unwrap_or_default()
    } else {
        String::new()
    }
}

/// Read `reader` to EOF, keeping at most `limit` bytes (as lossy UTF-8).
///
/// The excess is drained and dropped: stopping early would close the pipe (SIGPIPE) or leave
/// the child blocked on a full pipe until its timeout.
pub(crate) fn read_capped(mut reader: impl Read, limit: usize) -> String {
    let mut kept: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(read) = reader.read(&mut chunk) {
        if read == 0 {
            break;
        }
        let room = limit.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..read.min(room)]);
    }
    truncate_bytes(&String::from_utf8_lossy(&kept), limit)
}

/// Like [`read_capped`], but past `limit` bytes it keeps the first quarter and the last three
/// quarters and says how much it dropped: a failing build reports at the end.
pub(crate) struct Ends {
    head_room: usize,
    tail_room: usize,
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    omitted: usize,
}

impl Ends {
    pub(crate) fn new(limit: usize) -> Self {
        let head_room = limit / 4;
        Self {
            head_room,
            tail_room: limit - head_room,
            head: Vec::new(),
            tail: std::collections::VecDeque::new(),
            omitted: 0,
        }
    }

    pub(crate) fn push(&mut self, chunk: &[u8]) {
        let room = self
            .head_room
            .saturating_sub(self.head.len())
            .min(chunk.len());
        self.head.extend_from_slice(&chunk[..room]);
        self.tail.extend(&chunk[room..]);
        let excess = self.tail.len().saturating_sub(self.tail_room);
        self.omitted += excess;
        self.tail.drain(..excess);
    }

    pub(crate) fn text(&self) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        if self.omitted == 0 {
            let whole = [self.head.as_slice(), &tail].concat();
            return String::from_utf8_lossy(&whole).into_owned();
        }
        // Start the tail on a character.
        let start = tail
            .iter()
            .position(|byte| byte & 0xC0 != 0x80)
            .unwrap_or(0);
        format!(
            "{}\n… [{} bytes omitted] …\n{}",
            String::from_utf8_lossy(&self.head).trim_end_matches('\u{fffd}'),
            self.omitted + start,
            String::from_utf8_lossy(&tail[start..])
        )
    }
}

/// Consume the rest of an overlong line without buffering it.
fn discard_line(reader: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(());
        }
        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            reader.consume(position + 1);
            return Ok(());
        }
        let len = available.len();
        reader.consume(len);
    }
}

/// Read newline-terminated lines as lossy UTF-8, cutting any line at `max_line` bytes
/// (the rest of that line is skipped). Returns when the stream ends or `on_line` says stop.
fn for_each_line(reader: impl Read, max_line: usize, mut on_line: impl FnMut(String) -> bool) {
    let mut reader = BufReader::new(reader);
    let mut line: Vec<u8> = Vec::new();
    loop {
        line.clear();
        // Bounded read: take at most max_line bytes of this line, discard the remainder.
        let mut limited = (&mut reader).take(max_line as u64);
        match limited.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.last() != Some(&b'\n')
            && line.len() >= max_line
            && discard_line(&mut reader).is_err()
        {
            return;
        }
        let text = String::from_utf8_lossy(&line);
        if !on_line(text.trim_end_matches(['\r', '\n']).to_string()) {
            return;
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a failed unwrap is a failed test"
)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn emitter(lines: u32, interval_ms: u32) -> Command {
        let mut cmd = lumen_common::proc::command("perl");
        cmd.arg("-MTime::HiRes=time,sleep").arg("-e").arg(format!(
            "$|=1; for (1..{lines}) {{ printf \"%.6f\\n\", time; sleep({}); }}",
            f64::from(interval_ms) / 1000.0
        ));
        cmd
    }

    fn now() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    #[test]
    fn streams_every_line_and_reports_exit() {
        let child = StreamingChild::spawn(emitter(5, 5), None).unwrap();
        let cancel = AtomicBool::new(false);
        let mut seen = 0;
        let done = child.wait(&cancel, |_| seen += 1);
        assert_eq!(seen, 5);
        assert!(done.status.is_some_and(|status| status.success()));
        assert!(!done.cancelled);
    }

    #[test]
    fn cancel_kills_a_silent_child_promptly() {
        let mut cmd = lumen_common::proc::command("sleep");
        cmd.arg("600");
        let child = StreamingChild::spawn(cmd, None).unwrap();
        let cancel = AtomicBool::new(true);
        // Ten minutes of sleep: `wait` returning at all proves the cancel killed and reaped the child.
        let done = child.wait(&cancel, |_| {});
        assert!(done.cancelled);
    }

    /// Mean delay between a line being written by the child and `on_line`
    /// seeing it: `cargo test -p lumen-provider stream_latency -- --ignored --nocapture`.
    #[test]
    #[ignore = "manual benchmark"]
    fn stream_latency() {
        let child = StreamingChild::spawn(emitter(60, 17), None).unwrap();
        let cancel = AtomicBool::new(false);
        let mut delays = Vec::new();
        child.wait(&cancel, |line| {
            if let Ok(sent) = line.parse::<f64>() {
                delays.push((now() - sent) * 1000.0);
            }
        });
        let mean = delays.iter().sum::<f64>() / delays.len().max(1) as f64;
        let max = delays.iter().cloned().fold(0.0, f64::max);
        println!(
            "lines={} mean_latency_ms={mean:.2} max_ms={max:.2}",
            delays.len()
        );
    }

    #[test]
    fn invalid_utf8_does_not_end_the_stream() {
        let mut lines = Vec::new();
        for_each_line(&b"one\n\xff\xfebad\ntwo\r\n"[..], 1024, |line| {
            lines.push(line);
            true
        });
        assert_eq!(lines, ["one", "\u{fffd}\u{fffd}bad", "two"]);
    }

    #[test]
    fn overlong_line_is_cut_and_the_next_line_survives() {
        let mut input = vec![b'a'; 10_000];
        input.extend_from_slice(b"\nnext\n");
        let mut lines = Vec::new();
        for_each_line(&input[..], 100, |line| {
            lines.push(line);
            true
        });
        assert_eq!(lines, ["a".repeat(100), "next".to_string()]);
    }

    #[test]
    fn a_long_stream_keeps_both_ends_and_counts_the_rest() {
        let mut data = b"first\n".to_vec();
        data.extend("é".repeat(10_000).bytes());
        data.extend_from_slice(b"\nerror: X");
        let ends = |bytes: &[u8], limit: usize| {
            let mut ends = Ends::new(limit);
            ends.push(bytes);
            ends.text()
        };
        let text = ends(&data[..], 101);
        assert!(text.starts_with("first\n"), "{text}");
        assert!(text.ends_with("error: X"), "{text}");
        assert!(text.contains("bytes omitted"));
        assert!(!text.contains('\u{fffd}'), "{text}");
        assert_eq!(ends(b"short", 100), "short");
    }

    #[test]
    fn read_capped_keeps_the_head_and_drains_the_rest() {
        let data = vec![b'x'; 100_000];
        assert_eq!(read_capped(&data[..], 10), "x".repeat(10));
    }
}

#[cfg(test)]
mod abort_tests {
    use super::*;

    fn spawn_sleep() -> AbortHandle {
        let mut cmd = lumen_common::proc::command("sleep");
        cmd.arg("600");
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        AbortHandle::new(
            cmd.spawn()
                .unwrap_or_else(|err| panic!("spawn sleep: {err}")),
        )
    }

    #[test]
    fn dropping_an_abort_handle_kills_and_reaps_the_child() {
        let handle = spawn_sleep();
        let id = handle.id();
        drop(handle);
        // `kill -0` succeeds for a zombie too; the handle's `wait` must have reaped it.
        #[cfg(unix)]
        {
            let alive = lumen_common::proc::command("kill")
                .args(["-0", &id.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            assert!(!alive, "child {id} survived dropping its AbortHandle");
        }
        #[cfg(not(unix))]
        let _ = id;
    }

    #[cfg(unix)]
    #[test]
    fn dropping_a_streaming_child_does_not_leak_the_process() {
        let mut cmd = lumen_common::proc::command("sleep");
        cmd.arg("600");
        let child = StreamingChild::spawn(cmd, None).unwrap_or_else(|err| panic!("{err}"));
        let id = child.child.id();
        drop(child);
        let alive = lumen_common::proc::command("kill")
            .args(["-0", &id.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        assert!(!alive, "child {id} survived dropping its StreamingChild");
    }
    #[cfg(unix)]
    #[test]
    fn many_short_lived_streams_return_helper_threads_to_baseline() {
        let baseline = active_threads();
        for _ in 0..100 {
            let mut cmd = lumen_common::proc::command("/bin/sh");
            cmd.args(["-c", "printf 'line\\n'"]);
            let child =
                StreamingChild::spawn(cmd, Some("prompt")).unwrap_or_else(|err| panic!("{err}"));
            let cancel = AtomicBool::new(false);
            let done = child.wait(&cancel, |_| {});
            assert!(done.status.is_some_and(|status| status.success()));
            assert_eq!(active_threads(), baseline, "helper threads leaked");
        }
    }

    #[cfg(unix)]
    #[test]
    fn dropping_a_silent_child_reaps_it_and_its_threads() {
        let baseline = active_threads();
        for _ in 0..20 {
            let mut cmd = lumen_common::proc::command("sleep");
            cmd.arg("600");
            let child = StreamingChild::spawn(cmd, Some(&"x".repeat(1024 * 1024)))
                .unwrap_or_else(|err| panic!("{err}"));
            let id = child.child.id();
            drop(child);
            let alive = lumen_common::proc::command("kill")
                .args(["-0", &id.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            assert!(!alive, "child {id} survived drop");
            assert_eq!(
                active_threads(),
                baseline,
                "helper threads outlived the stream"
            );
        }
    }
}
