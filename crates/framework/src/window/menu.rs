//! Native menu bar and window-chrome plumbing of the window host: installs the system menu,
//! keeps it in step with the app's model (throttled, with a trailing update) and carries out the
//! rows the host owns (clipboard editing, window and quit commands) exactly like the matching key.

use std::time::{Duration, Instant};

use lumen_input::{KeyInput, MenuRole, NativeMenuBar};
use winit::event_loop::EventLoopProxy;

use super::menu_native::{self, Installed};
use super::{UserEvent, WindowState};
use crate::AppSpec;

/// The shortest time between two reads of the app's menu model. Reading it can touch the file
/// system (Open Recent availability), so it is not done on every event.
const SYNC_INTERVAL: Duration = Duration::from_millis(200);

/// Hooks and state of the native chrome (menu bar, translucent window) of one window.
pub(super) struct Chrome<S: 'static> {
    pub(super) native_menu: Option<fn(&S) -> NativeMenuBar>,
    pub(super) on_menu: Option<fn(&mut S, &str)>,
    pub(super) on_native_menu: Option<fn(&mut S, bool)>,
    pub(super) window_translucent: Option<fn(&S) -> bool>,
    pub(super) on_window_glass: Option<fn(&mut S, bool)>,
    pub(super) on_window_glass_status: Option<fn(&mut S, lumen_input::GlassStatus)>,
    /// Translucency is in effect (renderer clears transparent, blur requested).
    pub(super) glass_active: bool,
    menu: Option<Installed>,
    /// The model the system menu shows now.
    shown: Option<NativeMenuBar>,
    last_sync: Option<Instant>,
}

impl<S: 'static> Chrome<S> {
    pub(super) fn new(spec: &AppSpec<S>) -> Self {
        Self {
            native_menu: spec.native_menu,
            on_menu: spec.on_menu,
            on_native_menu: spec.on_native_menu,
            window_translucent: spec.window_translucent,
            on_window_glass: spec.on_window_glass,
            on_window_glass_status: spec.on_window_glass_status,
            glass_active: false,
            menu: None,
            shown: None,
            last_sync: None,
        }
    }
}

/// When the next model read is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SyncDue {
    Now,
    /// Too soon: read at this instant (a trailing update, so the last change is never lost).
    At(Instant),
}

pub(super) fn sync_due(last: Option<Instant>, now: Instant, interval: Duration) -> SyncDue {
    match last {
        None => SyncDue::Now,
        Some(last) => {
            let due = last + interval;
            if now >= due {
                SyncDue::Now
            } else {
                SyncDue::At(due)
            }
        }
    }
}

/// What a chosen menu id means to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MenuRoute<'a> {
    Role(MenuRole),
    Action(&'a str),
}

pub(super) fn route(id: &str) -> MenuRoute<'_> {
    MenuRole::from_id(id).map_or(MenuRoute::Action(id), MenuRoute::Role)
}

/// The key input a clipboard-editing role stands for (`Paste` reads the clipboard instead).
pub(super) fn role_key(role: MenuRole) -> Option<KeyInput> {
    match role {
        MenuRole::Undo => Some(KeyInput::Undo),
        MenuRole::Redo => Some(KeyInput::Redo),
        MenuRole::Cut => Some(KeyInput::Cut),
        MenuRole::Copy => Some(KeyInput::Copy),
        MenuRole::SelectAll => Some(KeyInput::SelectAll),
        _ => None,
    }
}

