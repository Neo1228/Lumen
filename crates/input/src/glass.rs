//! What the window host reports about the translucent (blurred) window, so the app can say so
//! honestly in Settings instead of pretending the switch always works.

/// Where the translucent window stands on this system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassPhase {
    /// The system can do it; the preference is off or not yet applied.
    Available,
    /// In effect: the surface is transparent and the system blurs behind it.
    Active,
    /// Wanted, but the window was created with an opaque surface. A restart creates it right.
    NeedsRestart,
    /// Cannot work here; `code` names why.
    Unavailable,
}

/// A phase plus a stable machine code: the blur backend for the first three phases, the blocker
/// for [`GlassPhase::Unavailable`]. The app maps the pair to a catalogue message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassStatus {
    pub phase: GlassPhase,
    pub code: &'static str,
}

impl GlassStatus {
    #[must_use]
    pub const fn new(phase: GlassPhase, code: &'static str) -> Self {
        Self { phase, code }
    }

    /// The preference can ever take effect on this system (everything but a blocker).
    #[must_use]
    pub const fn supported(self) -> bool {
        !matches!(self.phase, GlassPhase::Unavailable)
    }
}
