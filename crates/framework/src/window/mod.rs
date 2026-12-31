use crate::window::events::Outcome;
use crate::{AppSpec, CursorKind, KeyInput, RunError, WindowCommand};
use lumen_render::Renderer;
use lumen_ui::{Runtime, Scene};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use wgpu::{Instance, Surface, SurfaceConfiguration};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{ResizeDirection, Window, WindowId};

/// Outer window margins kept free on the primary monitor (px).
const MONITOR_MARGIN_W_PX: f32 = 48.0;
const MONITOR_MARGIN_H_PX: f32 = 96.0;
/// Smallest usable window and default logical size (px).
const MIN_WINDOW_W_PX: f32 = 600.0;
const MIN_WINDOW_H_PX: f32 = 400.0;

mod a11y;
mod chord;
mod drive;
mod events;
mod first_key;
mod glass;
mod gpu;
mod ime;
mod keys;
mod menu;
#[cfg(target_os = "macos")]
mod menu_native;
#[cfg(not(target_os = "macos"))]
#[path = "menu_native_stub.rs"]
mod menu_native;
mod os_open;
mod pointer;
pub(crate) use self::pointer::is_text_key;
mod present;
mod probe;
mod resize;
mod schedule;
mod state;
mod vibrancy;
mod vibrancy_gpu;
mod vibrancy_linux;
#[cfg(test)]
mod vibrancy_tests;
mod vibrancy_windows;
mod wheel;

#[cfg(test)]
mod tests;

pub use vibrancy::{GLASS_BACKEND_CODES, GLASS_BLOCKER_CODES};

#[derive(Debug)]
pub(crate) enum UserEvent {
    Accessibility(accesskit_winit::Event),
    /// A native menu row was chosen: the row's id.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "native menu events arrive only on macOS")
    )]
    Menu(String),
    /// The translucency probe finished on its worker thread: redraw so the status is read.
    GlassProbed,
    /// The system handed the app a file, a link or a quit request.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "Apple events arrive only on macOS")
    )]
    SystemRequest,
    /// A background worker has a result: tick now instead of at the next idle poll.
    Wake,
    /// A step of the frame timing script, with the time it was sent.
    Drive(drive::Action, Instant),
}

/// The running window's event loop, for [`wake`].
static WAKER: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();
/// A wake is on its way: further ones add nothing.
static WOKEN: schedule::WakeLatch = schedule::WakeLatch::new();

/// Wake the window's event loop from any thread so it ticks and redraws what changed. Cheap to
/// call often (pending wakes merge) and does nothing without a window, as in headless runs.
pub fn wake() {
    if let Some(proxy) = WAKER.get() {
        WOKEN.raise(|| proxy.send_event(UserEvent::Wake).is_ok());
    }
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Accessibility(event)
    }
}

/// Whether this spec asks for a rounded, transparent borderless window
/// (macOS custom title bar with a corner radius).
pub(crate) fn shape_wanted<S: 'static>(spec: &AppSpec<S>) -> bool {
    cfg!(target_os = "macos") && spec.custom_titlebar && spec.window_radius > 0.0
}

pub(crate) fn run_window<S: 'static>(
    spec: &AppSpec<S>,
    size: (f32, f32),
    scene: Option<&str>,
) -> Result<(), RunError> {
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        // An app that brings its own native menu replaces the minimal default one.
        builder.with_default_menu(spec.native_menu.is_none());
    }
    let event_loop = builder.build()?;
    let proxy = event_loop.create_proxy();
    let _ = WAKER.set(proxy.clone());
    let system = os_open::SystemRequests::install(spec.on_open_request.is_some(), &proxy);
    let mut app = WindowApp {
        system,
        spec: *spec,
        width: size.0.max(1.0),
        height: size.1.max(1.0),
        scene: scene.map(str::to_owned),
        proxy,
        state: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    Ok(())
}

struct WindowApp<S: 'static> {
    system: os_open::SystemRequests,
    spec: AppSpec<S>,
    width: f32,
    height: f32,
    scene: Option<String>,
    proxy: EventLoopProxy<UserEvent>,
    state: Option<WindowState<S>>,
    error: Option<RunError>,
}

