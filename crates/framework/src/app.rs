use lumen_ui::{Color, ViewFn};

use crate::RunError;

/// A message the app wants assistive technology to speak (status, streaming, approval).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announce {
    pub text: String,
    /// Interrupt the screen reader (`assertive`) or wait for a pause (`polite`).
    pub assertive: bool,
}

impl Announce {
    /// A message; `assertive` interrupts the screen reader.
    #[must_use]
    pub fn new(text: impl Into<String>, assertive: bool) -> Self {
        Self {
            text: text.into(),
            assertive,
        }
    }
}
use crate::headless::run_headless;
use crate::input::{Chord, FocusRequest, KeyInput, PointerDown, RawChord, WindowCommand};
use crate::options::{help_text, parse_args, version_text};

/// A named scene: its `--scene` name and the function that sets up the state for it.
pub type SceneEntry<S> = (&'static str, fn(&mut S));

/// The scenes an app offers for deterministic snapshots.
pub type SceneList<S> = &'static [SceneEntry<S>];

/// Application specification: a title, logical size, state factory, view, and
/// optional named scene modifiers (for deterministic snapshots).
///
/// Build one with [`AppSpec::new`] and the chained setters (one per callback);
/// the struct is `#[non_exhaustive]`, so new options never break callers.
#[allow(
    clippy::type_complexity,
    reason = "table of `fn` pointers over the app state"
)]
#[non_exhaustive]
#[must_use = "an `AppSpec` does nothing until it is passed to `run`"]
pub struct AppSpec<S: 'static> {
    pub title: &'static str,
    /// Optional one-line description shown in `--help`.
    pub description: &'static str,
    pub size: (f32, f32),
    pub state: fn() -> S,
    pub view: ViewFn<S>,
    pub scenes: SceneList<S>,
    pub on_key: Option<fn(&mut S, KeyInput)>,
    pub on_scroll: Option<fn(&mut S, f32)>,
    pub on_scroll_at: Option<fn(&mut S, f32, f32, f32)>,
    pub on_tick: Option<fn(&mut S) -> bool>,
    pub busy: Option<fn(&S) -> bool>,
    /// Headless only: wait for background work that finishes by itself ([`AppSpec::settle`]).
    pub settle: Option<fn(&mut S, std::time::Duration) -> bool>,
    pub idle_poll: Option<fn(&S) -> Option<std::time::Duration>>,
    pub theme_dark: Option<fn(&S) -> bool>,
    /// Accessibility preference: caret blink, spring motion and scroll smoothing are off.
    pub reduce_motion: Option<fn(&S) -> bool>,
    /// UI zoom factor (1.0 = native), polled every frame; the window multiplies it into the
    /// display scale so every logical size grows or shrinks together.
    pub ui_zoom: Option<fn(&S) -> f32>,
    pub wants_raw_tab: Option<fn(&S) -> bool>,
    pub wants_raw_ctrl: Option<fn(&S) -> bool>,
    pub wants_raw_escape: Option<fn(&S) -> bool>,
    /// macOS only: hide the native title bar (borderless, still resizable).
    /// Removes the OS drag band over the header so tabs can be dragged; the
    /// app must draw its own window controls (`WindowCommand`). Default off:
    /// native traffic lights and rounded corners, but the OS moves the window
    /// on any press-and-drag in the ~36 px header band.
    pub custom_titlebar: bool,
    /// macOS + `custom_titlebar`: corner radius (logical px) of the borderless
    /// window. Makes the window transparent, cuts the corners in the renderer
    /// (anti-aliased) and keeps the native shadow. 0 = square. Ignored when the
    /// surface cannot do alpha, in fullscreen (square) and by headless runs.
    pub window_radius: f32,
    /// Ring drawn 1 logical px inside the rounded window edge (needs
    /// `window_radius > 0`).
    pub window_outline: Option<Color>,
    /// The app is editing text (editor, composer, picker query): Space, Enter
    /// and Escape are delivered as keys/text and never activate or clear a
    /// focused button, even one focused by a mouse click.
    pub wants_text_input: Option<fn(&S) -> bool>,
    /// Key chords with modifiers (see [`Chord`]). Return `true` when handled;
    /// `false` lets the key continue on the plain [`KeyInput`] path.
    pub on_chord: Option<fn(&mut S, Chord) -> bool>,
    /// Keys a terminal needs but [`Chord`] cannot carry (see [`RawChord`]):
    /// offered first while `wants_raw_ctrl` is true. `true` = consumed.
    pub on_raw_chord: Option<fn(&mut S, RawChord) -> bool>,
    /// Polled every frame (and after every input): a focus change the app
    /// wants, e.g. the first item of a menu it just opened. See
    /// [`FocusRequest`]; the runtime applies it as soon as the target exists.
    pub focus_request: Option<fn(&mut S) -> Option<FocusRequest>>,
    /// Polled every frame: receives the focused element key as the runtime
    /// sees it, so the app's read state always mirrors focus (not only on
    /// transitions like `on_focus_change`).
    pub focus_read: Option<fn(&mut S, Option<&str>)>,
    /// Polled every frame: messages the app wants announced. The runtime drains
    /// them into [`lumen_ui::Runtime::announce`] in order (one drain per frame).
    pub announce: Option<fn(&mut S) -> Vec<Announce>>,
    /// The caret rectangle (logical px) the platform's candidate window
    /// should anchor to, for apps that draw their own text fields. Text inputs
    /// made with `El::text_input` report their caret on their own.
    pub ime_cursor_area: Option<fn(&S) -> Option<lumen_ui::Rect>>,
    /// Whether the platform input method should be active for the current
    /// focus (default: always). A terminal-less, text-less screen can turn it
    /// off so Korean/Japanese/Chinese input sources do not start compositions
    /// nobody displays.
    pub wants_ime: Option<fn(&S) -> bool>,
    pub on_resize: Option<fn(&mut S, f32, f32)>,
    pub on_hover: Option<fn(&mut S, Option<String>)>,
    /// Called on every pointer move; the view is rebuilt after each call. Prefer
    /// [`AppSpec::on_pointer_move_changed`] unless every move changes the view.
    pub on_pointer_move: Option<fn(&mut S, f32, f32)>,
    /// Like `on_pointer_move`, but the callback reports whether it changed
    /// anything visible (a drag, a live preview); the view is rebuilt only then.
    /// Hover changes always rebuild on their own.
    pub on_pointer_move_changed: Option<fn(&mut S, f32, f32) -> bool>,
    pub on_pointer_down: Option<fn(&mut S, f32, f32, Option<String>)>,
    /// Like `on_pointer_down` with modifiers and a click count (see
    /// [`PointerDown`]). Called right after `on_pointer_down` when both are set.
    pub on_pointer_down_ext: Option<fn(&mut S, PointerDown)>,
    /// Called for a middle-button press with the hit key under the pointer (tab close, etc.).
    pub on_pointer_middle: Option<fn(&mut S, f32, f32, Option<String>)>,
    pub on_pointer_up: Option<fn(&mut S, f32, f32, Option<String>)>,
    /// Two-finger pinch/trackpad magnification: pointer position and magnification delta.
    pub on_pinch: Option<fn(&mut S, f32, f32, f32)>,
    pub on_context: Option<fn(&mut S, f32, f32, Option<String>)>,
    /// The Menu key or Shift+F10: position and key of the focused element, and whether it takes
    /// typed text. Without it the request goes to [`AppSpec::on_context`].
    pub on_keyboard_context: Option<fn(&mut S, f32, f32, Option<String>, bool)>,
    /// A key the app wants delivered to the focused element, asked for after each frame (an
    /// edit-menu row: the menu has closed and focus is back on the field).
    pub queued_key: Option<fn(&mut S) -> Option<KeyInput>>,
    pub on_file_drop: Option<fn(&mut S, std::path::PathBuf)>,
    /// Like [`AppSpec::on_file_drop`], with the window pointer position at the drop.
    pub on_file_drop_at: Option<fn(&mut S, std::path::PathBuf, f32, f32)>,
    /// An OS drag hovered a file over the window (`None` when it left); pointer position.
    pub on_file_hover: Option<fn(&mut S, Option<std::path::PathBuf>, f32, f32)>,
    pub on_focus_change: Option<fn(&mut S, Option<&str>)>,
    /// Called when the OS window gains or loses focus (foreground vs background).
    pub on_window_focus: Option<fn(&mut S, bool)>,
    /// macOS: the system handed the running app files ("Open With", a Dock drop) or a link of a
    /// scheme it registers. The window is raised afterwards. Other platforms pass them as
    /// command-line arguments instead.
    pub on_open_request: Option<fn(&mut S, OpenRequest)>,
    pub window_command: Option<fn(&mut S) -> Option<WindowCommand>>,
    /// The count on the application's Dock icon; see [`AppSpec::dock_badge`].
    pub dock_badge: Option<fn(&S) -> usize>,
    /// Asked before the window closes or the app quits from the window, menu or a
    /// [`WindowCommand::Close`]. Return `false` to stay open (for example to show a prompt about
    /// unsaved work); request [`WindowCommand::Close`] again once the user has answered.
    pub on_close_request: Option<fn(&mut S) -> bool>,
    /// See [`AppSpec::on_exit`].
    pub on_exit: Option<fn(&mut S)>,
    /// macOS: the native menu bar. Polled (throttled) while the window is alive; the host builds
    /// and updates the system menu from it and routes a chosen row to [`AppSpec::on_menu`].
    /// Other platforms ignore it (the app keeps its own in-window menu).
    pub native_menu: Option<fn(&S) -> lumen_input::NativeMenuBar>,
    /// A native menu row of kind `Action` was chosen: its id.
    pub on_menu: Option<fn(&mut S, &str)>,
    /// Called once the window exists: `true` when the system menu bar was installed (the app can
    /// hide its own bar), `false` on platforms or runs without one.
    pub on_native_menu: Option<fn(&mut S, bool)>,
    /// Polled every frame: the app wants a translucent, blurred window background (macOS,
    /// Windows 11, Wayland with KDE blur, X11 with KWin). The renderer then clears to
    /// transparent; the app paints translucent chrome fills.
    pub window_translucent: Option<fn(&S) -> bool>,
    /// Reports whether the translucent window is really in effect (`true`) or unavailable here.
    pub on_window_glass: Option<fn(&mut S, bool)>,
    /// The persisted translucency preference, read once before the window exists. Windows and
    /// Linux create the window transparent only when this is `true`; turning the preference on
    /// later needs a restart there.
    pub window_translucent_at_launch: Option<fn() -> bool>,
    /// Reports what the system can do and why not: called when the probe finishes and whenever
    /// the status changes. Codes are listed in [`GLASS_BACKEND_CODES`](crate::GLASS_BACKEND_CODES)
    /// and [`GLASS_BLOCKER_CODES`](crate::GLASS_BLOCKER_CODES).
    pub on_window_glass_status: Option<fn(&mut S, lumen_input::GlassStatus)>,
    /// Headless scenes only: run before the scene modifier, so the state can be cut off from
    /// the machine (scans, probes, host names) before the scene builds on it.
    pub before_scene: Option<fn(&mut S)>,
    /// Headless scenes only: run after the scene modifier so transient UI state can be reset.
    pub after_scene: Option<fn(&mut S)>,
    /// Headless command-line runs only: why the scene could not be built (a file that never
    /// opened). The run then fails instead of writing an image of the wrong screen.
    pub scene_failure: Option<fn(&S) -> Option<String>>,
    /// Title and message, in the user's language, of the native alert shown when no graphics
    /// setup works; the argument is the cause. Without it the alert is in English.
    pub startup_failure: Option<fn(&str) -> (String, String)>,
}

