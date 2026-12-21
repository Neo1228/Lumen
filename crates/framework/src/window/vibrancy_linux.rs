//! Linux blur: which session runs and what its compositor offers, and the X11 blur request.
//!
//! - **Wayland.** winit 0.30 speaks only KDE's `org_kde_kwin_blur` protocol (`Window::set_blur`).
//!   KWin 6.7 and newer, GNOME 51 and niri offer the standard `ext-background-effect-v1` instead;
//!   binding it on winit's connection needs `unsafe` (a foreign `wl_display`/`wl_surface`), which
//!   Lumen forbids, so that case is reported as a blocker until winit 0.31 carries the protocol.
//!   The compositor's globals are read on a separate, safe connection.
//! - **X11.** KWin blurs behind a window that carries `_KDE_NET_WM_BLUR_BEHIND_REGION` (an empty
//!   value means the whole window) and lists the atom in `_NET_SUPPORTED`. The property is set
//!   with `x11rb`'s pure-Rust connection.
//!
//! The decisions are plain functions so every host tests them; the socket code is gated to the
//! platforms that have those sockets.

#![cfg_attr(
    not(all(unix, not(target_os = "macos"))),
    allow(
        dead_code,
        reason = "the socket probes run on Linux and BSD; the decisions are tested everywhere"
    )
)]

use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;

use super::vibrancy::{GlassBackend, GlassBlocker, Support};

/// The window system winit connected to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Session {
    Wayland,
    X11,
    Unknown,
}

/// The session behind `event_loop` (`Unknown` off Linux and BSD).
pub(super) fn session(event_loop: &ActiveEventLoop) -> Session {
    match event_loop.display_handle().map(|handle| handle.as_raw()) {
        Ok(RawDisplayHandle::Wayland(_)) => Session::Wayland,
        Ok(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) => Session::X11,
        _ => Session::Unknown,
    }
}

/// The blur-related globals a Wayland compositor advertises.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct WaylandGlobals {
    /// `org_kde_kwin_blur_manager`: winit can ask for blur.
    pub(super) kde_blur: bool,
    /// `ext_background_effect_manager_v1`: the standard protocol winit 0.30 does not speak.
    pub(super) ext_effect: bool,
}

pub(super) fn wayland_globals<'a>(interfaces: impl IntoIterator<Item = &'a str>) -> WaylandGlobals {
    let mut globals = WaylandGlobals::default();
    for interface in interfaces {
        match interface {
            "org_kde_kwin_blur_manager" => globals.kde_blur = true,
            "ext_background_effect_manager_v1" => globals.ext_effect = true,
            _ => {}
        }
    }
    globals
}

pub(super) fn wayland_support(globals: WaylandGlobals) -> Support {
    if globals.kde_blur {
        Ok(GlassBackend::KdeWayland)
    } else if globals.ext_effect {
        Err(GlassBlocker::WaylandExtOnly)
    } else {
        Err(GlassBlocker::WaylandNoBlur)
    }
}

/// `listed`: the window manager names the KDE blur atom in `_NET_SUPPORTED`.
pub(super) fn x11_support(listed: bool) -> Support {
    if listed {
        Ok(GlassBackend::KdeX11)
    } else {
        Err(GlassBlocker::X11NoBlurHint)
    }
}

/// The X11 window id of `window`.
pub(super) fn x11_window_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => x11_id(handle.window),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// An Xlib window id as the 32-bit id X11 uses (it fits 29 bits).
#[allow(
    clippy::useless_conversion,
    reason = "`c_ulong` is 64 bits on Linux and macOS and 32 bits on Windows"
)]
fn x11_id(window: std::ffi::c_ulong) -> Option<u32> {
    u32::try_from(window).ok()
}

/// Probe the session's compositor (off the UI thread).
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn support(session: Session) -> Support {
    match session {
        Session::Wayland => probe_wayland().map_or(Err(GlassBlocker::NoSession), wayland_support),
        Session::X11 => probe_x11().map_or(Err(GlassBlocker::NoSession), x11_support),
        Session::Unknown => Err(GlassBlocker::NoSession),
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
pub(super) fn support(_session: Session) -> Support {
    Err(GlassBlocker::UnsupportedOs)
}

/// Set (`on`) or remove `_KDE_NET_WM_BLUR_BEHIND_REGION` on the window.
pub(super) fn apply_x11(window: &Window, on: bool) -> Result<(), GlassBlocker> {
    let id = x11_window_id(window).ok_or(GlassBlocker::ApplyFailed)?;
    set_x11_blur(id, on).ok_or(GlassBlocker::ApplyFailed)
}

/// The blur atom, as KWin spells it.
const BLUR_ATOM: &[u8] = b"_KDE_NET_WM_BLUR_BEHIND_REGION";

#[cfg(all(unix, not(target_os = "macos")))]
fn probe_wayland() -> Option<WaylandGlobals> {
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::{Connection, Dispatch, QueueHandle};

    /// Reads the registry once; no event needs handling after the first round trip.
    struct Registry;

    impl Dispatch<WlRegistry, GlobalListContents> for Registry {
        fn event(
            _state: &mut Self,
            _registry: &WlRegistry,
            _event: wl_registry::Event,
            _data: &GlobalListContents,
            _connection: &Connection,
            _queue: &QueueHandle<Self>,
        ) {
        }
    }

    let connection = Connection::connect_to_env().ok()?;
    let (globals, _queue) = registry_queue_init::<Registry>(&connection).ok()?;
    let interfaces: Vec<String> = globals
        .contents()
        .with_list(|list| list.iter().map(|global| global.interface.clone()).collect());
    Some(wayland_globals(interfaces.iter().map(String::as_str)))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn probe_x11() -> Option<bool> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    use x11rb::rust_connection::RustConnection;

    let (connection, screen) = RustConnection::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    // `only_if_exists`: an atom the server never heard of cannot be listed by anyone.
    let blur = connection
        .intern_atom(true, BLUR_ATOM)
        .ok()?
        .reply()
        .ok()?
        .atom;
    if blur == 0 {
        return Some(false);
    }
    let supported = connection
        .intern_atom(false, b"_NET_SUPPORTED")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let reply = connection
        .get_property(false, root, supported, AtomEnum::ATOM, 0, u32::MAX / 4)
        .ok()?
        .reply()
        .ok()?;
    Some(
        reply
            .value32()
            .is_some_and(|mut atoms| atoms.any(|atom| atom == blur)),
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
fn set_x11_blur(window: u32, on: bool) -> Option<()> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    let (connection, _screen) = RustConnection::connect(None).ok()?;
    let atom = connection
        .intern_atom(false, BLUR_ATOM)
        .ok()?
        .reply()
        .ok()?
        .atom;
    if on {
        // An empty value means the whole window, as KWindowSystem sets it.
        connection
            .change_property32(PropMode::REPLACE, window, atom, AtomEnum::CARDINAL, &[])
            .ok()?
            .check()
            .ok()
    } else {
        connection.delete_property(window, atom).ok()?.check().ok()
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn set_x11_blur(_window: u32, _on: bool) -> Option<()> {
    None
}
