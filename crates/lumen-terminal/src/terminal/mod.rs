//! Persistent PTY terminal session: portable-pty for the process, `alacritty_terminal` for the
//! screen.
//!
//! Three threads per terminal, none of them the UI thread:
//! - the reader parses PTY output into the screen under a fair lock and answers the program's
//!   queries (device attributes, cursor position, colour requests);
//! - the writer drains a channel into the PTY, so a paste into a program that is not reading
//!   never blocks a frame;
//! - the UI thread only locks the screen to take a [`Snapshot`], so a flood of output
//!   (`yes`) costs a frame the same as an idle terminal.
//!
//! Closing a terminal tab ends its shell (see `lumen-state`): [`TerminalSession::kill`] stops the
//! shell, its descendants and the jobs it started, and `Drop` reaps it. There is no detached
//! "persisted session" mode; the scrollback is snapshotted to disk instead.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, WindowSize};
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::vte::ansi::Rgb;

mod agent_keys;
mod cells;
mod cwd;
#[cfg(any(unix, windows))]
pub mod deferred;
mod emulator;
mod find;
mod images;
mod input;
mod marks;
mod palette;
mod predict;
mod program_status;
pub(crate) mod remote;
#[cfg(any(unix, windows, test))]
mod replay;
mod search;
pub mod shell;
mod sixel;
#[cfg(unix)]
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_corpus;
#[cfg(test)]
mod tests_images;
#[cfg(unix)]
#[cfg(test)]
mod tests_predict;
#[cfg(unix)]
#[cfg(test)]
mod tests_programs;
#[cfg(test)]
mod tests_replay;
#[cfg(unix)]
#[cfg(test)]
mod tests_round25;
#[cfg(test)]
mod tests_round29;
#[cfg(unix)]
#[cfg(test)]
mod tests_shell_integration;
#[cfg(unix)]
#[cfg(test)]
mod tests_shell_state;
pub mod theme_library;

pub use agent_keys::{AgentKeys, KeyHost};
pub use cells::{
    DefaultColors, Highlight, RenderOptions, Rgb8, TerminalCell, Underline, indexed_rgb, text_cells,
};
pub use cwd::process_cwd;
pub use emulator::{
    CursorShape, CursorView, ExitBadge, Overlay, PlacedImage, SCROLLBACK_BYTES, SelectKind,
    Snapshot, history_lines_for,
};
pub use find::{FindOptions, InvalidPattern};
pub use images::{ImageFormat, InlineImage};
pub use input::{
    InputModes, Key, Mods, MouseAction, MouseButton, MouseEncoding, MouseEvent, MouseMode,
    NamedKey, encode_key, encode_mouse, encode_paste, quote_path, sanitize_paste,
};
pub use marks::{MarkKind, ShellCommand, ShellEvent};
pub use palette::{TerminalColors, TerminalPalette};
pub use predict::{PredictMode, PredictStyle};
pub use program_status::{
    BlockedKind, Osc7501Scanner, PROGRAM_STATUS_MAX_BODY_BYTES, PROGRAM_STATUS_OSC_PREFIX,
    PROGRAM_STATUS_QUERY_REPLY, ProgramState, ProgramStatusEvent, ProgramStatusMessage,
    ProgramStatusReport, ReportedState, parse_program_status_body,
};
pub use search::{MatchSegment, TerminalLink, TerminalMatch, TerminalSpan};

use emulator::Emulator;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

const MIN_ROWS: u16 = 6;
const MAX_ROWS: u16 = 80;
const MIN_COLS: u16 = 30;
const MAX_COLS: u16 = 240;
/// Bytes read from the PTY per `read`, parsed under one lock hold (~0.2 ms at parser speed).
const READ_CHUNK: usize = 64 * 1024;
/// A shell that exited while a job it left behind keeps the PTY open: the terminal counts as
/// exited once the output has been quiet this long.
const EXIT_GRACE: Duration = Duration::from_millis(250);
/// Clipboard text a program may store through OSC 52 in one go, and how many are queued.
const MAX_CLIPBOARD_BYTES: usize = 1 << 20;
const MAX_CLIPBOARD_QUEUE: usize = 4;
/// Pixel size reported for a cell (`CSI 14 t` / `CSI 16 t`).
const CELL_PX: (u16, u16) = (8, 19);

/// Session options chosen by the user: history rows and palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalConfig {
    /// History rows kept above the screen (`None`: the memory-bounded default).
    pub scrollback: Option<usize>,
    pub palette: TerminalPalette,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            scrollback: None,
            palette: TerminalPalette::Midnight,
        }
    }
}

/// Clamp a requested grid to the supported range.
fn clamp_grid(rows: u16, cols: u16) -> (u16, u16) {
    (
        rows.clamp(MIN_ROWS, MAX_ROWS),
        cols.clamp(MIN_COLS, MAX_COLS),
    )
}

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: cols * CELL_PX.0,
        pixel_height: rows * CELL_PX.1,
    }
}

