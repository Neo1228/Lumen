use crate::el::El;
use crate::geometry::{Motion, Rect};
use crate::layout::LayoutCx;
use crate::scene::{Scene, build_scene_into};
use crate::theme::{Theme, tok};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::time::Instant;

mod a11y;
mod animate;
mod animate_collapse;
mod animate_enter;
mod animate_fade;
mod animate_fill;
mod animate_flash;
mod animate_pulse;
mod animate_shimmer;
pub(crate) mod animate_spec;
mod animate_spin;
mod animate_sweep;
mod animate_turn;
mod blink;
mod build;
mod focus;
mod input;
pub(crate) mod pointer;
mod press;
mod scroll;
mod spring;

pub use animate_spec::{
    DURATION_BASE, DURATION_FAST, DURATION_MEDIUM, DURATION_SLOW, Easing, Enter, Flash, FlashStop,
    SCROLLBAR_IDLE, SHIMMER_PERIOD, SKELETON_PERIOD, SPIN_SMOOTH, SPINNER_PERIOD, SPINNER_STEPS,
    SWEEP_LAYERS, Transition, loop_phase, transitions,
};
pub use focus::{FOCUS_REQUEST_FRAMES, contrast_ratio};

/// Longest slice of a frame, in seconds, that spring motion integrates in one step.
pub const MOTION_STEP_MAX: f32 = 0.05;
pub use scroll::{SCROLL_LINE_PX, ScrollKey};

/// Host facts the runtime needs: the system appearance and the display scale.
#[derive(Clone, Copy, Debug)]
pub struct Env {
    pub system_dark: bool,
    pub scale: f32,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            system_dark: true,
            scale: 1.0,
        }
    }
}

/// Context passed to the view function.
pub struct Cx<S> {
    pub theme: Theme,
    _state: PhantomData<fn(&mut S)>,
}

impl<S> Cx<S> {
    /// A context for `theme`.
    #[must_use]
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            _state: PhantomData,
        }
    }
}

impl<S> std::fmt::Debug for Cx<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cx").field("theme", &self.theme).finish()
    }
}

/// A message for assistive technology that is not tied to an element
/// ([`Runtime::announce`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub text: String,
    /// Interrupt what the screen reader is saying.
    pub assertive: bool,
}

/// The view function: builds the element tree from the state.
pub type ViewFn<S> = fn(&S, &mut Cx<S>) -> El;

struct MotionTrack {
    motion: Motion,
    x: f32,
    vx: f32,
    y: f32,
    vy: f32,
    tx: f32,
    ty: f32,
    generation: u64,
}

struct FocusFrame {
    from_layer: u8,
    key: Option<String>,
    visible: bool,
}

