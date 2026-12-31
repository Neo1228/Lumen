//! The thread that drives the watcher.

use super::native::{self, Native};
use super::*;

/// Most paths held for one batch. Past it single paths say less than "look again".
const MAX_PENDING: usize = 4096;
/// How long to wait before offering a batch the app has not made room for.
const RETRY: Duration = Duration::from_millis(16);

/// What the thread is told, by the app and by the system.
pub(super) enum Command {
    Hot {
        dirs: Vec<PathBuf>,
        files: Vec<PathBuf>,
    },
    Focused(bool),
    Notified(notify::Result<notify::Event>),
    Stop,
}

/// A watcher on its own thread: nothing it does runs on the UI thread. It takes the system's
/// notifications, checking only the repository's state itself; where there are none it walks the
/// tree ([`PollWatcher`]). Dropping the handle ends the thread and discards what it had not
/// delivered.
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

impl Drop for WatchThread {
    fn drop(&mut self) {
        // The system's callback holds a sender too, so the channel never closes by itself.
        let _ = self.commands.send(Command::Stop);
    }
}

impl WatchThread {
    /// Watch `root`; `None` when no thread could be started.
    pub fn spawn(root: PathBuf) -> Option<Self> {
        // One batch of room: the watcher waits for the app instead of queueing without bound.
        let (events_tx, events) = mpsc::sync_channel(1);
        let (commands, told) = mpsc::channel::<Command>();
        let watch = Watch {
            root: root.clone(),
            commands: commands.clone(),
            native: None,
            poller: PollWatcher::new(root.clone()),
            hot: (Vec::new(), Vec::new()),
            pending: Vec::new(),
            lost: false,
        };
        std::thread::Builder::new()
            .name("file-watcher".to_owned())
            .spawn(move || watch.run(&told, &events_tx))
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

struct Watch {
    root: PathBuf,
    commands: Sender<Command>,
    native: Option<Native>,
    /// Walks the whole tree without `native`, and only the repository's state beside it.
    poller: PollWatcher,
    hot: (Vec<PathBuf>, Vec<PathBuf>),
    /// Notified changes not yet delivered.
    pending: Vec<WatchEvent>,
    lost: bool,
}

impl Watch {
    fn run(mut self, told: &Receiver<Command>, events: &mpsc::SyncSender<Vec<WatchEvent>>) {
        self.start_native();
        let mut ticked: Option<Instant> = None;
        let mut batch: Vec<WatchEvent> = Vec::new();
        loop {
            if batch.is_empty() {
                let now = Instant::now();
                if ticked.is_none_or(|at| now - at >= self.poller.interval) {
                    ticked = Some(now);
                    self.follow_root();
                    batch = self.poller.poll(now);
                }
                batch.append(&mut self.take_notified());
            }
            if !batch.is_empty() {
                match events.try_send(std::mem::take(&mut batch)) {
                    Ok(()) => lumen_core::jobs::notify_completion(),
                    Err(mpsc::TrySendError::Full(kept)) => batch = kept,
                    Err(mpsc::TrySendError::Disconnected(_)) => return,
                }
            }
            let wait = if batch.is_empty() {
                self.poller.interval
            } else {
                RETRY
            };
            let mut next = match told.recv_timeout(wait) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // Everything already there goes into one batch.
            while let Some(command) = next {
                if !self.obey(command) {
                    return;
                }
                next = told.try_recv().ok();
            }
        }
    }

    /// False to end the thread.
    fn obey(&mut self, command: Command) -> bool {
        match command {
            Command::Hot { dirs, files } => {
                self.hot = (dirs.clone(), files.clone());
                self.poller.set_hot(dirs, files);
            }
            Command::Focused(focused) => self.poller.set_focused(focused),
            Command::Notified(notified) => {
                if let Some(native) = self.native.as_mut() {
                    native.heed_root(&self.root, &notified);
                }
                let mut events = Vec::new();
                native::translate(&self.root, notified, &mut events, &mut self.lost);
                if self
                    .native
                    .as_mut()
                    .is_some_and(|native| !native.follow(&mut events))
                {
                    // Out of watches: walk the tree from here on.
                    self.native = None;
                    self.poller.walk_tree(true);
                    self.lost = true;
                }
                self.pending.append(&mut events);
                if self.pending.len() > MAX_PENDING {
                    self.pending.clear();
                    self.lost = true;
                }
            }
            Command::Stop => return false,
        }
        true
    }

    fn start_native(&mut self) {
        let commands = self.commands.clone();
        self.native = Native::start(&self.root, move |notified| {
            let _ = commands.send(Command::Notified(notified));
        });
        self.poller.walk_tree(self.native.is_none());
    }

    /// Watch again after the root was replaced.
    fn follow_root(&mut self) {
        if self
            .native
            .as_ref()
            .is_some_and(|native| native.root_replaced(&self.root))
            && self.root.is_dir()
        {
            self.start_native();
            self.lost = true;
        }
    }

    fn take_notified(&mut self) -> Vec<WatchEvent> {
        let mut events = std::mem::take(&mut self.pending);
        let mut seen = HashSet::new();
        events.retain(|event| seen.insert(event.clone()));
        if std::mem::take(&mut self.lost) {
            events.extend(native::look_again(&self.root, &self.hot.0, &self.hot.1));
        }
        events
    }
}