/// Something the system asked a running app to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenRequest {
    /// Files or folders.
    Files(Vec<std::path::PathBuf>),
    /// A link of a scheme the app's bundle registers. Unchecked input: the app decides what it
    /// accepts.
    Url(String),
}

impl<S: 'static> std::fmt::Debug for AppSpec<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppSpec")
            .field("title", &self.title)
            .field("description", &self.description)
            .field("size", &self.size)
            .field("scenes", &self.scenes.len())
            .field("custom_titlebar", &self.custom_titlebar)
            .field("window_radius", &self.window_radius)
            .finish_non_exhaustive()
    }
}

impl<S: 'static> Clone for AppSpec<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: 'static> Copy for AppSpec<S> {}

impl<S: 'static> AppSpec<S> {
    /// A spec with `title`, logical `size`, state factory and view; set the rest with the
    /// builder methods.
    pub const fn new(
        title: &'static str,
        size: (f32, f32),
        state: fn() -> S,
        view: ViewFn<S>,
    ) -> Self {
        Self {
            title,
            description: "",
            size,
            state,
            view,
            scenes: &[],
            on_key: None,
            on_scroll: None,
            on_scroll_at: None,
            on_tick: None,
            busy: None,
            settle: None,
            idle_poll: None,
            theme_dark: None,
            reduce_motion: None,
            ui_zoom: None,
            wants_raw_tab: None,
            wants_raw_ctrl: None,
            wants_raw_escape: None,
            custom_titlebar: false,
            window_radius: 0.0,
            window_outline: None,
            wants_text_input: None,
            on_chord: None,
            on_raw_chord: None,
            focus_request: None,
            focus_read: None,
            announce: None,
            ime_cursor_area: None,
            wants_ime: None,
            on_resize: None,
            on_hover: None,
            on_pointer_move: None,
            on_pointer_move_changed: None,
            on_pointer_down: None,
            on_pointer_down_ext: None,
            on_pointer_middle: None,
            on_pointer_up: None,
            on_pinch: None,
            on_context: None,
            on_keyboard_context: None,
            queued_key: None,
            on_file_drop: None,
            on_file_drop_at: None,
            on_file_hover: None,
            on_focus_change: None,
            on_window_focus: None,
            on_open_request: None,
            window_command: None,
            dock_badge: None,
            on_close_request: None,
            on_exit: None,
            native_menu: None,
            on_menu: None,
            on_native_menu: None,
            window_translucent: None,
            on_window_glass: None,
            window_translucent_at_launch: None,
            on_window_glass_status: None,
            before_scene: None,
            after_scene: None,
            scene_failure: None,
            startup_failure: None,
        }
    }

    /// One-line description shown in `--help`.
    pub const fn description(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    /// Named scene modifiers for `--scene NAME`.
    pub const fn scenes(mut self, scenes: SceneList<S>) -> Self {
        self.scenes = scenes;
        self
    }

    /// Headless scenes only: called before the scene modifier (e.g. to stop live scans).
    pub const fn before_scene(mut self, callback: fn(&mut S)) -> Self {
        self.before_scene = Some(callback);
        self
    }

    /// Headless scenes only: called after the scene modifier (e.g. to clear transient status).
    pub const fn after_scene(mut self, callback: fn(&mut S)) -> Self {
        self.after_scene = Some(callback);
        self
    }

    /// Headless command-line runs only: see [`AppSpec::scene_failure`].
    pub const fn scene_failure(mut self, callback: fn(&S) -> Option<String>) -> Self {
        self.scene_failure = Some(callback);
        self
    }

    /// Callback for plain key presses (see [`KeyInput`]).
    pub const fn on_key(mut self, callback: fn(&mut S, KeyInput)) -> Self {
        self.on_key = Some(callback);
        self
    }

    /// Hide the native title bar (macOS); see [`AppSpec::custom_titlebar`].
    pub const fn custom_titlebar(mut self, enabled: bool) -> Self {
        self.custom_titlebar = enabled;
        self
    }

    /// Callback for pointer presses with modifiers and click count; see [`AppSpec::on_pointer_down_ext`].
    pub const fn on_pointer_down_ext(mut self, callback: fn(&mut S, PointerDown)) -> Self {
        self.on_pointer_down_ext = Some(callback);
        self
    }

    /// Callback for middle-button presses with the hit key under the pointer.
    pub const fn on_pointer_middle(
        mut self,
        callback: fn(&mut S, f32, f32, Option<String>),
    ) -> Self {
        self.on_pointer_middle = Some(callback);
        self
    }

    /// Corner radius of the borderless window; see [`AppSpec::window_radius`].
    pub const fn window_radius(mut self, radius: f32) -> Self {
        self.window_radius = radius;
        self
    }

    /// Ring colour inside the rounded window edge; see [`AppSpec::window_outline`].
    pub const fn window_outline(mut self, color: Color) -> Self {
        self.window_outline = Some(color);
        self
    }

    /// Callback for key chords with modifiers; see [`AppSpec::on_chord`].
    pub const fn on_chord(mut self, callback: fn(&mut S, Chord) -> bool) -> Self {
        self.on_chord = Some(callback);
        self
    }

    /// Callback for raw terminal chords; see [`AppSpec::on_raw_chord`].
    pub const fn on_raw_chord(mut self, callback: fn(&mut S, RawChord) -> bool) -> Self {
        self.on_raw_chord = Some(callback);
        self
    }

    /// Poll for a focus change the app wants; see [`AppSpec::focus_request`].
    pub const fn focus_request(mut self, callback: fn(&mut S) -> Option<FocusRequest>) -> Self {
        self.focus_request = Some(callback);
        self
    }

    /// Read the current focused key into app state once per frame.
    pub const fn focus_read(mut self, callback: fn(&mut S, Option<&str>)) -> Self {
        self.focus_read = Some(callback);
        self
    }

    /// Poll for messages to announce to assistive technology; see [`AppSpec::announce`].
    pub const fn announce(mut self, callback: fn(&mut S) -> Vec<Announce>) -> Self {
        self.announce = Some(callback);
        self
    }

    /// Caret rectangle for the IME candidate window; see [`AppSpec::ime_cursor_area`].
    pub const fn ime_cursor_area(mut self, callback: fn(&S) -> Option<lumen_ui::Rect>) -> Self {
        self.ime_cursor_area = Some(callback);
        self
    }

    /// Whether the input method should be active; see [`AppSpec::wants_ime`].
    pub const fn wants_ime(mut self, callback: fn(&S) -> bool) -> Self {
        self.wants_ime = Some(callback);
        self
    }

    /// Whether the app is editing text; see [`AppSpec::wants_text_input`].
    pub const fn wants_text_input(mut self, callback: fn(&S) -> bool) -> Self {
        self.wants_text_input = Some(callback);
        self
    }

    /// Callback for wheel or trackpad scrolling the app handles, with the delta.
    pub const fn on_scroll(mut self, callback: fn(&mut S, f32)) -> Self {
        self.on_scroll = Some(callback);
        self
    }

    /// Like [`AppSpec::on_scroll`], also given the pointer position: `x`, `y`, then the delta.
    /// Takes precedence over `on_scroll`.
    pub const fn on_scroll_at(mut self, callback: fn(&mut S, f32, f32, f32)) -> Self {
        self.on_scroll_at = Some(callback);
        self
    }

    /// Callback run on each tick to poll background work. Return `true` while it did work, so
    /// headless runs tick again; the view is rebuilt after every call.
    pub const fn on_tick(mut self, callback: fn(&mut S) -> bool) -> Self {
        self.on_tick = Some(callback);
        self
    }

    /// Report that background work is pending, so the host polls at about frame rate.
    pub const fn busy(mut self, callback: fn(&S) -> bool) -> Self {
        self.busy = Some(callback);
        self
    }

    /// Headless runs (`--snap`, `--tree`, `--script`) call this after every tick: block until the
    /// background work that finishes on its own has landed, or the given budget is spent, and
    /// return `true` when any was in flight. A snapshot then shows the settled state however
    /// slowly the machine runs, instead of whatever had landed inside a fixed wall-clock budget.
    /// Work that never ends by itself (a live terminal, a running turn) is not waited for.
    pub const fn settle(mut self, callback: fn(&mut S, std::time::Duration) -> bool) -> Self {
        self.settle = Some(callback);
        self
    }

    /// Delay until the next idle wake-up; `None` schedules none.
    pub const fn idle_poll(mut self, callback: fn(&S) -> Option<std::time::Duration>) -> Self {
        self.idle_poll = Some(callback);
        self
    }

    /// Choose the dark or light theme from the state.
    pub const fn theme_dark(mut self, callback: fn(&S) -> bool) -> Self {
        self.theme_dark = Some(callback);
        self
    }

    /// Follow the state's reduced-motion preference.
    pub const fn reduce_motion(mut self, callback: fn(&S) -> bool) -> Self {
        self.reduce_motion = Some(callback);
        self
    }

    /// Scale the whole UI by the factor the state asks for (clamped to 0.5..=3.0 by the window).
    pub const fn ui_zoom(mut self, callback: fn(&S) -> f32) -> Self {
        self.ui_zoom = Some(callback);
        self
    }

    /// Deliver Tab to [`AppSpec::on_key`] instead of moving focus while this returns `true`.
    pub const fn wants_raw_tab(mut self, callback: fn(&S) -> bool) -> Self {
        self.wants_raw_tab = Some(callback);
        self
    }

    /// Deliver Ctrl chords as control bytes to [`AppSpec::on_key`] (terminal input) while this
    /// returns `true`.
    pub const fn wants_raw_ctrl(mut self, callback: fn(&S) -> bool) -> Self {
        self.wants_raw_ctrl = Some(callback);
        self
    }

    /// Deliver Escape to the app instead of clearing the visible focus ring while this returns `true`.
    pub const fn wants_raw_escape(mut self, callback: fn(&S) -> bool) -> Self {
        self.wants_raw_escape = Some(callback);
        self
    }

    /// Callback with the new logical width and height after a resize.
    pub const fn on_resize(mut self, callback: fn(&mut S, f32, f32)) -> Self {
        self.on_resize = Some(callback);
        self
    }

    /// Callback when the hovered element key changes (`None`: nothing hovered).
    pub const fn on_hover(mut self, callback: fn(&mut S, Option<String>)) -> Self {
        self.on_hover = Some(callback);
        self
    }

    /// Callback for every pointer move (logical px); see [`AppSpec::on_pointer_move`].
    pub const fn on_pointer_move(mut self, callback: fn(&mut S, f32, f32)) -> Self {
        self.on_pointer_move = Some(callback);
        self
    }

    /// Callback for pointer moves that reports whether it changed the view; see [`AppSpec::on_pointer_move_changed`].
    pub const fn on_pointer_move_changed(mut self, callback: fn(&mut S, f32, f32) -> bool) -> Self {
        self.on_pointer_move_changed = Some(callback);
        self
    }

    /// Callback for a pointer press: position and the key of the element under it.
    pub const fn on_pointer_down(mut self, callback: fn(&mut S, f32, f32, Option<String>)) -> Self {
        self.on_pointer_down = Some(callback);
        self
    }

    /// Callback for a pointer release: position and the key of the element under it.
    pub const fn on_pointer_up(mut self, callback: fn(&mut S, f32, f32, Option<String>)) -> Self {
        self.on_pointer_up = Some(callback);
        self
    }

    /// Callback for a trackpad pinch magnification gesture: pointer position and delta.
    pub const fn on_pinch(mut self, callback: fn(&mut S, f32, f32, f32)) -> Self {
        self.on_pinch = Some(callback);
        self
    }

    /// Callback for a context (secondary) click: position and the key of the element under it.
    pub const fn on_context(mut self, callback: fn(&mut S, f32, f32, Option<String>)) -> Self {
        self.on_context = Some(callback);
        self
    }

    /// Callback for the keyboard route to a context menu, see [`AppSpec::on_keyboard_context`].
    pub const fn on_keyboard_context(
        mut self,
        callback: fn(&mut S, f32, f32, Option<String>, bool),
    ) -> Self {
        self.on_keyboard_context = Some(callback);
        self
    }

    /// Source of keys the app asks to deliver, see [`AppSpec::queued_key`].
    pub const fn queued_key(mut self, callback: fn(&mut S) -> Option<KeyInput>) -> Self {
        self.queued_key = Some(callback);
        self
    }

    /// Callback for a file dropped on the window.
    pub const fn on_file_drop(mut self, callback: fn(&mut S, std::path::PathBuf)) -> Self {
        self.on_file_drop = Some(callback);
        self
    }

    /// Localize the graphics failure alert; see [`AppSpec::startup_failure`].
    pub const fn on_startup_failure(mut self, text: fn(&str) -> (String, String)) -> Self {
        self.startup_failure = Some(text);
        self
    }

    /// Callback for a file dropped on the window with the pointer position.
    pub const fn on_file_drop_at(
        mut self,
        callback: fn(&mut S, std::path::PathBuf, f32, f32),
    ) -> Self {
        self.on_file_drop_at = Some(callback);
        self
    }

    /// Callback when an OS file drag enters, moves over or leaves the window.
    pub const fn on_file_hover(
        mut self,
        callback: fn(&mut S, Option<std::path::PathBuf>, f32, f32),
    ) -> Self {
        self.on_file_hover = Some(callback);
        self
    }

    /// Callback when the focused element key changes (`None`: nothing focused).
    pub const fn on_focus_change(mut self, callback: fn(&mut S, Option<&str>)) -> Self {
        self.on_focus_change = Some(callback);
        self
    }

    /// Callback when the OS window gains (`true`) or loses (`false`) focus.
    pub const fn on_window_focus(mut self, callback: fn(&mut S, bool)) -> Self {
        self.on_window_focus = Some(callback);
        self
    }

    /// Show a count on the Dock icon; zero clears it. Only macOS has one here.
    pub const fn dock_badge(mut self, count: fn(&S) -> usize) -> Self {
        self.dock_badge = Some(count);
        self
    }

    /// Poll for a window command the app wants (see [`WindowCommand`]).
    pub const fn window_command(mut self, callback: fn(&mut S) -> Option<WindowCommand>) -> Self {
        self.window_command = Some(callback);
        self
    }

    /// Receive the files and links the system hands the app; see [`AppSpec::on_open_request`].
    pub const fn on_open_request(mut self, callback: fn(&mut S, OpenRequest)) -> Self {
        self.on_open_request = Some(callback);
        self
    }

    /// Called once when a running window's event loop ends. On macOS a system `terminate:` ends
    /// the process without returning from [`run`], so this is the last code that runs.
    pub const fn on_exit(mut self, callback: fn(&mut S)) -> Self {
        self.on_exit = Some(callback);
        self
    }

    /// Veto or allow a close request; see [`AppSpec::on_close_request`].
    pub const fn on_close_request(mut self, callback: fn(&mut S) -> bool) -> Self {
        self.on_close_request = Some(callback);
        self
    }

    /// Provide the native (system) menu bar model; see [`AppSpec::native_menu`].
    pub const fn native_menu(mut self, callback: fn(&S) -> lumen_input::NativeMenuBar) -> Self {
        self.native_menu = Some(callback);
        self
    }

    /// Callback for a chosen native menu action id; see [`AppSpec::on_menu`].
    pub const fn on_menu(mut self, callback: fn(&mut S, &str)) -> Self {
        self.on_menu = Some(callback);
        self
    }

    /// Learn whether the native menu bar is active; see [`AppSpec::on_native_menu`].
    pub const fn on_native_menu(mut self, callback: fn(&mut S, bool)) -> Self {
        self.on_native_menu = Some(callback);
        self
    }

    /// Ask for a translucent blurred window background; see [`AppSpec::window_translucent`].
    pub const fn window_translucent(mut self, callback: fn(&S) -> bool) -> Self {
        self.window_translucent = Some(callback);
        self
    }

    /// Learn whether translucency is in effect; see [`AppSpec::on_window_glass`].
    pub const fn on_window_glass(mut self, callback: fn(&mut S, bool)) -> Self {
        self.on_window_glass = Some(callback);
        self
    }

    /// Read the translucency preference before the window is created; see
    /// [`AppSpec::window_translucent_at_launch`].
    pub const fn window_translucent_at_launch(mut self, read: fn() -> bool) -> Self {
        self.window_translucent_at_launch = Some(read);
        self
    }

    /// Learn the translucency status; see [`AppSpec::on_window_glass_status`].
    pub const fn on_window_glass_status(
        mut self,
        callback: fn(&mut S, lumen_input::GlassStatus),
    ) -> Self {
        self.on_window_glass_status = Some(callback);
        self
    }
}