/// Kill and reap a child whose session setup failed half-way.
fn abort_spawn(child: &mut (dyn Child + Send + Sync)) {
    let _ = child.kill();
    let _ = child.wait();
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// State shared by the UI thread and the PTY reader.
struct Shared {
    emu: FairMutex<Emulator>,
    /// Bumped after every change to the screen; [`TerminalSession::poll`] compares it.
    generation: AtomicU64,
    /// The reader saw end-of-file: the shell and everything that held the PTY are gone.
    eof: AtomicBool,
    title: Mutex<Option<String>>,
    /// Directory the shell reported (`OSC 7`).
    cwd: Mutex<Option<String>>,
    /// Every byte read from the PTY is copied here (set by a terminal daemon while a client is
    /// attached). Bounded: a full queue pauses the reader. See [`replay`].
    tap: Mutex<Option<SyncSender<Vec<u8>>>>,
    clipboard: Mutex<Vec<String>>,
    bells: AtomicU32,
    colors: Mutex<DefaultColors>,
    /// Resolved colour scheme for indexed colours and defaults.
    palette: Mutex<TerminalColors>,
    /// Set when the session is dropped: the writer thread exits even while the reader is
    /// still blocked on a slave held open by an escaped process.
    closing: AtomicBool,
}

impl Shared {
    fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// Act on what the emulation asked for while parsing: replies go to the PTY, the rest is
    /// kept for the UI.
    fn handle_events(&self, emu: &mut Emulator, replies: &Sender<Vec<u8>>) {
        for event in emu.take_events() {
            match event {
                Event::PtyWrite(text) => {
                    let _ = replies.send(text.into_bytes());
                }
                Event::ColorRequest(slot, format) => {
                    let defaults = *lock(&self.colors);
                    let overridden = (slot < alacritty_terminal::term::color::COUNT)
                        .then(|| emu.term.colors()[slot])
                        .flatten();
                    let palette = *lock(&self.palette);
                    let rgb = overridden.unwrap_or_else(|| {
                        let (r, g, b) = match slot {
                            256 => defaults.foreground,
                            257 => defaults.background,
                            other if other < 16 => palette.ansi[other],
                            other => u8::try_from(other).map_or(defaults.foreground, indexed_rgb),
                        };
                        Rgb { r, g, b }
                    });
                    let _ = replies.send(format(rgb).into_bytes());
                }
                Event::TextAreaSizeRequest(format) => {
                    let size = WindowSize {
                        num_lines: emu.rows(),
                        num_cols: emu.cols(),
                        cell_width: CELL_PX.0,
                        cell_height: CELL_PX.1,
                    };
                    let _ = replies.send(format(size).into_bytes());
                }
                Event::Title(title) => *lock(&self.title) = Some(title),
                Event::ResetTitle => *lock(&self.title) = None,
                Event::Bell => {
                    self.bells.fetch_add(1, Ordering::Relaxed);
                }
                Event::ClipboardStore(_, text) => {
                    let mut queue = lock(&self.clipboard);
                    if text.len() <= MAX_CLIPBOARD_BYTES && queue.len() < MAX_CLIPBOARD_QUEUE {
                        queue.push(text);
                    }
                }
                // Programs may not read the clipboard (OSC 52 is copy-only), and the rest is
                // for windows we do not have.
                _ => {}
            }
        }
    }
}

/// How a shell ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: u32,
    /// Name of the signal that killed it, when it did not exit by itself.
    pub signal: Option<String>,
}

impl ExitInfo {
    /// `exited with code 2`, `killed by Killed`, `exited`.
    pub fn describe(&self) -> String {
        match (&self.signal, self.code) {
            (Some(signal), _) => format!("killed by {signal}"),
            (None, 0) => "exited".to_owned(),
            (None, code) => format!("exited with code {code}"),
        }
    }
}

/// What a wheel turn did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelEffect {
    /// The view moved through the history.
    Scrolled,
    /// The program got it (mouse report or arrow keys).
    Sent,
    /// Nothing to do (already at the end of the history).
    None,
}

/// The pieces of an open PTY session: local ones from `openpty`, or stand-ins for a session
/// a terminal daemon owns.
pub(crate) struct Parts {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    remote: Option<Arc<remote::RemoteLink>>,
    title: Option<String>,
    cwd: Option<String>,
    /// Set for a session that resolves itself later, see [`deferred`].
    #[cfg(any(unix, windows))]
    deferred: Option<Arc<deferred::Slot>>,
}

pub struct TerminalSession {
    shared: Arc<Shared>,
    master: Box<dyn MasterPty + Send>,
    /// Set when a terminal daemon owns the PTY: closing the pane detaches, [`Self::kill`] ends it.
    remote: Option<Arc<remote::RemoteLink>>,
    #[cfg(any(unix, windows))]
    deferred: Option<Arc<deferred::Slot>>,
    /// Keystrokes and pastes for the writer thread; dropped last so it can end.
    input: Option<Sender<Vec<u8>>>,
    child: Box<dyn Child + Send + Sync>,
    /// Blocking PTY reader; ends at EOF once the shell tree is gone. Joined (bounded) on drop.
    reader: Option<JoinHandle<()>>,
    /// PTY writer thread; ends when the input queue closes or the session drops. Joined on drop.
    writer: Option<JoinHandle<()>>,
    rows: u16,
    cols: u16,
    seen: u64,
    pub exited: bool,
    exit: Option<ExitInfo>,
    reaped_at: Option<Instant>,
    /// When [`Self::poll`] last saw new output.
    last_output: Instant,
    /// [`Self::kill`] already ran.
    killed: bool,
    /// The shell has been observed owning its own foreground process group at least once. Until
    /// then a transient startup child must not read as a running foreground job.
    foreground_ready: AtomicBool,
    /// Predictive local echo (only active for a terminal marked remote).
    predict: predict::Predictor,
}

// The PTY master, child and screen model are trait objects or locked state without `Debug`; the
// useful identity of a session is its size and lifecycle.
impl std::fmt::Debug for TerminalSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalSession")
            .field("rows", &self.rows)
            .field("cols", &self.cols)
            .field("exited", &self.exited)
            .field("exit", &self.exit)
            .finish_non_exhaustive()
    }
}

