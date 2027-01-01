//! The worker thread loop and frame pacing.

use super::*;

/// Turns a still page into one sharp picture. Taking a screenshot makes the browser send screencast
/// frames of the same page, so frames around a screenshot are not motion: the page is looked at
/// again instead, until two screenshots agree.
#[derive(Default)]
pub(super) struct Resting {
    /// The last JPEG frame shown, so that the same picture sent again is not taken for motion.
    jpeg: Vec<u8>,
    /// The last lossless picture.
    png: Vec<u8>,
    /// When the page will have rested long enough.
    due: Option<Instant>,
    asked: bool,
    /// Frames until then answer the screenshot.
    echo_until: Option<Instant>,
    /// Such a frame arrived and may have been a real change.
    unsure: bool,
    /// The last screenshot differed from the one before.
    changed: bool,
    /// The picture on screen is the last screenshot.
    sharp: bool,
}

impl Resting {
    /// Take note of a JPEG frame; `true` when it is to be shown.
    pub(super) fn moved(&mut self, jpeg: &[u8], now: Instant) -> bool {
        if self.asked || self.echo_until.is_some_and(|until| now < until) {
            self.unsure = true;
            return false;
        }
        if self.jpeg == jpeg {
            return false;
        }
        jpeg.clone_into(&mut self.jpeg);
        self.sharp = false;
        self.due = Some(now + REST_AFTER);
        true
    }

    /// Whether a screenshot is to be taken now.
    pub(super) fn wants_screenshot(&mut self, now: Instant) -> bool {
        if self.asked {
            return false;
        }
        let echo_over = self.echo_until.take_if(|until| now >= *until).is_some();
        let again = echo_over && std::mem::take(&mut self.unsure) && self.changed;
        let rested = self.due.take_if(|at| now >= *at).is_some();
        self.asked = again || rested;
        self.asked
    }

    /// Take note of the screenshot (`None` when it failed); returns the picture to show.
    pub(super) fn answered(&mut self, png: Option<Vec<u8>>, now: Instant) -> Option<Vec<u8>> {
        self.asked = false;
        self.echo_until = Some(now + ECHO);
        let png = png?;
        self.changed = png != self.png;
        let show = self.changed || !self.sharp;
        self.png.clone_from(&png);
        self.sharp = true;
        show.then_some(png)
    }
}

/// Paces screencast acknowledgements and remembers when something last happened.
#[derive(Default)]
pub(super) struct FramePacer {
    /// Frame session id still to acknowledge.
    pub(super) pending: Option<i64>,
    pub(super) acked: Option<Instant>,
    pub(super) active: Option<Instant>,
    /// When the page is still, its lossless picture is taken (see [`Resting`]).
    pub(super) resting: Resting,
}

impl FramePacer {
    /// The acknowledgement to send now, if one is due.
    pub(super) fn due(&mut self, now: Instant) -> Option<i64> {
        if self
            .acked
            .is_some_and(|at| now.duration_since(at) < FRAME_INTERVAL)
        {
            return None;
        }
        let id = self.pending.take()?;
        self.acked = Some(now);
        Some(id)
    }

    /// How long one socket read may block.
    pub(super) fn read_slice(&self, now: Instant) -> Duration {
        if self.pending.is_some() {
            let waited = self
                .acked
                .map_or(FRAME_INTERVAL, |at| now.duration_since(at));
            FRAME_INTERVAL
                .saturating_sub(waited)
                .clamp(Duration::from_millis(1), READ_SLICE)
        } else if self
            .active
            .is_some_and(|at| now.duration_since(at) < ACTIVE_WINDOW)
        {
            READ_SLICE
        } else {
            IDLE_READ_SLICE
        }
    }
}

/// What a new connection takes over from the one before it, or from commands in between.
struct Carried {
    viewport: (f32, f32),
    pending_navigate: Option<String>,
    ua_mode: UserAgentMode,
    zoom_percent: u16,
}