/// Entry point used by desktop apps. Parses tooling flags (`--snap`, `--tree`,
/// `--script`, `--scene`, `--size`, `--at`, `--scale`) and otherwise opens a
/// native GPU window. A failure ends the process with status 1.
pub fn run<S: 'static>(spec: AppSpec<S>) {
    if !try_run(spec) {
        std::process::exit(1);
    }
}

/// [`run`] for an app with something left to do after a failure: returns false, with the reason
/// on stderr, instead of ending the process.
#[must_use = "a failed run should end the process with an error"]
pub fn try_run<S: 'static>(spec: AppSpec<S>) -> bool {
    let result = run_inner(&spec);
    if let Err(error) = &result {
        let program = if spec.title.trim().is_empty() {
            "lumen"
        } else {
            spec.title
        };
        eprintln!("{program}: {error}");
    }
    result.is_ok()
}

fn run_inner<S: 'static>(spec: &AppSpec<S>) -> Result<(), RunError> {
    let options = parse_args(spec.size)?;
    if options.version {
        #[allow(clippy::print_stdout, reason = "`--version` prints the version line")]
        {
            println!("{}", version_text());
        }
        return Ok(());
    }
    if options.help {
        #[allow(clippy::print_stdout, reason = "`--help` prints the usage text")]
        {
            print!("{}", help_text(spec.title, spec.description));
        }
        return Ok(());
    }
    // Overlap the font scan with the setup that follows (window and GPU, or the
    // app's state and view in headless runs).
    crate::host::install_host_services();
    lumen_render::prewarm_fonts();
    if options.headless() {
        if options.snap.is_some() {
            // Headless layout measures text (and waits for the font system) before
            // the snapshot renders; open the GPU device in parallel with that wait.
            lumen_render::prewarm_headless_device();
        }
        return run_headless(spec, &options);
    }
    crate::window::run_window(spec, options.size, options.scene.as_deref())
        .inspect_err(|error| crate::startup_alert::show(spec, error))
}