/// On Windows, a workspace inside a WSL distro (`\\wsl.localhost\<distro>\...`) opens that
/// distro's shell in the matching Linux directory; anywhere else the normal shell runs.
fn wsl_shell(cwd: &Path) -> Option<(String, Vec<String>)> {
    if !cfg!(windows) {
        return None;
    }
    let mut argv = lumen_core::wsl::shell_launch(cwd.to_str()?)?.into_iter();
    let program = argv.next()?;
    Some((program, argv.collect()))
}

/// Where the `wsl.exe` process itself starts: a UNC directory cannot be a process directory.
fn wsl_host_dir() -> std::path::PathBuf {
    std::env::temp_dir()
}

/// The pane's variables on top of the inherited ones. A shell keeps the user's environment but
/// not Lumen's own credentials, those an outer Lumen put into this process included, so a pane
/// holds the hook token it was handed and no other. The shell's startup files may set them again.
fn set_pane_env(cmd: &mut CommandBuilder, env: &[(&str, &str)]) {
    for name in lumen_core::proc::INJECTED_SECRET_VARS
        .into_iter()
        .chain(lumen_core::proc::APP_SECRET_VARS)
    {
        cmd.env_remove(name);
    }
    for (key, value) in env {
        cmd.env(key, value);
    }
}

/// Open a local PTY running `program`.
fn local_parts(
    cwd: &Path,
    program: &str,
    args: &[&str],
    inherited: &[(OsString, OsString)],
    env: &[(&str, &str)],
    rows: u16,
    cols: u16,
) -> Result<Parts, String> {
    // portable-pty reports a missing cwd only inside the child, which then
    // exits at once and leaves a dead pane behind.
    if !cwd.is_dir() {
        return Err(format!("working directory not found: {}", cwd.display()));
    }
    let pair = native_pty_system()
        .openpty(pty_size(rows, cols))
        .map_err(|err| format!("openpty failed: {err}"))?;
    #[expect(
        clippy::disallowed_methods,
        reason = "the one PTY builder; it gets the login shell's variables below"
    )]
    let mut cmd = CommandBuilder::new(lumen_core::host::program(program));
    for name in lumen_core::proc::login_env::withheld() {
        cmd.env_remove(name);
    }
    for (name, value) in lumen_core::proc::login_env::overlay_vars() {
        cmd.env(name, value);
    }
    for (name, value) in inherited {
        cmd.env(name, value);
    }
    cmd.args(args);
    cmd.cwd(cwd);
    if let Some(home) = lumen_core::host::child_home() {
        cmd.env("HOME", home);
    }
    set_pane_env(&mut cmd, env);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Lumen");
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|err| format!("spawn shell failed: {err}"))?;
    drop(pair.slave);
    let reader = pair.master.try_clone_reader().map_err(|err| {
        abort_spawn(child.as_mut());
        format!("pty reader failed: {err}")
    })?;
    let writer = pair.master.take_writer().map_err(|err| {
        abort_spawn(child.as_mut());
        format!("pty writer failed: {err}")
    })?;
    Ok(Parts {
        master: pair.master,
        child,
        reader,
        writer,
        remote: None,
        title: None,
        cwd: None,
        #[cfg(any(unix, windows))]
        deferred: None,
    })
}

impl TerminalSession {
    /// Spawn the user's default shell in `cwd` (see [`shell`] for the resolution rules).
    pub fn spawn_shell(cwd: &Path, rows: u16, cols: u16) -> Result<Self, String> {
        Self::spawn_shell_with(cwd, rows, cols, TerminalConfig::default())
    }

    /// Spawn the default shell with the chosen history length and palette.
    pub fn spawn_shell_with(
        cwd: &Path,
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        if let Some((program, args)) = wsl_shell(cwd) {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            return Self::spawn_with_args_config(
                &wsl_host_dir(),
                &program,
                &args,
                rows,
                cols,
                config,
            );
        }
        let choice = shell::default_shell();
        let args: &[&str] = if choice.login { &["-l"] } else { &[] };
        Self::spawn_with_args_config(cwd, &choice.program, args, rows, cols, config)
    }

    pub fn spawn_program(cwd: &Path, program: &str, rows: u16, cols: u16) -> Result<Self, String> {
        Self::spawn_with_args(cwd, program, &[], rows, cols)
    }

    /// Run `program args` on a PTY (used for tests and for non-shell tools).
    pub fn spawn_with_args(
        cwd: &Path,
        program: &str,
        args: &[&str],
        rows: u16,
        cols: u16,
    ) -> Result<Self, String> {
        Self::spawn_with_env(cwd, program, args, &[], rows, cols)
    }

    /// Spawn the default shell with extra environment variables and session options.
    pub fn spawn_shell_with_env_config(
        cwd: &Path,
        rows: u16,
        cols: u16,
        env: &[(&str, &str)],
        config: TerminalConfig,
    ) -> Result<Self, String> {
        if let Some((program, args)) = wsl_shell(cwd) {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            return Self::spawn_with_env_config(
                &wsl_host_dir(),
                &program,
                &args,
                env,
                rows,
                cols,
                config,
            );
        }
        let choice = shell::default_shell();
        let args: &[&str] = if choice.login { &["-l"] } else { &[] };
        Self::spawn_with_env_config(cwd, &choice.program, args, env, rows, cols, config)
    }

    /// [`Self::spawn_with_args`] with session options.
    pub fn spawn_with_args_config(
        cwd: &Path,
        program: &str,
        args: &[&str],
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        Self::spawn_with_env_config(cwd, program, args, &[], rows, cols, config)
    }