#[allow(
    clippy::type_complexity,
    reason = "table of `fn` pointers over the app state"
)]
struct WindowState<S: 'static> {
    instance: Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    renderer: Renderer,
    runtime: Runtime<S>,
    adapter: accesskit_winit::Adapter,
    a11y: crate::accessibility::AccessTree,
    a11y_last: Option<(u64, Option<String>, (u32, u32), f32)>,
    cursor: (f32, f32),
    last_frame: Instant,
    modifiers: ModifiersState,
    /// A modified key press was delivered as a hold press; the next release reports it.
    hold_key_down: bool,
    on_key: Option<fn(&mut S, KeyInput)>,
    on_scroll: Option<fn(&mut S, f32)>,
    on_scroll_at: Option<fn(&mut S, f32, f32, f32)>,
    on_tick: Option<fn(&mut S) -> bool>,
    busy: Option<fn(&S) -> bool>,
    idle_poll: Option<fn(&S) -> Option<Duration>>,
    theme_dark: Option<fn(&S) -> bool>,
    reduce_motion: Option<fn(&S) -> bool>,
    ui_zoom: Option<fn(&S) -> f32>,
    /// Zoom currently multiplied into `scale_factor`.
    zoom: f32,
    wants_raw_tab: Option<fn(&S) -> bool>,
    wants_raw_ctrl: Option<fn(&S) -> bool>,
    wants_raw_escape: Option<fn(&S) -> bool>,
    wants_text_input: Option<fn(&S) -> bool>,
    on_chord: Option<fn(&mut S, crate::Chord) -> bool>,
    on_raw_chord: Option<fn(&mut S, crate::RawChord) -> bool>,
    focus_request: Option<fn(&mut S) -> Option<crate::FocusRequest>>,
    focus_read: Option<fn(&mut S, Option<&str>)>,
    announce: Option<fn(&mut S) -> Vec<crate::Announce>>,
    ime_cursor_area: Option<fn(&S) -> Option<lumen_ui::Rect>>,
    wants_ime: Option<fn(&S) -> bool>,
    /// Whether the OS input method is currently allowed on the window.
    ime_allowed: bool,
    wake_at: Option<Instant>,
    /// When a wake that arrived right after a frame gets its redraw.
    wake_due: Option<Instant>,
    scale_factor: f32,
    occluded: bool,
    /// The window has keyboard focus; false pauses caret-blink wakes.
    window_focused: bool,
    on_resize: Option<fn(&mut S, f32, f32)>,
    on_hover: Option<fn(&mut S, Option<String>)>,
    on_pointer_move: Option<fn(&mut S, f32, f32)>,
    on_pointer_move_changed: Option<fn(&mut S, f32, f32) -> bool>,
    on_pointer_down: Option<fn(&mut S, f32, f32, Option<String>)>,
    on_pointer_down_ext: Option<fn(&mut S, crate::PointerDown)>,
    on_pointer_middle: Option<fn(&mut S, f32, f32, Option<String>)>,
    press_clicks: pointer::ClickCounter,
    on_pointer_up: Option<fn(&mut S, f32, f32, Option<String>)>,
    on_pinch: Option<fn(&mut S, f32, f32, f32)>,
    on_context: Option<fn(&mut S, f32, f32, Option<String>)>,
    on_keyboard_context: Option<fn(&mut S, f32, f32, Option<String>, bool)>,
    queued_key: Option<fn(&mut S) -> Option<KeyInput>>,
    on_file_drop: Option<fn(&mut S, std::path::PathBuf)>,
    on_file_drop_at: Option<fn(&mut S, std::path::PathBuf, f32, f32)>,
    on_file_hover: Option<fn(&mut S, Option<std::path::PathBuf>, f32, f32)>,
    on_focus_change: Option<fn(&mut S, Option<&str>)>,
    on_window_focus: Option<fn(&mut S, bool)>,
    last_focus_sent: Option<Option<String>>,
    last_ime_area: Option<(u32, u32, u32, u32)>,
    /// A non-empty IME composition is currently shown by the app.
    preedit_active: bool,
    /// Repair for the first Hangul key of the process (see `first_key`).
    first_key: first_key::FirstKey,
    /// The last resize reported a zero-sized (minimised) surface.
    zero_sized: bool,
    /// Size from `Resized` events not yet applied (coalesced to one per redraw).
    pending_resize: resize::PendingResize,
    /// Transparent surface + rounded window shape are active.
    shaped: bool,
    /// Translucent-window support of this system and the state of the request (see `vibrancy`).
    vibrancy: vibrancy::Vibrancy,
    /// Set by the driver when `device` is lost; see [`gpu::init`].
    device_lost: Arc<AtomicBool>,
    /// Consecutive `Lost` swapchain results (reset by a presented frame).
    lost_in_a_row: u32,
    window_radius: f32,
    window_outline: Option<lumen_ui::Color>,
    header_clicks: pointer::HeaderClicks,
    window_command: Option<fn(&mut S) -> Option<WindowCommand>>,
    dock_badge: Option<fn(&S) -> usize>,
    /// The count the Dock icon shows now.
    badge_shown: usize,
    title: &'static str,
    left_down: bool,
    press_origin: Option<(f32, f32)>,
    drag_exceeded: bool,
    last_hover: Option<String>,
    cursor_kind: CursorKind,
    /// Window-edge resize zone under the pointer (undecorated windows only).
    edge_resize: Option<ResizeDirection>,
    cursor_stale: bool,
    close_requested: bool,
    on_close_request: Option<fn(&mut S) -> bool>,
    force_render: bool,
    /// Native menu bar and translucent-window state (see `menu`, `glass`).
    chrome: menu::Chrome<S>,
    /// Skips frames whose painted content did not change.
    gate: present::PresentGate,
    /// The frame timing instrument; `None` unless the developer switch is set.
    probe: Option<Box<probe::Probe>>,
    scaled_scene: Option<(u64, f32, Scene)>,
    // Keep the window last so the surface is dropped before the native handle.
    window: Arc<Window>,
}