/// Retained UI runtime: runs the view, lays out the tree, keeps focus, hover, scroll,
/// motion and text-editing state, and routes input to handlers over the state `S`.
pub struct Runtime<S: 'static> {
    state: S,
    view: ViewFn<S>,
    width: f32,
    height: f32,
    env: Env,
    theme: Theme,
    /// Bumped by `set_theme`; measurement keys on it so font/scale/theme
    /// invalidations cannot serve stale widths.
    theme_revision: u64,
    tree: Option<El>,
    /// Debug tree dump, built on first read after each scene rebuild (the
    /// per-node text formatting is skipped on the hot path).
    tree_text: OnceCell<String>,
    scene: Scene,
    /// [`Scene::render_hash`], computed on first read after each rebuild.
    render_hash: Cell<Option<u64>>,
    /// Text buffers recycled across scene rebuilds.
    text_pool: RefCell<Vec<String>>,
    /// Highest `layer` among `scene.hits` (lets hit tests stop early).
    hit_max_layer: u8,
    /// Seconds of real time summed over [`Runtime::frame`]: blink and animation clocks. Physics
    /// steps are bounded separately ([`MOTION_STEP_MAX`]).
    time: f64,
    dirty: bool,
    scene_dirty: bool,
    scene_revision: u64,
    motions: HashMap<String, MotionTrack>,
    motion_generation: u64,
    pressed: Option<String>,
    hovered: Option<String>,
    pointer: Option<(f32, f32)>,
    focus_key: Option<String>,
    /// Layer and top edge of the focused element at the last rebuild that still had it: where
    /// Tab resumes after a windowed list drops the row.
    focus_at: Option<(u8, f32)>,
    focus_visible: bool,
    /// Application focus request waiting for its target: key, rebuilds left.
    pending_focus: Option<(String, u8)>,
    /// A focus-by-id request waiting for its target to appear.
    pending_focus_id: Option<(crate::TreeId, u8)>,
    active_layer: u8,
    focus_stack: Vec<FocusFrame>,
    /// Horizontal scroll offsets by element key (clamped at layout).
    scroll_x: HashMap<String, f32>,
    scroll_drag: Option<scroll::ScrollDrag>,
    scroll_hover: Option<String>,
    /// Editing state of the text inputs by key.
    fields: HashMap<String, input::FieldState>,
    input_drag: Option<input::InputDrag>,
    /// Where a dragged text would land: input key and byte offset.
    drop_caret: Option<(String, usize)>,
    /// Blinking carets of the retained scene and their clock.
    blink: blink::Blinkers,
    /// Accessibility preference: no caret blink, no spring motion, no scroll smoothing.
    reduce_motion: bool,
    /// Timed fades of hover tint, press tint, focus ring and scrollbar thumbs.
    fades: animate_fade::Fades,
    /// The current frame has zero length: fades land at once (settled captures).
    instant_frame: bool,
    /// Overlay scrollbars fade out after [`SCROLLBAR_IDLE`] without activity.
    scrollbar_autohide: bool,
    /// Runtime time of the last scroll, thumb hover or drag.
    scroll_activity: f64,
    /// Fills of the pulsing loading rects as built ([`crate::El::pulse`]).
    pulse_saved: Vec<crate::geometry::Color>,
    /// Rotation of the spinning icons as built ([`crate::El::spin`]).
    spin_base: Vec<f32>,
    /// Enter and exit motion of the retained scene ([`crate::El::enter`]).
    enters: animate_enter::Enters,
    /// Eased rotation of the icons marked [`crate::El::rotate_eased`].
    turns: animate_turn::Turns,
    /// Fill transitions of [`crate::El::fade_fill`] elements by key.
    fill_fades: animate_fill::FillFades,
    /// Keyframed flashes of [`crate::El::flash`] elements by key.
    flashes: animate_flash::Flashes,
    /// Collapsible height reveals of [`crate::El::collapse`] elements by key.
    collapses: animate_collapse::Collapses,
    announcements: Vec<Announcement>,
    /// When the last frame had built its view tree; `None` until a host asks for frame timing.
    committed_at: Option<Instant>,
}

impl<S: 'static> std::fmt::Debug for Runtime<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("size", &(self.width, self.height))
            .field("env", &self.env)
            .field("dirty", &self.dirty)
            .field("hits", &self.scene.hits.len())
            .field("focus_key", &self.focus_key)
            .finish_non_exhaustive()
    }
}

/// Sizes of the runtime's retained caches, for bounded-growth tests.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CacheCounts {
    pub(crate) text_pool: usize,
    pub(crate) texts: usize,
    pub(crate) rects: usize,
    pub(crate) hits: usize,
    pub(crate) motions: usize,
    pub(crate) fields: usize,
    pub(crate) scroll_x: usize,
    pub(crate) focus_stack: usize,
}

fn sanitize_dimension(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        1.0
    }
}

