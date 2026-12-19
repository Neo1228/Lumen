//! Window translucency per operating system: what the system can do, when the window is created
//! for it, how the blur is asked for and what the app is told.
//!
//! The renderer clears to transparent and the app paints translucent chrome fills (see `glass`);
//! this module owns the part that differs per system:
//!
//! | System | Surface | Blur request |
//! |---|---|---|
//! | macOS | transparent shaped window | `Window::set_blur` (AppKit) |
//! | Windows 11 22H2+ | DX12 surface presented through DirectComposition | `DWMWA_SYSTEMBACKDROP_TYPE` (Mica) |
//! | Linux, Wayland | premultiplied-alpha surface | `Window::set_blur` (KDE blur protocol) |
//! | Linux, X11 | 32-bit visual | `_KDE_NET_WM_BLUR_BEHIND_REGION` on the window |
//!
//! Windows and Linux cannot change the surface kind after the window exists, so the window is
//! created transparent only when the preference is on at launch; turning it on later reports
//! [`GlassPhase::NeedsRestart`]. Anything the system cannot do is reported with the reason
//! ([`GlassBlocker`]) and the app keeps its opaque fills, so text never depends on the desktop.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use lumen_input::{GlassPhase, GlassStatus};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Window;

use super::UserEvent;
use super::vibrancy_linux::{self, Session};
use super::vibrancy_windows;

/// How the system blurs behind the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GlassBackend {
    /// macOS: AppKit blurs behind the transparent window (`Window::set_blur`).
    MacVibrancy,
    /// Windows 11 22H2+: the Mica system backdrop behind the window.
    WindowsMica,
    /// Wayland: KDE's `org_kde_kwin_blur` protocol, spoken by winit's `Window::set_blur`.
    KdeWayland,
    /// X11: the `_KDE_NET_WM_BLUR_BEHIND_REGION` window property, honoured by KWin.
    KdeX11,
}

impl GlassBackend {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 4] = [
        Self::MacVibrancy,
        Self::WindowsMica,
        Self::KdeWayland,
        Self::KdeX11,
    ];

    /// Stable code the app maps to a catalogue message.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::MacVibrancy => "mac-vibrancy",
            Self::WindowsMica => "windows-mica",
            Self::KdeWayland => "kde-wayland",
            Self::KdeX11 => "kde-x11",
        }
    }
}

/// Why translucency cannot work on this system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GlassBlocker {
    /// The window is not the transparent, shaped one (macOS without the custom title bar).
    OpaqueWindow,
    /// The graphics driver offers no premultiplied-alpha surface for the window.
    NoAlphaSurface,
    /// Windows older than 11 22H2 (build 22621) have no public system backdrop.
    WindowsTooOld,
    /// The Windows build number could not be read.
    WindowsUnknown,
    /// Wayland compositor offers only `ext-background-effect-v1`, which winit 0.30 cannot speak.
    WaylandExtOnly,
    /// Wayland compositor offers no background blur protocol at all.
    WaylandNoBlur,
    /// The X11 window manager does not list the KDE blur property as supported.
    X11NoBlurHint,
    /// Neither a Wayland nor an X11 session could be reached.
    #[cfg_attr(
        not(all(unix, not(target_os = "macos"))),
        allow(dead_code, reason = "only the Linux and BSD probe can find no session")
    )]
    NoSession,
    /// The system refused the blur request at run time.
    ApplyFailed,
    /// This operating system has no translucency path.
    UnsupportedOs,
}

impl GlassBlocker {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 10] = [
        Self::OpaqueWindow,
        Self::NoAlphaSurface,
        Self::WindowsTooOld,
        Self::WindowsUnknown,
        Self::WaylandExtOnly,
        Self::WaylandNoBlur,
        Self::X11NoBlurHint,
        Self::NoSession,
        Self::ApplyFailed,
        Self::UnsupportedOs,
    ];

    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::OpaqueWindow => "opaque-window",
            Self::NoAlphaSurface => "no-alpha-surface",
            Self::WindowsTooOld => "windows-too-old",
            Self::WindowsUnknown => "windows-unknown",
            Self::WaylandExtOnly => "wayland-ext-only",
            Self::WaylandNoBlur => "wayland-no-blur",
            Self::X11NoBlurHint => "x11-no-blur-hint",
            Self::NoSession => "no-session",
            Self::ApplyFailed => "apply-failed",
            Self::UnsupportedOs => "unsupported-os",
        }
    }
}

