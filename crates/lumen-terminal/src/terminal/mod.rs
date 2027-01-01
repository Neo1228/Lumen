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

mod colors;
mod session;
mod shared;
mod spawn;
use self::shared::{
    EXIT_WAIT_LIMIT, READ_CHUNK, READER_JOIN_LIMIT, Shared, WRITER_JOIN_LIMIT, abort_spawn, lock,
};
pub(crate) use self::spawn::Parts;
#[cfg(all(test, unix))]
use self::spawn::set_pane_env;
use self::spawn::{clamp_grid, local_parts, pty_size};
pub use find::{FindOptions, InvalidPattern};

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
mod integration;
pub use integration::SHELL_INTEGRATION_ENV;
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
mod tests_integration;
#[cfg(unix)]
#[cfg(test)]
mod tests_kitty_keyboard;
#[cfg(unix)]
#[cfg(test)]
mod tests_predict;
#[cfg(test)]
mod tests_program_status;
#[cfg(unix)]
#[cfg(test)]
mod tests_programs;
#[cfg(test)]
mod tests_replay;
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
pub use images::{ImageFormat, InlineImage};
pub use input::{
    InputModes, Key, Mods, MouseAction, MouseButton, MouseEncoding, MouseEvent, MouseMode,
    NamedKey, encode_key, encode_mouse, encode_paste, quote_path, sanitize_paste,
};
pub use marks::{MarkKind, ShellCommand, ShellEvent};
pub use palette::{APP_CHROME_DARK, APP_CHROME_LIGHT, TerminalColors, TerminalPalette};
pub use predict::{PredictMode, PredictStyle};
pub use program_status::{
    Osc7501Scanner, PROGRAM_STATUS_MAX_BODY_BYTES, PROGRAM_STATUS_OSC_PREFIX,
    PROGRAM_STATUS_QUERY_REPLY, ProgramStatusMessage, parse_program_status_body,
};
pub use search::{MatchSegment, TerminalLink, TerminalMatch, TerminalSpan};

use emulator::Emulator;
use lumen_core::program_status::ProgramStatusEvent;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

const MIN_ROWS: u16 = 6;
const MAX_ROWS: u16 = 80;
const MIN_COLS: u16 = 30;
const MAX_COLS: u16 = 240;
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
