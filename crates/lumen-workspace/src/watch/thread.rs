//! The thread that drives the watcher.

use super::*;

/// What the app tells the watch thread.
pub(super) enum Command {
    Hot {
        dirs: Vec<PathBuf>,
        files: Vec<PathBuf>,
    },
    Focused(bool),
}

/// A [`PollWatcher`] on its own thread: the stat walk never runs on the UI thread. Dropping the
/// handle ends the thread and discards what it had not delivered.
#[derive(Debug)]
pub struct WatchThread {
    pub(super) root: PathBuf,
    pub(super) events: Receiver<Vec<WatchEvent>>,
    pub(super) commands: Sender<Command>,
    /// Shown folders and files last sent to the thread.
    pub(super) hot: (Vec<PathBuf>, Vec<PathBuf>),
    /// When the shown set was last collected.
    pub(super) hot_at: Option<Instant>,
    pub(super) focused: bool,
}

/// Minimum gap between two collections of the shown set.
pub(super) const HOT_REFRESH: Duration = Duration::from_millis(250);

impl WatchThread {
    /// Watch `root`; `None` when no thread could be started.
    pub fn spawn(root: PathBuf) -> Option<Self> {
        // One batch of room: the walk waits for the app instead of queueing without bound.
        let (events_tx, events) = mpsc::sync_channel(1);
        let (commands, told) = mpsc::channel::<Command>();
        let mut watcher = PollWatcher::new(root.clone());
        std::thread::Builder::new()
            .name("file-watcher".to_owned())
            .spawn(move || {
                loop {
                    let batch = watcher.poll(Instant::now());
                    if !batch.is_empty() {
                        if events_tx.send(batch).is_err() {
                            break;
                        }
                        lumen_core::jobs::notify_completion();
                    }
                    match told.recv_timeout(watcher.interval) {
                        Ok(Command::Hot { dirs, files }) => watcher.set_hot(dirs, files),
                        Ok(Command::Focused(focused)) => watcher.set_focused(focused),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok()?;
        Some(Self {
            root,
            events,
            commands,
            hot: (Vec::new(), Vec::new()),
            hot_at: None,
            focused: true,
        })
    }

    /// Workspace root this watcher covers.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The next delivered batch, without waiting.
    pub fn poll(&self) -> Vec<WatchEvent> {
        self.events.try_recv().unwrap_or_default()
    }

    /// Follow the window's focus: a background window is polled less often.
    pub fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            let _ = self.commands.send(Command::Focused(focused));
        }
    }

    /// True when the shown set is old enough to collect again.
    pub fn hot_due(&self) -> bool {
        self.hot_at.is_none_or(|at| at.elapsed() >= HOT_REFRESH)
    }

    /// The folders and files the app shows now, checked on every tick.
    pub fn set_hot(&mut self, mut dirs: Vec<PathBuf>, mut files: Vec<PathBuf>) {
        self.hot_at = Some(Instant::now());
        dirs.truncate(HOT_BUDGET);
        files.truncate(HOT_BUDGET);
        if self.hot.0 == dirs && self.hot.1 == files {
            return;
        }
        self.hot = (dirs.clone(), files.clone());
        let _ = self.commands.send(Command::Hot { dirs, files });
    }
}