impl<S: 'static> WindowApp<S> {
    /// Hand what the system asked for to the app. Requests wait until the window exists.
    fn deliver_system_requests(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        for request in self.system.take() {
            match request {
                os_open::SystemRequest::Open(request) => {
                    if let Some(on_open_request) = self.spec.on_open_request {
                        on_open_request(state.runtime.state_mut_clean(), request);
                        state.runtime.mark_dirty();
                        state.apply_window_commands();
                        state.window.set_minimized(false);
                        state.window.focus_window();
                        state.window.request_redraw();
                    }
                }
                os_open::SystemRequest::Quit => state.request_close(),
            }
        }
        if state.close_requested {
            event_loop.exit();
        }
    }
}

impl<S: 'static> ApplicationHandler<UserEvent> for WindowApp<S> {
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // A system quit ends the process without unwinding: write the frame report now.
        if let Some(state) = self.state.as_mut() {
            state.probe = None;
        }
        // A start that failed is not a normal end.
        if self.error.is_none()
            && let (Some(on_exit), Some(state)) = (self.spec.on_exit, self.state.as_mut())
        {
            on_exit(state.runtime.state_mut_clean());
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Drive(action, sent) => {
                if let Some(state) = self.state.as_mut() {
                    state.drive(action, sent);
                    if state.close_requested {
                        event_loop.exit();
                    }
                }
            }
            UserEvent::SystemRequest => self.deliver_system_requests(event_loop),
            UserEvent::Wake => match self.state.as_mut() {
                // Right after a frame the next one waits: a flood costs one frame per
                // `WAKE_FRAME_GAP`, and the latch stays up so it sends nothing meanwhile.
                Some(state) => match schedule::wake_hold(state.last_frame.elapsed()) {
                    Some(hold) => state.wake_due = Some(Instant::now() + hold),
                    None => {
                        WOKEN.lower();
                        state.window.request_redraw();
                    }
                },
                None => WOKEN.lower(),
            },
            UserEvent::Accessibility(event) => {
                if let Some(state) = self.state.as_mut() {
                    state.handle_accesskit_event(event);
                    if state.close_requested {
                        event_loop.exit();
                    }
                }
            }
            UserEvent::Menu(id) => {
                if let Some(state) = self.state.as_mut() {
                    state.handle_menu_event(&id);
                    if state.close_requested {
                        event_loop.exit();
                    }
                }
            }
            UserEvent::GlassProbed => {
                if let Some(state) = self.state.as_mut() {
                    state.window.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.as_mut() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        // A throttled menu read comes back as a trailing wake-up.
        let menu_due = state.sync_native_menu(Instant::now());
        if let Some(deadline) = state.wake_at {
            if Instant::now() >= deadline {
                state.wake_at = None;
                state.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
        // A held wake has a deadline of its own: the redraw paths reset `wake_at`.
        let mut wake_due = state.wake_due;
        if wake_due.is_some_and(|due| Instant::now() >= due) {
            state.wake_due = None;
            wake_due = None;
            // Lowered here too: a window that gets no redraw event must not stay deaf.
            WOKEN.lower();
            state.window.request_redraw();
        }
        for due in [menu_due, wake_due].into_iter().flatten() {
            match event_loop.control_flow() {
                ControlFlow::WaitUntil(at) if at <= due => {}
                _ => event_loop.set_control_flow(ControlFlow::WaitUntil(due)),
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let mut target_width = self.width;
        let mut target_height = self.height;
        if let Some(monitor) = event_loop.primary_monitor() {
            let scale = monitor.scale_factor();
            let monitor_width = monitor.size().width as f32 / scale as f32;
            let monitor_height = monitor.size().height as f32 / scale as f32;
            if monitor_width > 0.0 && monitor_height > 0.0 {
                target_width =
                    target_width.min((monitor_width - MONITOR_MARGIN_W_PX).max(MIN_WINDOW_W_PX));
                target_height =
                    target_height.min((monitor_height - MONITOR_MARGIN_H_PX).max(MIN_WINDOW_H_PX));
            }
        }
        let attributes = Window::default_attributes()
            .with_title(self.spec.title)
            .with_inner_size(LogicalSize::new(
                f64::from(target_width),
                f64::from(target_height),
            ))
            .with_min_inner_size(LogicalSize::new(
                f64::from(MIN_WINDOW_W_PX),
                f64::from(MIN_WINDOW_H_PX),
            ))
            .with_visible(false);
        // The persisted preference decides, before the window exists, whether it is created with
        // a transparent surface (Windows and Linux cannot change that afterwards).
        let launch_wants = self
            .spec
            .window_translucent_at_launch
            .is_some_and(|read| read());
        let vibrancy = vibrancy::Vibrancy::begin(
            event_loop,
            self.proxy.clone(),
            shape_wanted(&self.spec),
            launch_wants,
        );
        let attributes = attributes.with_transparent(vibrancy.transparent_requested());
        #[cfg(target_os = "macos")]
        let attributes = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            if self.spec.custom_titlebar {
                // Borderless + resizable: no native title-bar band, so the OS
                // never starts a window drag over our header (tabs stay
                // draggable); `starts_window_drag` is then the only way the
                // window moves. The app draws its own window controls.
                attributes.with_titlebar_hidden(true)
            } else {
                attributes
                    .with_title_hidden(true)
                    .with_titlebar_transparent(true)
                    .with_fullsize_content_view(true)
            }
        };
        #[cfg(not(target_os = "macos"))]
        let attributes = attributes.with_decorations(false);
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(error.into());
                event_loop.exit();
                return;
            }
        };
        if let Some(monitor) = event_loop
            .primary_monitor()
            .or_else(|| window.current_monitor())
        {
            let monitor_pos = monitor.position();
            let monitor_size = monitor.size();
            let outer = window.outer_size();
            let x = monitor_pos
                .x
                .saturating_add((monitor_size.width.saturating_sub(outer.width) / 2) as i32);
            let y = monitor_pos
                .y
                .saturating_add((monitor_size.height.saturating_sub(outer.height) / 2) as i32);
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        let mut state = match WindowState::new(
            window,
            adapter,
            event_loop,
            &self.spec,
            self.scene.as_deref(),
            vibrancy,
        ) {
            Ok(state) => state,
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
                return;
            }
        };
        // The system menu goes in before the first frame so the app knows whether to draw its own bar.
        state.install_native_menu(self.proxy.clone());
        // Apply the app's `wants_ime`/caret before the first frame, so a text
        // target that is already active gets a candidate window.
        state.sync_ime_area();
        state.window.set_visible(true);
        state.window.request_redraw();
        if state.probe.is_some() {
            drive::start(self.proxy.clone());
        }
        self.state = Some(state);
        // The file or link that launched the app.
        self.deliver_system_requests(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if window_id != state.window.id() {
            return;
        }
        state.adapter.process_event(&state.window, &event);
        let input = state
            .probe
            .is_some()
            .then(|| probe::Input::of(&event))
            .flatten();
        let Outcome { exit, error } = state.handle_event(event);
        if let (Some(input), Some(probe)) = (input, state.probe.as_mut()) {
            probe.handled(input);
        }
        if let Some(failure) = error {
            self.error = Some(failure);
            event_loop.exit();
        } else if exit || state.close_requested {
            event_loop.exit();
        }
    }
}