    /// [`Self::spawn_with_args`] with extra environment variables for the program (they win
    /// over the inherited ones, not over `TERM`, `COLORTERM` and `TERM_PROGRAM`).
    pub fn spawn_with_env(
        cwd: &Path,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        rows: u16,
        cols: u16,
    ) -> Result<Self, String> {
        Self::spawn_with_env_config(
            cwd,
            program,
            args,
            env,
            rows,
            cols,
            TerminalConfig::default(),
        )
    }

    /// [`Self::spawn_with_env`] with the preferred scrollback and palette.
    pub fn spawn_with_env_config(
        cwd: &Path,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        Self::spawn_inheriting(cwd, program, args, &[], env, rows, cols, config)
    }

    /// [`Self::spawn_with_env_config`] with `inherited` variables that need not be Unicode,
    /// set before `env`: the terminal daemon's copy of the app's environment.
    #[expect(
        clippy::too_many_arguments,
        reason = "the public spawn arguments and one more"
    )]
    pub(crate) fn spawn_inheriting(
        cwd: &Path,
        program: &str,
        args: &[&str],
        inherited: &[(OsString, OsString)],
        env: &[(&str, &str)],
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        let (rows, cols) = clamp_grid(rows, cols);
        Self::assemble(
            local_parts(cwd, program, args, inherited, env, rows, cols)?,
            rows,
            cols,
            config,
        )
    }

    /// Wire the reader and writer threads and the screen model around an open PTY (local or
    /// held by a terminal daemon).
    fn assemble(
        parts: Parts,
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        let Parts {
            master,
            mut child,
            mut reader,
            mut writer,
            remote,
            title,
            cwd,
            #[cfg(any(unix, windows))]
            deferred,
        } = parts;
        let shared = Arc::new(Shared {
            emu: FairMutex::new(Emulator::new_with_scrollback(rows, cols, config.scrollback)),
            generation: AtomicU64::new(1),
            eof: AtomicBool::new(false),
            title: Mutex::new(title),
            cwd: Mutex::new(cwd),
            tap: Mutex::new(None),
            clipboard: Mutex::new(Vec::new()),
            bells: AtomicU32::new(0),
            colors: Mutex::new(DefaultColors::DARK),
            palette: Mutex::new(config.palette.colors()),
            closing: AtomicBool::new(false),
        });
        if config.palette != TerminalPalette::Midnight {
            shared.emu.lock().set_colors(config.palette.colors());
        }
        let (input, to_pty) = mpsc::channel::<Vec<u8>>();
        let writer_shared = Arc::clone(&shared);
        let writer_thread = thread::Builder::new()
            .name("lumen-pty-writer".into())
            .spawn(move || {
                // Blocks while idle. `Drop` sets the close flag and then sends an empty
                // message to wake it, so bytes queued before the close are still written.
                while let Ok(bytes) = to_pty.recv() {
                    if bytes.is_empty() {
                        if writer_shared.closing.load(Ordering::Acquire) {
                            break;
                        }
                        continue;
                    }
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|err| {
                abort_spawn(child.as_mut());
                format!("pty writer thread failed: {err}")
            })?;
        let reader_shared = Arc::clone(&shared);
        // A daemon's screen model answers the program's queries; a second answer from the
        // attached side would reach the program twice.
        let replies = if remote.is_some() {
            mpsc::channel::<Vec<u8>>().0
        } else {
            input.clone()
        };
        #[cfg(any(unix, windows))]
        let late = deferred.clone();
        let sink = mpsc::channel::<Vec<u8>>().0;
        let reader_thread = match thread::Builder::new()
            .name("lumen-pty-reader".into())
            .spawn(move || {
                let mut buffer = vec![0u8; READ_CHUNK];
                let mut cwd_scanner = cwd::CwdScanner::new();
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => {
                            #[cfg(any(unix, windows))]
                            if let Some(slot) = &late {
                                let (title, cwd) = slot.meta();
                                if let Some(title) = title {
                                    *lock(&reader_shared.title) = Some(title);
                                }
                                if let Some(cwd) = cwd {
                                    *lock(&reader_shared.cwd) = Some(cwd);
                                }
                            }
                            #[cfg(any(unix, windows))]
                            let muted = late
                                .as_ref()
                                .is_some_and(|slot| slot.is_remote.load(Ordering::Acquire));
                            #[cfg(not(any(unix, windows)))]
                            let muted = false;
                            if let Some(path) = cwd_scanner.feed(&buffer[..n]) {
                                *lock(&reader_shared.cwd) = Some(path);
                            }
                            // The tap is read under the emulator lock: a client attaching after
                            // it has these bytes in its replay and must not get them again.
                            let tap = {
                                let mut emu = reader_shared.emu.lock();
                                emu.feed(&buffer[..n]);
                                reader_shared
                                    .handle_events(&mut emu, if muted { &sink } else { &replies });
                                lock(&reader_shared.tap).clone()
                            };
                            reader_shared.changed();
                            // Waits while the client is behind, so the kernel holds the program
                            // back instead of the queue growing. Outside the lock, which the
                            // consumer's side takes. Fails only after the client left.
                            if let Some(tap) = tap {
                                let _ = tap.send(buffer[..n].to_vec());
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                reader_shared.eof.store(true, Ordering::Release);
                reader_shared.changed();
            }) {
            Ok(handle) => handle,
            Err(err) => {
                abort_spawn(child.as_mut());
                shared.closing.store(true, Ordering::Release);
                drop(input);
                let _ = lumen_core::jobs::join_within(writer_thread, WRITER_JOIN_LIMIT);
                return Err(format!("pty reader thread failed: {err}"));
            }
        };
        Ok(Self {
            shared,
            master,
            remote,
            #[cfg(any(unix, windows))]
            deferred,
            input: Some(input),
            child,
            reader: Some(reader_thread),
            writer: Some(writer_thread),
            rows,
            cols,
            seen: 0,
            exited: false,
            exit: None,
            reaped_at: None,
            last_output: Instant::now(),
            killed: false,
            foreground_ready: AtomicBool::new(false),
            predict: predict::Predictor::default(),
        })
    }

    /// Mark the terminal as running on a remote host (an `ssh` or `mosh` session). Only remote
    /// terminals predict typed text, see [`Self::set_prediction`].
    pub fn set_remote(&mut self, remote: bool) {
        self.predict.set_remote(remote);
    }

    /// Choose when typed text is drawn before the remote host echoes it, and how it is marked.
    pub fn set_prediction(&mut self, mode: PredictMode, style: PredictStyle) {
        self.predict.set_prediction(mode, style);
    }

    /// Cells of the real screen the predictor needs.
    fn predict_probe(&self) -> predict::Probe {
        self.emu().predict_probe()
    }

    fn emu(&self) -> impl std::ops::DerefMut<Target = Emulator> + '_ {
        self.shared.emu.lock()
    }

    /// Queue bytes for the program without touching the view (protocol replies, focus events).
    pub fn send(&self, bytes: &[u8]) {
        if let Some(input) = &self.input {
            let _ = input.send(bytes.to_vec());
        }
    }

    /// Typed input: the view returns to the live screen and a selection is dropped, as in
    /// every terminal.
    pub fn write(&mut self, bytes: &[u8]) {
        {
            let mut emu = self.emu();
            emu.scroll(Scroll::Bottom);
            emu.term.selection = None;
        }
        if self.predict.active() {
            let probe = self.predict_probe();
            self.predict.on_input(bytes, &probe, Instant::now());
        }
        self.send(bytes);
    }

    /// Paste `text`: sanitised, bracketed when the program asked for it, line breaks as CR
    /// otherwise.
    pub fn paste(&mut self, text: &str) {
        let bracketed = self.modes().bracketed_paste;
        self.write(&encode_paste(text, bracketed));
    }

    /// Tell a program that asked for focus reports (DECSET 1004) that the terminal gained or
    /// lost focus. True when something was sent.
    pub fn report_focus(&self, focused: bool) -> bool {
        if !self.modes().focus_events {
            return false;
        }
        self.send(if focused { b"\x1b[I" } else { b"\x1b[O" });
        true
    }

    /// Send a mouse report if the program asked for this kind of event. True when sent.
    pub fn report_mouse(&self, event: MouseEvent) -> bool {
        encode_mouse(event, &self.modes()).is_some_and(|bytes| {
            self.send(&bytes);
            true
        })
    }

    /// A wheel turn of `lines` (positive = towards older output) over cell (`row`, `col`).
    /// The program gets it when it reports the mouse (unless Shift is held) or, on the
    /// alternate screen, as arrow keys; otherwise the view scrolls through the history.
    pub fn wheel(&mut self, lines: i32, row: u16, col: u16, mods: Mods) -> WheelEffect {
        if lines == 0 {
            return WheelEffect::None;
        }
        let modes = self.modes();
        let steps = lines.unsigned_abs().min(20);
        if modes.reports_mouse() && !mods.shift {
            let button = if lines > 0 {
                MouseButton::WheelUp
            } else {
                MouseButton::WheelDown
            };
            let event = MouseEvent {
                button,
                action: MouseAction::Press,
                row,
                col,
                mods,
            };
            for _ in 0..steps {
                self.report_mouse(event);
            }
            return WheelEffect::Sent;
        }
        if modes.alt_screen && modes.alt_scroll && !mods.shift {
            let key = if lines > 0 {
                NamedKey::Up
            } else {
                NamedKey::Down
            };
            let bytes = encode_key(Key::Named(key), Mods::NONE, &modes);
            for _ in 0..steps {
                self.send(&bytes);
            }
            return WheelEffect::Sent;
        }
        let before = self.view_offset();
        self.scroll_view(lines);
        if self.view_offset() == before {
            WheelEffect::None
        } else {
            WheelEffect::Scrolled
        }
    }

    /// The size of one cell in pixels, used to reserve the rows an inline picture covers.
    pub fn set_cell_pixels(&mut self, width: f32, height: f32) {
        self.emu().set_cell_pixels(width, height);
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        let (rows, cols) = clamp_grid(rows, cols);
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        // Screen first, then the PTY: the program redraws for the new size on SIGWINCH.
        self.emu().resize(rows, cols);
        let _ = self.master.resize(pty_size(rows, cols));
        self.shared.changed();
    }

    /// Look for new output, an unfinished synchronized update and the shell's exit. True when
    /// the screen or the exit state changed since the last call.
    pub fn poll(&mut self) -> bool {
        if self.emu().flush_expired_sync() {
            self.shared.changed();
        }
        let generation = self.shared.generation.load(Ordering::Acquire);
        let mut changed = generation != self.seen;
        if changed {
            self.last_output = Instant::now();
        }
        self.seen = generation;
        if !self.foreground_ready.load(Ordering::Acquire) {
            // Latches readiness; the result itself is unused here.
            let _ = self.foreground_busy();
        }
        if self.exit.is_none() && self.reap() {
            changed = true;
        }
        if self.predict.has_pending() {
            let before = self.predict.pending_len();
            let probe = self.predict_probe();
            self.predict.reconcile(&probe, Instant::now());
            changed |= self.predict.pending_len() != before;
        }
        if !self.exited
            && self.exit.is_some()
            && (self.shared.eof.load(Ordering::Acquire)
                || self
                    .reaped_at
                    .is_some_and(|at| at.max(self.last_output).elapsed() >= EXIT_GRACE))
        {
            self.exited = true;
            changed = true;
        }
        changed
    }

    /// Process id of the shell (`None` once it was reaped).
    pub fn process_id(&self) -> Option<u32> {
        if self.exit.is_some() {
            return None;
        }
        self.child.process_id()
    }

    /// Rows of the grid.
    pub const fn rows(&self) -> u16 {
        self.rows
    }

    /// Columns of the grid.
    pub const fn cols(&self) -> u16 {
        self.cols
    }

    /// How the shell ended, once it has.
    /// How long the program has been quiet: time since [`Self::poll`] last saw new output.
    #[must_use]
    pub fn quiet_for(&self) -> Duration {
        self.last_output.elapsed()
    }

    pub fn exit_info(&self) -> Option<&ExitInfo> {
        self.exit.as_ref()
    }

    /// The live screen as text rows, whatever part of the history is being viewed.
    pub fn lines(&self) -> Vec<String> {
        self.emu().live_lines()
    }

    /// History plus live screen as text (newest `max_lines` rows, no trailing blank rows).
    pub fn transcript(&self, max_lines: usize) -> Vec<String> {
        self.emu().transcript(max_lines)
    }

    /// What the program asked of the UI: cursor keys, paste, mouse, focus.
    pub fn modes(&self) -> InputModes {
        self.emu().modes()
    }

    /// Window title the program set (OSC 0/2).
    pub fn title(&self) -> Option<String> {
        lock(&self.shared.title).clone()
    }

    /// Erase the screen and the scrollback. A shell sitting at its prompt is asked to redraw it
    /// (Ctrl-L); a running program and the alternate screen are left alone, they repaint
    /// themselves.
    pub fn clear(&mut self) {
        let alt_screen = self.modes().alt_screen;
        if alt_screen {
            return;
        }
        let busy = self.foreground_busy();
        {
            let mut emu = self.emu();
            emu.scroll(Scroll::Bottom);
            emu.term.selection = None;
            emu.feed(b"\x1b[2J\x1b[3J\x1b[H");
        }
        self.shared.changed();
        if !busy && !self.exited {
            self.send(b"\x0c");
        }
    }

    /// Switch off every input mode a crashed program may have left on (mouse reporting,
    /// bracketed paste, application cursor keys, focus reports, the alternate screen, a hidden
    /// cursor) without touching the shell or the text on screen.
    pub fn reset_input_modes(&mut self) {
        const RESET: &[u8] = b"\x1b[?1l\x1b>\x1b[?9l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\
\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?2004l\x1b[?1049l\x1b[?47l\x1b[?25h\x1b[?7h\x1b[0m\x1b[0 q";
        self.emu().feed(RESET);
        self.shared.changed();
    }

    /// The directory the shell last reported with `OSC 7`, if it ever did.
    pub fn reported_cwd(&self) -> Option<String> {
        lock(&self.shared.cwd).clone()
    }

    /// Text programs asked to copy (OSC 52), oldest first; each is returned once.
    pub fn take_clipboard(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.shared.clipboard))
    }

    /// Bells rung since the last call.
    pub fn take_bells(&self) -> u32 {
        self.shared.bells.swap(0, Ordering::Relaxed)
    }

    /// Program status updates (OSC 7501) seen since the last call.
    pub fn take_program_status(&mut self) -> Vec<ProgramStatusEvent> {
        self.emu().take_program_status()
    }

    /// Colours answered to OSC 10/11 queries; set it when the theme changes.
    pub fn set_default_colors(&self, colors: DefaultColors) {
        *lock(&self.shared.colors) = colors;
    }

    /// Change the history length kept above the screen.
    pub fn set_scrollback(&self, rows: usize) {
        self.emu().set_scrollback(rows);
        self.shared.changed();
    }

    /// Switch to a resolved colour scheme (a named palette or an imported theme).
    pub fn set_colors(&self, colors: TerminalColors) {
        if *lock(&self.shared.palette) == colors {
            return;
        }
        *lock(&self.shared.palette) = colors;
        self.emu().set_colors(colors);
        self.shared.changed();
    }

    /// Set the bold-bright and minimum-contrast colouring (idempotent).
    pub fn set_render_options(&self, options: RenderOptions) {
        if self.emu().set_render_options(options) {
            self.shared.changed();
        }
    }

    /// The colour scheme the terminal currently uses.
    pub fn colors(&self) -> TerminalColors {
        *lock(&self.shared.palette)
    }

    /// How many rows the view is scrolled back from the live screen (`0` = live).
    pub fn view_offset(&self) -> usize {
        self.emu().offset()
    }

    /// Rows of history above the live screen.
    pub fn history_len(&self) -> usize {
        self.emu().history()
    }

    /// Scroll the view by `rows`: positive towards older output, negative back down. Clamped
    /// to the history. New output keeps a scrolled view in place; at the bottom it follows.
    pub fn scroll_view(&mut self, rows: i32) {
        self.emu()
            .scroll(Scroll::Delta(rows.clamp(-1_000_000, 1_000_000)));
    }

    /// Jump to the oldest row of the history.
    pub fn scroll_to_top(&mut self) {
        self.emu().scroll(Scroll::Top);
    }

    /// Return the view to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.emu().scroll(Scroll::Bottom);
    }

    /// Scroll so that document `line` of a [`TerminalMatch`] is on screen (centred when it
    /// is in the history).
    pub fn reveal_line(&mut self, line: usize) {
        let mut emu = self.emu();
        let history = emu.history();
        let rows = usize::from(emu.rows());
        let target = if line >= history {
            0
        } else {
            (history - line + rows / 2).min(history)
        };
        let delta = i64::try_from(target).unwrap_or(0) - i64::try_from(emu.offset()).unwrap_or(0);
        emu.scroll(Scroll::Delta(i32::try_from(delta).unwrap_or(0)));
    }

    /// Prompt start lines from OSC 133 marks, oldest first (absolute grid coordinates).
    pub fn prompt_lines(&self) -> Vec<i32> {
        self.emu().prompt_lines()
    }

    /// Commands tracked by OSC 133 marks, oldest first.
    pub fn commands(&self) -> Vec<ShellCommand> {
        self.emu().commands().to_vec()
    }

    /// Command lines finished in this session (OSC 133 `B`..`C` text), oldest first.
    pub fn command_history(&self) -> Vec<String> {
        self.emu().command_history()
    }

    /// Scroll to the previous (`older`) or next prompt mark. True when the view moved.
    pub fn jump_prompt(&mut self, older: bool) -> bool {
        let moved = self.emu().jump_prompt(older);
        if moved {
            self.shared.changed();
        }
        moved
    }

    /// Output text of the newest finished command (between `C` and `D` marks), or `None` when
    /// no command finished. Trailing blank rows are dropped.
    pub fn last_command_output(&self) -> Option<String> {
        self.emu().last_command_output()
    }

    /// Every case-insensitive occurrence of `query` in the history and on the live screen,
    /// oldest first (at most 1000).
    pub fn find(&self, query: &str) -> Vec<TerminalMatch> {
        search::find_all(&self.emu(), query)
    }

    /// [`Self::find`] with the case rule and the pattern mode of `options`. An empty query has
    /// no hits; a pattern that does not compile is an error.
    pub fn find_with(
        &self,
        query: &str,
        options: FindOptions,
    ) -> Result<Vec<TerminalMatch>, InvalidPattern> {
        find::find_with(&self.emu(), query, options)
    }

    /// Links (printed URLs and OSC 8 hyperlinks) on the screen as it is currently viewed.
    pub fn links(&self) -> Vec<TerminalLink> {
        search::find_links(&self.emu())
    }

    /// The link under cell (`row`, `col`) of the viewed screen, if any.
    pub fn link_at(&self, row: u16, col: u16) -> Option<TerminalLink> {
        self.links().into_iter().find(|link| {
            link.spans
                .iter()
                .any(|span| span.row == row && (span.start_col..span.end_col).contains(&col))
        })
    }

    /// Begin a selection at cell (`row`, `col`) of the viewed screen; `right_half` says which
    /// half of the cell the pointer is in.
    pub fn select_start(&self, row: u16, col: u16, right_half: bool, kind: SelectKind) {
        self.emu().select_start(row, col, right_half, kind);
        self.shared.changed();
    }

    /// Extend the selection to (`row`, `col`); `row` may lie outside the screen while dragging
    /// past an edge (it is clamped).
    pub fn select_update(&self, row: i32, col: u16, right_half: bool) {
        self.emu().select_update(row, col, right_half);
        self.shared.changed();
    }

    pub fn select_all(&self) {
        self.emu().select_all();
        self.shared.changed();
    }

    pub fn has_selection(&self) -> bool {
        self.emu().selected_text().is_some()
    }

    /// The selected text, `None` when nothing is selected.
    pub fn selected_text(&self) -> Option<String> {
        self.emu().selected_text()
    }

    /// The viewed screen with the selection, `overlay` (search hits, hovered link) and cursor.
    /// Rows nothing changed in share their allocation with the previous snapshot.
    pub fn snapshot(&self, overlay: &Overlay<'_>) -> Snapshot {
        let mut snapshot = self.emu().snapshot(overlay);
        if snapshot.offset == 0 {
            self.draw_predictions(&mut snapshot);
        }
        snapshot
    }

    /// Draw the unconfirmed typed text onto `snapshot` (rows are copied, never shared with the
    /// cached screen).
    fn draw_predictions(&self, snapshot: &mut Snapshot) {
        let cells = self.predict.visible(Instant::now());
        if cells.is_empty() {
            return;
        }
        let style = self.predict.style();
        for predicted in &cells {
            let Some(shared) = snapshot.cells.get_mut(usize::from(predicted.row)) else {
                continue;
            };
            let mut row = shared.to_vec();
            predict::mark_row(&mut row, predicted, style);
            *shared = Arc::from(row);
        }
        if let (Some((row, col)), Some(cursor)) =
            (self.predict.visible_cursor(), snapshot.cursor.as_mut())
            && cursor.row == row
        {
            cursor.col = col;
        }
    }

    /// The viewed screen as cells, without overlays.
    pub fn screen_cells(&self) -> Vec<Vec<TerminalCell>> {
        self.snapshot(&Overlay::default())
            .cells
            .iter()
            .map(|row| row.to_vec())
            .collect()
    }

    /// Cursor (`row`, `col`) on the live screen.
    pub fn cursor(&self) -> (u16, u16) {
        let emu = self.emu();
        let point = emu.term.grid().cursor.point;
        (
            u16::try_from(point.line.0).unwrap_or(0),
            u16::try_from(point.column.0).unwrap_or(0),
        )
    }

    pub fn cursor_visible(&self) -> bool {
        self.snapshot(&Overlay::default()).cursor.is_some()
    }

    /// True while a foreground job other than the shell itself owns the terminal.
    /// A tab close asks for confirmation only in this state.
    ///
    /// A shell briefly puts a startup child in the foreground before it has installed its own
    /// job control. That is not a user command, so a session only becomes "busy" after the shell
    /// itself has been observed as the foreground process-group leader once (in [`Self::poll`]
    /// or here). Otherwise a close requested right after opening a shell was intermittently
    /// misread as "a command is running".
    pub fn foreground_busy(&self) -> bool {
        if self.exited {
            return false;
        }
        if let Some(remote) = self.link() {
            return remote.busy();
        }
        // Foreground process-group queries exist only on Unix PTYs; ConPTY has no equivalent.
        #[cfg(unix)]
        let leader = self.master.process_group_leader();
        #[cfg(not(unix))]
        let leader: Option<i32> = None;
        let (Some(leader), Some(shell)) = (leader, self.child.process_id()) else {
            return false;
        };
        let Ok(leader) = u32::try_from(leader) else {
            return false;
        };
        if leader == shell {
            self.foreground_ready.store(true, Ordering::Release);
            return false;
        }
        self.foreground_ready.load(Ordering::Acquire)
    }

    /// The daemon connection, once there is one.
    fn link(&self) -> Option<Arc<remote::RemoteLink>> {
        #[cfg(any(unix, windows))]
        if let Some(slot) = &self.deferred {
            return slot.remote();
        }
        self.remote.clone()
    }

    /// True when a deferred session found nothing to run or join.
    pub fn failed_to_start(&self) -> bool {
        #[cfg(any(unix, windows))]
        return self.deferred.as_ref().is_some_and(|slot| slot.failed());
        #[cfg(not(any(unix, windows)))]
        false
    }

    /// Further detached daemon sessions of the pane this one found, once.
    pub fn take_siblings(&mut self) -> Vec<String> {
        #[cfg(any(unix, windows))]
        return self
            .deferred
            .as_ref()
            .map(|slot| slot.siblings())
            .unwrap_or_default();
        #[cfg(not(any(unix, windows)))]
        Vec::new()
    }

    /// Whether the shell has exited; this reaps it, which frees its pid.
    fn reap(&mut self) -> bool {
        if self.exit.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.exit = Some(ExitInfo {
                code: status.exit_code(),
                signal: status.signal().map(str::to_owned),
            });
            self.reaped_at = Some(Instant::now());
        }
        self.exit.is_some()
    }

    /// Stop the shell and everything it started: its descendants, job-control
    /// background jobs and orphans left in its process group (see
    /// [`lumen_core::proc::kill_process_tree`]). Idempotent.
    ///
    /// A shell that was already reaped has no safe pid to sweep by (it may have
    /// been recycled), so only the PTY teardown applies to its leftovers.
    pub fn kill(&mut self) {
        if let Some(remote) = self.link() {
            if !std::mem::replace(&mut self.killed, true) {
                remote.stop();
            }
            return;
        }
        #[cfg(any(unix, windows))]
        if self
            .deferred
            .as_ref()
            .is_some_and(|slot| slot.kill_pending())
        {
            self.killed = true;
            return;
        }
        if !std::mem::replace(&mut self.killed, true) {
            #[cfg(unix)]
            if !self.reap()
                && let Some(pid) = self.child.process_id()
            {
                let foreground = self.master.process_group_leader();
                lumen_core::proc::kill_process_tree(pid, foreground);
            }
        }
        let _ = self.child.kill();
    }
}