impl<S: 'static> Runtime<S> {
    /// Build a runtime over `state` with the view `view` in a `size` (logical px) window,
    /// and run the first layout.
    pub fn new(state: S, view: ViewFn<S>, size: (f32, f32), env: Env) -> Self {
        let mut env = env;
        if !env.scale.is_finite() || env.scale <= 0.0 {
            env.scale = 1.0;
        }
        let theme = tok::theme(env.system_dark);
        let mut runtime = Self {
            state,
            view,
            width: sanitize_dimension(size.0),
            height: sanitize_dimension(size.1),
            env,
            theme,
            theme_revision: 0,
            tree: None,
            tree_text: OnceCell::new(),
            scene: Scene::default(),
            render_hash: Cell::new(None),
            text_pool: RefCell::default(),
            hit_max_layer: 0,
            time: 0.0,
            dirty: true,
            scene_dirty: true,
            scene_revision: 0,
            motions: HashMap::new(),
            motion_generation: 0,
            pressed: None,
            hovered: None,
            pointer: None,
            focus_key: None,
            focus_at: None,
            focus_visible: false,
            pending_focus: None,
            pending_focus_id: None,
            active_layer: 0,
            focus_stack: Vec::new(),
            scroll_x: HashMap::new(),
            scroll_drag: None,
            scroll_hover: None,
            fields: HashMap::new(),
            input_drag: None,
            drop_caret: None,
            blink: blink::Blinkers::default(),
            reduce_motion: false,
            fades: animate_fade::Fades::default(),
            instant_frame: true,
            scrollbar_autohide: false,
            scroll_activity: 0.0,
            pulse_saved: Vec::new(),
            spin_base: Vec::new(),
            enters: animate_enter::Enters::default(),
            turns: animate_turn::Turns::default(),
            fill_fades: animate_fill::FillFades::default(),
            flashes: animate_flash::Flashes::default(),
            collapses: animate_collapse::Collapses::default(),
            announcements: Vec::new(),
            committed_at: None,
        };
        runtime.commit();
        runtime.rebuild_scene();
        runtime
    }

    /// The app state.
    pub const fn state(&self) -> &S {
        &self.state
    }

    /// The app state for mutation; marks the view dirty.
    pub const fn state_mut(&mut self) -> &mut S {
        self.dirty = true;
        &mut self.state
    }

    /// The app state for mutation without marking the view dirty (hosts that sync state in).
    pub const fn state_mut_clean(&mut self) -> &mut S {
        &mut self.state
    }

    /// Rebuild the view on the next frame.
    pub const fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Tell assistive technology something happened that is not a change of
    /// an element ("3 results", "File saved"). Delivered with the next
    /// accessibility update; at most the 16 newest are kept.
    pub fn announce(&mut self, text: &str, assertive: bool) {
        if text.trim().is_empty() {
            return;
        }
        if self.announcements.len() == 16 {
            self.announcements.remove(0);
        }
        self.announcements.push(Announcement {
            text: text.to_owned(),
            assertive,
        });
    }

    /// Announcements queued since the last call (the host forwards them).
    pub fn take_announcements(&mut self) -> Vec<Announcement> {
        std::mem::take(&mut self.announcements)
    }

    /// Whether the view must be rebuilt on the next frame.
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The scene of the last layout.
    pub const fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Window size in logical px.
    pub const fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    /// Turn reduced motion on or off. Carets stay solid, springs snap to their targets and
    /// scroll offsets apply immediately.
    pub fn set_reduce_motion(&mut self, reduce: bool) {
        if self.reduce_motion != reduce {
            self.reduce_motion = reduce;
            self.dirty = true;
            if reduce {
                for track in self.motions.values_mut() {
                    track.x = track.tx;
                    track.y = track.ty;
                    track.vx = 0.0;
                    track.vy = 0.0;
                }
            }
        }
    }

    /// Whether reduced motion is active.
    pub const fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    /// Key of the element currently held down by the pointer, if any.
    pub fn pressed_key(&self) -> Option<&str> {
        self.pressed.as_deref()
    }

    /// The host environment.
    pub const fn env(&self) -> Env {
        self.env
    }

    /// The active theme.
    pub const fn theme(&self) -> Theme {
        self.theme
    }

    /// Install this runtime's measurement context on the calling thread.
    pub(super) fn sync_text_measure_context(&self) {
        lumen_input::set_text_measure_context(self.env.scale, self.theme_revision);
    }

    /// Resize the window (logical px) and lay out again.
    pub fn resize(&mut self, width: f32, height: f32) {
        let width = sanitize_dimension(width);
        let height = sanitize_dimension(height);
        if width == self.width && height == self.height {
            return;
        }
        self.width = width;
        self.height = height;
        self.rebuild_scene();
    }

    /// Switch to the dark or light theme.
    pub fn set_theme(&mut self, dark: bool) {
        if self.theme.dark == dark && self.env.system_dark == dark {
            return;
        }
        self.theme = tok::theme(dark);
        self.env.system_dark = dark;
        self.theme_revision = self.theme_revision.wrapping_add(1);
        self.dirty = true;
        // Text measurement is shared with the renderer; font/scale/theme
        // changes are explicit invalidation points.
        lumen_input::invalidate_text_measure();
    }

    /// Update the display scale factor reported in [`Env`].
    pub fn set_scale(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 && scale != self.env.scale {
            self.env.scale = scale;
            self.dirty = true;
            lumen_input::invalidate_text_measure();
        }
    }

    /// Advance one frame. `dt` is the real time since the previous frame, however long: the
    /// runtime clock (caret blink, [`Runtime::time`]) follows it, while spring motion integrates
    /// at most [`MOTION_STEP_MAX`] of it so a long idle gap cannot make a transition jump.
    /// Returns whether the scene changed.
    pub fn frame(&mut self, dt: f32) -> bool {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.time += f64::from(dt);
        self.instant_frame = dt <= 0.0;
        self.start_blink_frame();
        let was_dirty = self.dirty;
        if was_dirty {
            self.commit();
        }
        if let Some(committed) = &mut self.committed_at {
            *committed = Instant::now();
        }
        let moved = self.step_motions(dt.min(MOTION_STEP_MAX));
        let moved = self.step_fades() || moved;
        let collapse_moved = self.step_collapses(self.time);
        if was_dirty || moved || collapse_moved {
            self.rebuild_scene();
        } else {
            // A caret flip alone patches the retained scene: no view, no layout.
            self.sync_blink();
            self.sync_pulse();
            self.sync_spin();
            self.sync_enters();
            self.sync_shimmer();
            self.sync_sweep();
            self.sync_flashes();
        }
        std::mem::take(&mut self.scene_dirty)
    }

    /// Record, from the next frame on, when the view tree is built (frame timing).
    pub fn mark_commits(&mut self) {
        self.committed_at.get_or_insert_with(Instant::now);
    }

    /// The time [`Runtime::frame`] finished building the view tree, when marking is on.
    pub const fn committed_at(&self) -> Option<Instant> {
        self.committed_at
    }

    /// Seconds of real time the runtime has been advanced by.
    pub const fn time(&self) -> f64 {
        self.time
    }

    /// Counter bumped whenever the scene changes (rebuild or caret blink patch).
    pub const fn scene_revision(&self) -> u64 {
        self.scene_revision
    }

    /// [`Scene::render_hash`] of the current scene (cached until the next
    /// rebuild). A rebuild that changes nothing painted keeps the hash, so a
    /// host can skip drawing it.
    pub fn render_hash(&self) -> u64 {
        if let Some(hash) = self.render_hash.get() {
            return hash;
        }
        let hash = self.scene.render_hash();
        self.render_hash.set(Some(hash));
        hash
    }

    /// Indented dump of the laid-out element tree (kinds, keys, roles, rects).
    pub fn tree_text(&self) -> &str {
        self.tree_text.get_or_init(|| self.traced_layout().tree)
    }

    /// Every laid-out element of the current tree, in pre-order with unrounded rects.
    #[must_use]
    pub fn layout_nodes(&self) -> Vec<crate::scene::LayoutNode> {
        self.traced_layout().nodes
    }

    /// One layout pass of the current tree with the trace on.
    fn traced_layout(&self) -> Scene {
        let mut traced = Scene::default();
        let Some(tree) = self.tree.as_ref() else {
            return traced;
        };
        let motions = &self.motions;
        let scroll_x = &self.scroll_x;
        let collapses = &self.collapses;
        let now = self.time;
        let cx = LayoutCx {
            lookup_motion: &|key| motions.get(key).map(|track| [track.x, track.y]),
            lookup_scroll: &|key| scroll_x.get(key).copied().unwrap_or(0.0),
            lookup_collapse: &|key| collapses.shown(key, now),
            trace: true,
            text_pool: &RefCell::default(),
            lookup_field: &|_| None,
            viewport: Rect::new(0.0, 0.0, self.width.max(1.0), self.height.max(1.0)),
        };
        build_scene_into(tree, self.width, self.height, &cx, &mut traced);
        traced
    }

    /// Current sizes of the runtime's retained caches (bounded-growth tests).
    #[cfg(test)]
    pub(crate) fn cache_counts(&self) -> CacheCounts {
        CacheCounts {
            text_pool: self.text_pool.borrow().len(),
            texts: self.scene.texts.len(),
            rects: self.scene.rects.len(),
            hits: self.scene.hits.len(),
            motions: self.motions.len(),
            fields: self.fields.len(),
            scroll_x: self.scroll_x.len(),
            focus_stack: self.focus_stack.len(),
        }
    }

    /// Centre of the topmost hit target with `key` in the current scene, if any.
    pub fn find(&self, key: &str) -> Option<(f32, f32)> {
        self.presented(key).map(Rect::center)
    }

    /// Rect of the topmost hit target with `key` in the current scene (motion applied), if any.
    pub fn presented(&self, key: &str) -> Option<Rect> {
        self.top_hit_for_key(key).map(|hit| hit.rect)
    }
}