/// Codes a [`GlassStatus`] carries in the `Available`, `Active` and `NeedsRestart` phases: how the
/// system blurs.
pub const GLASS_BACKEND_CODES: [&str; 4] =
    ["mac-vibrancy", "windows-mica", "kde-wayland", "kde-x11"];

/// Codes a [`GlassStatus`] carries in the `Unavailable` phase: why the window stays opaque.
pub const GLASS_BLOCKER_CODES: [&str; 10] = [
    "opaque-window",
    "no-alpha-surface",
    "windows-too-old",
    "windows-unknown",
    "wayland-ext-only",
    "wayland-no-blur",
    "x11-no-blur-hint",
    "no-session",
    "apply-failed",
    "unsupported-os",
];

/// What the system can do, before any window exists.
pub(crate) type Support = Result<GlassBackend, GlassBlocker>;

/// The system probe: immediate where it is free (macOS), else answered by a worker thread so
/// start-up never waits on a registry query or a compositor round trip unless the preference is
/// already on.
enum Probe {
    Ready(Support),
    Pending(Receiver<Support>),
}

/// Translucency state of one window.
pub(super) struct Vibrancy {
    probe: Probe,
    /// The window was created asking for a transparent surface.
    transparent_requested: bool,
    /// The swap chain composites premultiplied alpha.
    alpha_surface: bool,
    /// The system refused a request at run time.
    failed: Option<GlassBlocker>,
    /// The backend currently applied to the window, kept to switch it off again.
    applied: Option<GlassBackend>,
    /// The tone (dark or light) the applied backend was asked for.
    tone_dark: bool,
    /// The last status handed to the app.
    reported: Option<GlassStatus>,
}

impl Vibrancy {
    /// Probe the system. `shape` is the macOS shaped (already transparent) window;
    /// `launch_wants` is the persisted preference, read before the window exists.
    pub(super) fn begin(
        event_loop: &ActiveEventLoop,
        proxy: EventLoopProxy<UserEvent>,
        shape: bool,
        launch_wants: bool,
    ) -> Self {
        let session = vibrancy_linux::session(event_loop);
        let mut probe = if cfg!(target_os = "macos") {
            Probe::Ready(if shape {
                Ok(GlassBackend::MacVibrancy)
            } else {
                Err(GlassBlocker::OpaqueWindow)
            })
        } else {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                // The receiver or the loop is gone when the window closed first; nothing to tell.
                let _ = tx.send(probe_system(session));
                let _ = proxy.send_event(UserEvent::GlassProbed);
            });
            Probe::Pending(rx)
        };
        // Only a preference that is already on needs the answer now: it decides whether the
        // window is created transparent.
        let launch_glass = launch_wants && !cfg!(target_os = "macos");
        if launch_glass && let Probe::Pending(rx) = &probe {
            let support = rx.recv().unwrap_or(Err(GlassBlocker::UnsupportedOs));
            probe = Probe::Ready(support);
        }
        let transparent_requested = shape || (launch_glass && matches!(probe, Probe::Ready(Ok(_))));
        Self {
            probe,
            transparent_requested,
            alpha_surface: false,
            failed: None,
            applied: None,
            tone_dark: false,
            reported: None,
        }
    }

    /// The window is created with a transparent surface.
    pub(super) fn transparent_requested(&self) -> bool {
        self.transparent_requested
    }

    /// The swap chain was configured: whether it composites premultiplied alpha.
    pub(super) fn set_alpha_surface(&mut self, alpha: bool) {
        self.alpha_surface = alpha;
    }

    /// The system answer once the probe finished.
    fn support(&mut self) -> Option<Support> {
        if let Probe::Pending(rx) = &self.probe {
            match rx.try_recv() {
                Ok(support) => self.probe = Probe::Ready(support),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.probe = Probe::Ready(Err(GlassBlocker::UnsupportedOs));
                }
            }
        }
        match self.probe {
            Probe::Ready(support) => Some(support),
            Probe::Pending(_) => None,
        }
    }

    /// The backend to run now, when the app wants translucency and everything allows it.
    pub(super) fn backend_for(&mut self, wants: bool) -> Option<GlassBackend> {
        let support = self.support()?;
        match support {
            Ok(backend) if wants && self.alpha_surface && self.failed.is_none() => Some(backend),
            _ => None,
        }
    }

    /// Ask the system for the blur (`on`) or take it away. A refusal is remembered, so the app
    /// keeps its opaque fills and the status says why.
    pub(super) fn apply(
        &mut self,
        window: &Window,
        backend: Option<GlassBackend>,
        dark: bool,
    ) -> bool {
        let on = backend.is_some();
        let Some(target) = backend.or(self.applied) else {
            return false;
        };
        match apply_backend(window, target, on, dark) {
            Ok(()) => {
                self.applied = backend;
                self.tone_dark = dark;
                on
            }
            Err(blocker) => {
                self.failed = Some(blocker);
                self.applied = None;
                false
            }
        }
    }

    /// The applied backend follows the app's tone and it changed (Mica is light or dark).
    pub(super) fn tone_changed(&self, dark: bool) -> bool {
        self.applied == Some(GlassBackend::WindowsMica) && self.tone_dark != dark
    }

    /// The status to hand to the app, or `None` when it did not change since the last report (or
    /// the probe is still running).
    pub(super) fn take_report(&mut self, wants: bool, active: bool) -> Option<GlassStatus> {
        let support = self.support()?;
        let status = status_of(&StatusInput {
            support,
            transparent_requested: self.transparent_requested,
            alpha_surface: self.alpha_surface,
            failed: self.failed,
            wants,
            active,
        });
        if self.reported == Some(status) {
            return None;
        }
        self.reported = Some(status);
        Some(status)
    }
}