/// Longest `Drop` waits for the PTY reader to see EOF before leaving it detached.
const READER_JOIN_LIMIT: Duration = Duration::from_millis(300);
/// Longest `Drop` waits for a killed shell to exit before leaving it to be reaped at process exit.
const EXIT_WAIT_LIMIT: Duration = Duration::from_millis(500);
/// Longest `Drop` waits for the PTY writer thread to see the close flag and exit.
const WRITER_JOIN_LIMIT: Duration = Duration::from_millis(300);

impl TerminalSession {
    /// Drop the input sender and wake the writer so it sees the close flag.
    fn close_input(&mut self) {
        if let Some(input) = self.input.take() {
            let _ = input.send(Vec::new());
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        #[cfg(any(unix, windows))]
        if self.deferred.as_ref().is_some_and(|slot| slot.pending()) {
            // The daemon has not answered: whatever it starts is detached when it does.
            if let Some(slot) = &self.deferred {
                slot.abandon();
            }
            self.shared.closing.store(true, Ordering::Release);
            self.close_input();
            return;
        }
        if let Some(remote) = self.link() {
            // Closing the pane only detaches: the daemon keeps the shell (and an explicit
            // `kill` already told it to end the session). Closing the socket ends the reader.
            self.shared.closing.store(true, Ordering::Release);
            self.close_input();
            remote.close();
            if let Some(writer) = self.writer.take() {
                let _ = lumen_core::jobs::join_within(writer, WRITER_JOIN_LIMIT);
            }
            if let Some(reader) = self.reader.take() {
                let _ = lumen_core::jobs::join_within(reader, READER_JOIN_LIMIT);
            }
            return;
        }
        self.kill();
        // The reader keeps draining the PTY on its own, so a shell with unread output on its
        // tty cannot block in `close`; just wait (bounded) for it to be gone.
        let deadline = Instant::now() + EXIT_WAIT_LIMIT;
        loop {
            match self.child.try_wait() {
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
                _ => break,
            }
        }
        // Wakes the writer even while a blocked reader still holds its reply sender.
        self.shared.closing.store(true, Ordering::Release);
        self.close_input();
        if let Some(writer) = self.writer.take() {
            let _ = lumen_core::jobs::join_within(writer, WRITER_JOIN_LIMIT);
        }
        if let Some(reader) = self.reader.take() {
            // Anything still holding the slave open (a process that escaped the kill) keeps
            // the reader blocked: detach it rather than hang the UI thread.
            let _ = lumen_core::jobs::join_within(reader, READER_JOIN_LIMIT);
        }
    }
}