impl<S: 'static> WindowState<S> {
    /// Install the system menu bar once the window exists. Reports the result to the app so it
    /// can hide its own bar before the first frame.
    pub(super) fn install_native_menu(&mut self, proxy: EventLoopProxy<UserEvent>) {
        let Some(build) = self.chrome.native_menu else {
            return;
        };
        let model = build(self.runtime.state());
        match menu_native::install(&model, proxy) {
            Ok(installed) => {
                self.chrome.menu = Some(installed);
                self.chrome.shown = Some(model);
                self.chrome.last_sync = Some(Instant::now());
                self.report_native_menu(true);
            }
            Err(error) => {
                if error.is_notable() {
                    eprintln!("lumen: native menu bar unavailable: {error}");
                }
                self.report_native_menu(false);
            }
        }
    }

    fn report_native_menu(&mut self, active: bool) {
        if let Some(callback) = self.chrome.on_native_menu {
            callback(self.runtime.state_mut_clean(), active);
            self.runtime.mark_dirty();
        }
    }

    /// Re-read the app's menu model and update the system menu when it changed. Returns the
    /// instant of a pending trailing update when the read was throttled.
    pub(super) fn sync_native_menu(&mut self, now: Instant) -> Option<Instant> {
        self.chrome.menu.as_ref()?;
        let build = self.chrome.native_menu?;
        if let SyncDue::At(at) = sync_due(self.chrome.last_sync, now, SYNC_INTERVAL) {
            return Some(at);
        }
        self.chrome.last_sync = Some(now);
        let model = build(self.runtime.state());
        let (Some(installed), Some(shown)) =
            (self.chrome.menu.as_mut(), self.chrome.shown.as_ref())
        else {
            return None;
        };
        if *shown == model {
            return None;
        }
        if let Err(error) = installed.apply(shown, &model) {
            eprintln!("lumen: native menu update failed: {error}");
        }
        self.chrome.shown = Some(model);
        None
    }

    /// A row of the system menu was chosen.
    pub(super) fn handle_menu_event(&mut self, id: &str) {
        match route(id) {
            MenuRoute::Role(role) => self.run_menu_role(role),
            MenuRoute::Action(action) => {
                if let Some(on_menu) = self.chrome.on_menu {
                    on_menu(self.runtime.state_mut_clean(), action);
                    self.runtime.mark_dirty();
                    self.window.request_redraw();
                    self.apply_window_commands();
                }
            }
        }
        // The state just changed: refresh the menu without waiting for the interval.
        self.chrome.last_sync = None;
        let _ = self.sync_native_menu(Instant::now());
    }

    fn run_menu_role(&mut self, role: MenuRole) {
        if let Some(key) = role_key(role) {
            self.deliver_key(key);
            return;
        }
        match role {
            MenuRole::Paste => self.paste_clipboard(),
            MenuRole::Minimize => self.window.set_minimized(true),
            MenuRole::Zoom => self.window.set_maximized(!self.window.is_maximized()),
            MenuRole::Fullscreen => {
                let next = if self.window.fullscreen().is_some() {
                    None
                } else {
                    Some(winit::window::Fullscreen::Borderless(None))
                };
                self.window.set_fullscreen(next);
            }
            MenuRole::CloseWindow | MenuRole::Quit => {
                self.close_requested = true;
                self.window.request_redraw();
            }
            // System items never send an event.
            MenuRole::Hide | MenuRole::HideOthers | MenuRole::ShowAll => {}
            MenuRole::Undo
            | MenuRole::Redo
            | MenuRole::Cut
            | MenuRole::Copy
            | MenuRole::SelectAll => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_reads_are_throttled_with_a_trailing_update() {
        let start = Instant::now();
        assert_eq!(sync_due(None, start, SYNC_INTERVAL), SyncDue::Now);
        let soon = start + Duration::from_millis(50);
        assert_eq!(
            sync_due(Some(start), soon, SYNC_INTERVAL),
            SyncDue::At(start + SYNC_INTERVAL)
        );
        let later = start + SYNC_INTERVAL;
        assert_eq!(sync_due(Some(start), later, SYNC_INTERVAL), SyncDue::Now);
    }

    #[test]
    fn role_ids_route_to_the_host_and_other_ids_to_the_app() {
        assert_eq!(route("role:copy"), MenuRoute::Role(MenuRole::Copy));
        assert_eq!(route("role:quit"), MenuRoute::Role(MenuRole::Quit));
        assert_eq!(
            route("file:keymap:tab.close"),
            MenuRoute::Action("file:keymap:tab.close")
        );
    }

    #[test]
    fn editing_roles_map_to_the_keyboard_inputs() {
        assert_eq!(role_key(MenuRole::Copy), Some(KeyInput::Copy));
        assert_eq!(role_key(MenuRole::Cut), Some(KeyInput::Cut));
        assert_eq!(role_key(MenuRole::Undo), Some(KeyInput::Undo));
        assert_eq!(role_key(MenuRole::Redo), Some(KeyInput::Redo));
        assert_eq!(role_key(MenuRole::SelectAll), Some(KeyInput::SelectAll));
        assert_eq!(role_key(MenuRole::Paste), None, "paste reads the clipboard");
        assert_eq!(role_key(MenuRole::Quit), None);
    }
}
