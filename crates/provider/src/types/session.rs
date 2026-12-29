use super::*;

/// Provider-side session of an external agent: the id the host stored after the previous turn
/// (read to resume) and the id the agent reported this turn (written back for the host).
#[derive(Debug, Default)]
pub struct AgentSession {
    pub(super) id: std::sync::Mutex<Option<String>>,
    /// Cumulative session cost (USD) the agent had reported when the previous turn ended.
    /// ACP agents report the cost of the whole session, so a resumed turn charges only what
    /// it adds to this.
    pub(super) cost: std::sync::Mutex<Option<f64>>,
    /// Subagent calls the user asked to stop, waiting for the driver to pick them up.
    pub(super) stops: std::sync::Mutex<Vec<String>>,
    /// Where this turn's agent may live so it outlives the app.
    pub(super) host: std::sync::Mutex<Option<HostLink>>,
    /// The app is closing: a hosted agent is left running.
    pub(super) leaving: AtomicBool,
    /// The host holds the turn, so it goes on without the app.
    pub(super) held: AtomicBool,
    /// The protected files as they were when a hosted turn began, serialised.
    pub(super) guard: std::sync::Mutex<Option<String>>,
    /// The host no longer had the start of a turn joined again.
    pub(super) truncated: AtomicBool,
}

impl AgentSession {
    #[must_use]
    pub fn new(id: Option<String>) -> Self {
        Self::resumed(id, None)
    }

    /// A slot for a stored session, with the cumulative cost recorded after its last turn.
    #[must_use]
    pub fn resumed(id: Option<String>, cost: Option<f64>) -> Self {
        Self {
            id: std::sync::Mutex::new(id),
            cost: std::sync::Mutex::new(cost),
            ..Self::default()
        }
    }

    /// Offer the turn a host for its agent. Only agents spoken to over pipes use it.
    pub fn set_host(&self, link: HostLink) {
        if let Ok(mut guard) = self.host.lock() {
            *guard = Some(link);
        }
    }

    #[must_use]
    pub fn host(&self) -> Option<HostLink> {
        self.host.lock().ok().and_then(|guard| guard.clone())
    }

    /// The app is closing. Call it before cancelling the turn: a held agent then goes on.
    pub fn leave(&self) {
        self.leaving.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn leaving(&self) -> bool {
        self.leaving.load(Ordering::SeqCst)
    }

    /// Whether the host holds the turn, so closing the app leaves it running.
    #[must_use]
    pub fn held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    pub fn set_held(&self, held: bool) {
        self.held.store(held, Ordering::SeqCst);
    }

    /// Whether a turn joined again misses its oldest output.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated.load(Ordering::SeqCst)
    }

    pub(crate) fn set_truncated(&self, truncated: bool) {
        self.truncated.store(truncated, Ordering::SeqCst);
    }

    pub(crate) fn guard(&self) -> Option<String> {
        self.guard.lock().ok().and_then(|guard| guard.clone())
    }

    pub(crate) fn set_guard(&self, value: Option<String>) {
        if let Ok(mut guard) = self.guard.lock() {
            *guard = value;
        }
    }

    /// The cumulative cost known at the start of this turn (`None` = never recorded).
    #[must_use]
    pub fn cost(&self) -> Option<f64> {
        self.cost.lock().ok().and_then(|guard| *guard)
    }

    pub fn set_cost(&self, cost: Option<f64>) {
        if let Ok(mut guard) = self.cost.lock() {
            *guard = cost;
        }
    }

    /// Ask the running turn to stop the subagent call `call`.
    pub fn request_stop(&self, call: &str) {
        if let Ok(mut guard) = self.stops.lock() {
            guard.push(call.to_owned());
        }
    }

    pub(crate) fn take_stops(&self) -> Vec<String> {
        self.stops
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn id(&self) -> Option<String> {
        self.id.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn set_id(&self, id: Option<String>) {
        if let Ok(mut guard) = self.id.lock() {
            *guard = id;
        }
    }
}
