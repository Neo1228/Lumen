//! State shared with the PTY reader thread, and its shutdown limits.

use super::*;

/// Bytes read from the PTY per `read`, parsed under one lock hold (~0.2 ms at parser speed).
pub(super) const READ_CHUNK: usize = 64 * 1024;

/// Kill and reap a child whose session setup failed half-way.
pub(super) fn abort_spawn(child: &mut (dyn Child + Send + Sync)) {
    let _ = child.kill();
    let _ = child.wait();
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// State shared by the UI thread and the PTY reader.
pub(super) struct Shared {
    pub(super) emu: FairMutex<Emulator>,
    /// Bumped after every change to the screen; [`TerminalSession::poll`] compares it.
    pub(super) generation: AtomicU64,
    /// The reader saw end-of-file: the shell and everything that held the PTY are gone.
    pub(super) eof: AtomicBool,
    pub(super) title: Mutex<Option<String>>,
    /// Directory the shell reported (`OSC 7`).
    pub(super) cwd: Mutex<Option<String>>,
    /// Every byte read from the PTY is copied here (set by a terminal daemon while a client is
    /// attached). Bounded: a full queue pauses the reader. See [`replay`].
    pub(super) tap: Mutex<Option<SyncSender<Vec<u8>>>>,
    pub(super) clipboard: Mutex<Vec<String>>,
    pub(super) bells: AtomicU32,
    pub(super) colors: Mutex<DefaultColors>,
    /// Resolved colour scheme for indexed colours and defaults.
    pub(super) palette: Mutex<TerminalColors>,
    /// Set when the session is dropped: the writer thread exits even while the reader is
    /// still blocked on a slave held open by an escaped process.
    pub(super) closing: AtomicBool,
}

impl Shared {
    pub(super) fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// Act on what the emulation asked for while parsing: replies go to the PTY, the rest is
    /// kept for the UI.
    pub(super) fn handle_events(&self, emu: &mut Emulator, replies: &Sender<Vec<u8>>) {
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

/// Longest `Drop` waits for the PTY reader to see EOF before leaving it detached.
pub(super) const READER_JOIN_LIMIT: Duration = Duration::from_millis(300);

/// Longest `Drop` waits for a killed shell to exit before leaving it to be reaped at process exit.
pub(super) const EXIT_WAIT_LIMIT: Duration = Duration::from_millis(500);

/// Longest `Drop` waits for the PTY writer thread to see the close flag and exit.
pub(super) const WRITER_JOIN_LIMIT: Duration = Duration::from_millis(300);