/// Everything [`status_of`] reads, so the decision is a pure function.
#[derive(Clone, Copy, Debug)]
pub(super) struct StatusInput {
    pub(super) support: Support,
    pub(super) transparent_requested: bool,
    pub(super) alpha_surface: bool,
    pub(super) failed: Option<GlassBlocker>,
    pub(super) wants: bool,
    pub(super) active: bool,
}

/// The honest status for the Settings row.
pub(super) fn status_of(input: &StatusInput) -> GlassStatus {
    let blocked = |blocker: GlassBlocker| GlassStatus::new(GlassPhase::Unavailable, blocker.code());
    if let Some(blocker) = input.failed {
        return blocked(blocker);
    }
    let backend = match input.support {
        Ok(backend) => backend,
        Err(blocker) => return blocked(blocker),
    };
    let with = |phase| GlassStatus::new(phase, backend.code());
    if input.active {
        with(GlassPhase::Active)
    } else if input.alpha_surface {
        with(GlassPhase::Available)
    } else if input.transparent_requested {
        // The window asked for a transparent surface and the driver refused.
        blocked(GlassBlocker::NoAlphaSurface)
    } else if input.wants {
        with(GlassPhase::NeedsRestart)
    } else {
        with(GlassPhase::Available)
    }
}

/// The platform probe, run off the UI thread.
fn probe_system(session: Session) -> Support {
    if cfg!(windows) {
        vibrancy_windows::support()
    } else if cfg!(target_os = "macos") {
        Err(GlassBlocker::UnsupportedOs)
    } else if cfg!(unix) {
        vibrancy_linux::support(session)
    } else {
        Err(GlassBlocker::UnsupportedOs)
    }
}

/// Switch one backend on or off for `window`.
fn apply_backend(
    window: &Window,
    backend: GlassBackend,
    on: bool,
    dark: bool,
) -> Result<(), GlassBlocker> {
    match backend {
        // winit blurs behind the transparent window on macOS (AppKit) and, on Wayland, asks the
        // KDE blur manager; both ignore the request when they cannot honour it.
        GlassBackend::MacVibrancy | GlassBackend::KdeWayland => {
            window.set_blur(on);
            Ok(())
        }
        GlassBackend::WindowsMica => vibrancy_windows::apply(window, on, dark),
        GlassBackend::KdeX11 => vibrancy_linux::apply_x11(window, on),
    }
}