pub(super) fn worker_loop(
    endpoint: &Endpoint,
    initial_viewport: (f32, f32),
    shared: Arc<LiveShared>,
    commands: Receiver<LiveCommand>,
    stopped: Arc<AtomicBool>,
) {
    let mut carried = Carried {
        viewport: initial_viewport,
        pending_navigate: None,
        ua_mode: UserAgentMode::default(),
        zoom_percent: 100,
    };
    // Identity and zoom outlive one connection: the next session starts with them.
    let mut attempts: u32 = 0;
    let mut backoff = RECONNECT_MIN;
    while !stopped.load(Ordering::Relaxed) {
        match connect_endpoint(endpoint, attempts > 0) {
            Ok(mut connection) => {
                let status = match &connection.recover_reason {
                    Some(reason) => BrowserStatus::Recovered {
                        port: connection.port,
                        reason: reason.clone(),
                    },
                    None => BrowserStatus::Connected {
                        port: connection.port,
                    },
                };
                let port = connection.port;
                let fell_back = connection.fell_back;
                let tabs = std::mem::take(&mut connection.tabs);
                let active_tab = connection.active_tab.take();
                let direct = connection.direct;
                let profile = match endpoint {
                    Endpoint::Launch {
                        workspace,
                        data_dir,
                        ..
                    } => Some(crate::browser::launch::profile_dir(workspace, data_dir)),
                    Endpoint::Direct { .. } => None,
                };
                shared.update(|snapshot| {
                    snapshot.status = status.clone();
                    snapshot.fell_back = fell_back;
                    snapshot.tabs = tabs;
                    snapshot.active_tab = active_tab;
                    snapshot.reconnect_count = attempts;
                    snapshot.loading = false;
                    snapshot.notice = None;
                    snapshot.preedit.clear();
                    snapshot.prompt = None;
                    snapshot.load_failure = None;
                    snapshot.device = None;
                });
                let mut session = Session {
                    stream: connection.stream,
                    next_id: 1,
                    pending: HashMap::new(),
                    log: EventLog::default(),
                    shared: Arc::clone(&shared),
                    stopped: Arc::clone(&stopped),
                    port,
                    direct,
                    profile,
                    buttons_held: 0,
                    press_clicks: 1,
                    viewport: carried.viewport,
                    device: None,
                    original_ua: None,
                    ua_mode: carried.ua_mode.clone(),
                    ua_overridden: false,
                    zoom: zoom_factor(carried.zoom_percent),
                    tab_seq: 0,
                    probe_seq: 0,
                    main_frame: None,
                    agent_cursor_seq: 0,
                    frames: FramePacer::default(),
                    prompts: PromptQueue::default(),
                    document_error: None,
                };
                let bootstrap = session
                    .bootstrap()
                    .and_then(|()| {
                        if let Some(url) = carried.pending_navigate.take() {
                            session.command(LiveCommand::Navigate(url))?;
                        }
                        Ok(())
                    })
                    .and_then(|()| session.run(&commands));
                carried.ua_mode = session.ua_mode.clone();
                carried.zoom_percent = session.zoom_percent();
                let reason = match bootstrap {
                    Ok(()) => None,
                    Err(err) => Some(err.to_string()),
                };
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                attempts = attempts.saturating_add(1);
                let reason = reason.unwrap_or_else(|| "connection closed".to_owned());
                shared.update(|snapshot| {
                    snapshot.status = BrowserStatus::Disconnected {
                        port: Some(port),
                        reason: reason.clone(),
                    };
                    snapshot.loading = false;
                    snapshot.progress = 0.0;
                    snapshot.notice =
                        Some(format!("Browser disconnected ({reason}); reconnecting"));
                });
            }
            Err(err) => {
                attempts = attempts.saturating_add(1);
                publish_unreachable(&shared, endpoint, &err.to_string());
            }
        }
        if !wait_backoff(&commands, &stopped, backoff, &mut carried) {
            return;
        }
        backoff = (backoff * 2).min(RECONNECT_MAX);
    }
}

fn publish_unreachable(shared: &LiveShared, endpoint: &Endpoint, reason: &str) {
    let reason = reason.to_owned();
    shared.update(|snapshot| {
        snapshot.status = match endpoint {
            Endpoint::Launch { previous_port, .. } => match previous_port {
                Some(port) => BrowserStatus::Disconnected {
                    port: Some(*port),
                    reason: reason.clone(),
                },
                None => BrowserStatus::Unavailable {
                    reason: reason.clone(),
                },
            },
            Endpoint::Direct { port, .. } => BrowserStatus::Disconnected {
                port: Some(*port),
                reason: reason.clone(),
            },
        };
        snapshot.loading = false;
        snapshot.progress = 0.0;
        snapshot.notice = Some(format!("Browser unavailable ({reason}); retrying"));
    });
}

/// Sit out the backoff while taking commands; false when the worker should end.
fn wait_backoff(
    commands: &Receiver<LiveCommand>,
    stopped: &AtomicBool,
    backoff: Duration,
    carried: &mut Carried,
) -> bool {
    // Wait out the backoff while still accepting resize/shutdown commands.
    let deadline = Instant::now() + backoff;
    while Instant::now() < deadline && !stopped.load(Ordering::Relaxed) {
        let slice = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(20));
        std::thread::sleep(slice);
        loop {
            match commands.try_recv() {
                Ok(LiveCommand::Shutdown) => return false,
                Ok(LiveCommand::Resize { width, height }) => {
                    carried.viewport = (width.max(80.0), height.max(80.0));
                }
                Ok(LiveCommand::Navigate(url)) => carried.pending_navigate = Some(url),
                Ok(LiveCommand::SetUserAgent(mode)) => carried.ua_mode = mode,
                Ok(LiveCommand::SetZoom(percent)) => carried.zoom_percent = percent,
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }
    true
}
