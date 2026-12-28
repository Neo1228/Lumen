use crate::CursorKind;
use crate::window::WindowState;
use crate::window::wheel::{WheelDelta, route_wheel};
use lumen_ui::{Runtime, Scene};
use std::time::{Duration, Instant};
use winit::window::{CursorIcon, ResizeDirection};

impl<S: 'static> WindowState<S> {
    fn set_cursor(&mut self, x: f32, y: f32) {
        let scale = self.scale();
        self.cursor = (x / scale, y / scale);
    }

    pub(super) fn apply_cursor(&mut self, kind: CursorKind) {
        if self.edge_resize.is_some() {
            return;
        }
        if self.cursor_kind == kind && !self.cursor_stale {
            return;
        }
        self.cursor_stale = false;
        self.cursor_kind = kind;
        let icon = match kind {
            CursorKind::Default => CursorIcon::Default,
            CursorKind::Pointer => CursorIcon::Pointer,
            CursorKind::Text => CursorIcon::Text,
            CursorKind::Crosshair => CursorIcon::Crosshair,
            CursorKind::ResizeHorizontal => CursorIcon::ColResize,
            CursorKind::ResizeVertical => CursorIcon::RowResize,
            CursorKind::Grab => CursorIcon::Grab,
            CursorKind::Grabbing => CursorIcon::Grabbing,
        };
        self.window.set_cursor(icon);
    }

    pub(super) fn sync_hover(&mut self) {
        let next = self.runtime.hovered().map(str::to_owned);
        if next.as_deref() == self.last_hover.as_deref() {
            return;
        }
        if let Some(on_hover) = self.on_hover {
            on_hover(self.runtime.state_mut_clean(), next.clone());
            self.runtime.mark_dirty();
        }
        self.last_hover = next;
        self.window.request_redraw();
    }

    pub(super) fn clear_hover(&mut self) {
        self.apply_cursor(CursorKind::Default);
        let runtime_changed = self.runtime.clear_hover();
        let had_hover = self.last_hover.is_some();
        if !runtime_changed && !had_hover {
            return;
        }
        if let Some(on_hover) = self.on_hover {
            on_hover(self.runtime.state_mut_clean(), None);
            self.runtime.mark_dirty();
        }
        self.last_hover = None;
        self.window.request_redraw();
    }

    /// Edge-resize zone at the cursor. Only custom-chrome (non-macOS) windows
    /// lack OS resize borders; maximized/fullscreen windows never resize.
    fn edge_at_cursor(&self) -> Option<ResizeDirection> {
        if cfg!(target_os = "macos")
            || self.window.is_maximized()
            || self.window.fullscreen().is_some()
        {
            return None;
        }
        let (w, h) = self.runtime.size();
        let (cx, cy) = self.cursor;
        resize_direction_at(cx, cy, w, h, WINDOW_EDGE_PX)
    }

    fn sync_edge_cursor(&mut self) {
        let edge = self.edge_at_cursor();
        if edge == self.edge_resize {
            return;
        }
        self.edge_resize = edge;
        match edge {
            Some(direction) => self.window.set_cursor(resize_cursor_icon(direction)),
            None => self.cursor_stale = true,
        }
    }

    pub(super) fn cursor_moved(&mut self, x: f32, y: f32) {
        self.set_cursor(x, y);
        self.sync_edge_cursor();
        let (cx, cy) = self.cursor;
        if self.runtime.scrollbar_dragging() {
            // A thumb drag owns the pointer until release.
            self.runtime.scrollbar_pointer_move(cx);
            self.window.request_redraw();
            return;
        }
        if self.left_down
            && let Some((ox, oy)) = self.press_origin
            && (cx - ox).abs() + (cy - oy).abs() > 4.0
            && !self.drag_exceeded
        {
            self.drag_exceeded = true;
            self.runtime.cancel_press();
            self.window.request_redraw();
        }
        if self.left_down && self.runtime.input_pointer_move(cx, cy) {
            self.window.request_redraw();
        }
        let repaint = deliver_pointer_move(
            &mut self.runtime,
            self.on_pointer_move,
            self.on_pointer_move_changed,
            (cx, cy),
        );
        let hover_changed = self.runtime.pointer_move(cx, cy);
        let kind = self
            .runtime
            .hit_at(cx, cy)
            .map(|hit| cursor_kind_for(hit.key.as_deref(), hit.role.as_deref(), hit.press))
            .unwrap_or(CursorKind::Default);
        self.apply_cursor(kind);
        self.sync_hover();
        // A callback that changed something (drag, live preview) needs a frame
        // even when the hovered key did not change.
        if repaint || hover_changed {
            self.window.request_redraw();
        }
    }

    /// Middle-button press: hand the hit key under the pointer to the app's middle-click hook.
    pub(super) fn pointer_middle(&mut self) {
        let (cx, cy) = self.cursor;
        let hit = self.runtime.hit_at(cx, cy).and_then(|info| info.key);
        let callback_hit = hit.filter(|key| key != "titlebar.drag");
        if let Some(on_pointer_middle) = self.on_pointer_middle {
            on_pointer_middle(self.runtime.state_mut_clean(), cx, cy, callback_hit);
            self.runtime.mark_dirty();
        }
    }

    pub(super) fn pointer_down(&mut self) {
        self.sync_edge_cursor();
        if let Some(direction) = self.edge_resize
            && self.window.drag_resize_window(direction).is_ok()
        {
            // The OS owns the gesture; do not also deliver a click to the UI.
            return;
        }
        let (cx, cy) = self.cursor;
        if self.runtime.scrollbar_pointer_down(cx, cy) {
            // The scrollbar took the press (thumb drag or track page).
            self.window.request_redraw();
            return;
        }
        self.left_down = true;
        self.press_origin = Some(self.cursor);
        self.drag_exceeded = false;
        let info = self.runtime.hit_at(cx, cy);
        let titlebar_drag = starts_window_drag(info.as_ref());
        let hit = info.and_then(|info| info.key);
        let callback_hit = hit.clone().filter(|key| key != "titlebar.drag");
        self.runtime.set_pointer_focus(cx, cy);
        self.sync_focus_callback();
        if let Some(on_pointer_down) = self.on_pointer_down {
            on_pointer_down(self.runtime.state_mut_clean(), cx, cy, callback_hit.clone());
            self.runtime.mark_dirty();
        }
        let clicks = self.press_clicks.register(Instant::now(), (cx, cy));
        if self
            .runtime
            .input_pointer_down(cx, cy, clicks, self.modifiers.shift_key())
        {
            // A text input took the press: caret, selection or text drag.
            self.sync_focus_callback();
        }
        if let Some(on_pointer_down_ext) = self.on_pointer_down_ext {
            let mods = super::chord::mods_from_state(self.modifiers, cfg!(target_os = "macos"));
            on_pointer_down_ext(
                self.runtime.state_mut_clean(),
                crate::PointerDown {
                    x: cx,
                    y: cy,
                    key: callback_hit,
                    mods,
                    clicks,
                },
            );
            self.runtime.mark_dirty();
        }
        if cy < TITLEBAR_BAND_PX && titlebar_drag {
            if self.header_clicks.register(Instant::now(), (cx, cy)) {
                self.window.set_maximized(!self.window.is_maximized());
            } else {
                let _ = self.window.drag_window();
            }
        } else {
            self.header_clicks.reset();
        }
        self.runtime.pointer_down(cx, cy);
        self.apply_window_commands();
        self.window.request_redraw();
    }

    pub(super) fn pointer_up(&mut self) {
        if self.runtime.scrollbar_pointer_up() {
            self.left_down = false;
            self.window.request_redraw();
            return;
        }
        self.left_down = false;
        self.press_origin = None;
        let dragged = self.drag_exceeded;
        self.drag_exceeded = false;
        let (cx, cy) = self.cursor;
        self.runtime
            .input_pointer_up(cx, cy, self.modifiers.alt_key());
        let hit = self
            .runtime
            .hit_at(cx, cy)
            .and_then(|info| info.key)
            .filter(|key| key != "titlebar.drag");
        if let Some(on_pointer_up) = self.on_pointer_up {
            on_pointer_up(self.runtime.state_mut_clean(), cx, cy, hit);
            self.runtime.mark_dirty();
        }
        if dragged {
            self.runtime.cancel_press();
        } else {
            self.runtime.pointer_up(cx, cy);
        }
        self.apply_window_commands();
        self.window.request_redraw();
    }

    pub(super) fn context_click(&mut self) {
        let (cx, cy) = self.cursor;
        let hit = self.runtime.hit_at(cx, cy).and_then(|info| info.key);
        if let Some(on_context) = self.on_context {
            on_context(self.runtime.state_mut_clean(), cx, cy, hit);
            self.runtime.mark_dirty();
            self.apply_window_commands();
            self.window.request_redraw();
        }
    }

    /// Route a wheel event: scroll containers first, the app for the rest.
    pub(super) fn wheel(&mut self, wheel: WheelDelta) {
        let route = route_wheel(
            &mut self.runtime,
            self.cursor,
            wheel,
            self.modifiers.shift_key(),
        );
        if route.scrolled {
            self.window.request_redraw();
        }
        if let Some(delta) = route.app_delta {
            self.scroll(delta);
        }
    }

    pub(super) fn scroll(&mut self, delta: f32) {
        if let Some(on_scroll_at) = self.on_scroll_at {
            on_scroll_at(
                self.runtime.state_mut_clean(),
                self.cursor.0,
                self.cursor.1,
                delta,
            );
            self.runtime.mark_dirty();
            self.window.request_redraw();
        } else if let Some(on_scroll) = self.on_scroll {
            on_scroll(self.runtime.state_mut_clean(), delta);
            self.runtime.mark_dirty();
            self.window.request_redraw();
        }
        self.apply_window_commands();
    }
}

/// Height of the header band where an empty press drags the window.
pub(super) const TITLEBAR_BAND_PX: f32 = 36.0;

/// Detects a double press on the empty header (zoom / maximize).
#[derive(Debug, Default)]
pub(super) struct HeaderClicks {
    last: Option<(Instant, (f32, f32))>,
}

impl HeaderClicks {
    const WINDOW: Duration = Duration::from_millis(400);
    const SLOP_PX: f32 = 6.0;

    /// Record a header press; true when it completes a double press.
    pub(super) fn register(&mut self, now: Instant, at: (f32, f32)) -> bool {
        let double = self.last.is_some_and(|(then, from)| {
            now.saturating_duration_since(then) <= Self::WINDOW
                && (at.0 - from.0).abs() <= Self::SLOP_PX
                && (at.1 - from.1).abs() <= Self::SLOP_PX
        });
        self.last = if double { None } else { Some((now, at)) };
        double
    }

    pub(super) fn reset(&mut self) {
        self.last = None;
    }
}

/// Counts consecutive presses (1..=3) for double/triple click.
#[derive(Debug, Default)]
pub(super) struct ClickCounter {
    last: Option<(Instant, (f32, f32), u8)>,
}

impl ClickCounter {
    const WINDOW: Duration = Duration::from_millis(400);
    const SLOP_PX: f32 = 4.0;

    pub(super) fn register(&mut self, now: Instant, at: (f32, f32)) -> u8 {
        let count = match self.last {
            Some((then, from, n))
                if now.saturating_duration_since(then) <= Self::WINDOW
                    && (at.0 - from.0).abs() < Self::SLOP_PX
                    && (at.1 - from.1).abs() < Self::SLOP_PX
                    && n < 3 =>
            {
                n + 1
            }
            _ => 1,
        };
        self.last = Some((now, at, count));
        count
    }
}

/// Key of the app's explicit window-drag region.
pub(super) const TITLEBAR_DRAG_KEY: &str = "titlebar.drag";

/// A press in the title-bar band moves the window only on empty space or the
/// app's `titlebar.drag` region; any other hit (a tab, a button, a
/// pressable/focusable target) belongs to the app and never drags the window.
pub(super) fn starts_window_drag(hit: Option<&lumen_ui::HitInfo>) -> bool {
    match hit {
        None => true,
        Some(info) => info.key.as_deref() == Some(TITLEBAR_DRAG_KEY) && !info.press,
    }
}

pub(super) fn is_text_role(role: &str) -> bool {
    matches!(
        role.trim().to_ascii_lowercase().as_str(),
        "text"
            | "input"
            | "textbox"
            | "text-box"
            | "multiline"
            | "textarea"
            | "multiline-text-input"
            | "search"
            | "searchbox"
            | "search-input"
            | "password"
            | "password-input"
            | "email"
            | "email-input"
            | "number"
            | "number-input"
            | "url"
            | "url-input"
            | "tel"
            | "phone-input"
    )
}

/// Whether element `key` takes typed text: a runtime text input or a text-role target.
pub(crate) fn is_text_key<S: 'static>(runtime: &Runtime<S>, key: &str) -> bool {
    runtime.focused_input() == Some(key)
        || role_for_key(runtime.scene(), key).is_some_and(is_text_role)
}

pub(super) fn role_for_key<'a>(scene: &'a Scene, key: &str) -> Option<&'a str> {
    scene
        .hits
        .iter()
        .enumerate()
        .filter(|(_, hit)| hit.key.as_deref() == Some(key))
        .max_by_key(|(index, hit)| (hit.layer, *index))
        .and_then(|(_, hit)| hit.role.as_deref())
}

/// Logical rect where the IME candidate window should anchor: the focused
/// text-role hit target, or `None` when focus is not a text input.
pub(super) fn ime_area_for_focus(scene: &Scene, focused: Option<&str>) -> Option<lumen_ui::Rect> {
    let key = focused?;
    let (_, hit) = scene
        .hits
        .iter()
        .enumerate()
        .filter(|(_, hit)| hit.key.as_deref() == Some(key))
        .max_by_key(|(index, hit)| (hit.layer, *index))?;
    if !hit.role.as_deref().is_some_and(is_text_role) {
        return None;
    }
    let rect = hit.rect;
    let finite = [rect.x, rect.y, rect.w, rect.h]
        .iter()
        .all(|v| v.is_finite());
    (finite && rect.w > 0.0 && rect.h > 0.0).then_some(rect)
}

fn resize_is_vertical(key: Option<&str>, role: Option<&str>) -> bool {
    if let Some(role) = role {
        let role = role.trim().to_ascii_lowercase();
        if role.contains("vertical") || role.contains("row-resize") || role.contains("splitter-row")
        {
            return true;
        }
        if role.contains("horizontal")
            || role.contains("col-resize")
            || role.contains("splitter-col")
            || role.contains("splitter-column")
        {
            return false;
        }
    }
    if let Some(key) = key {
        for segment in key.split(['.', '_', '-']) {
            match segment.to_ascii_lowercase().as_str() {
                "vertical" | "row" | "rows" | "top" | "bottom" => return true,
                "horizontal" | "col" | "cols" | "column" | "left" | "right" => return false,
                _ => {}
            }
        }
    }
    false
}

pub(super) fn cursor_kind_for(key: Option<&str>, role: Option<&str>, press: bool) -> CursorKind {
    let resize_key = key.is_some_and(|key| key.starts_with("resize."));
    let resize_role = role.is_some_and(|role| {
        let role = role.trim().to_ascii_lowercase();
        role == "separator" || role.contains("splitter") || role.contains("resize")
    });
    if resize_key || resize_role {
        return if resize_is_vertical(key, role) {
            CursorKind::ResizeVertical
        } else {
            CursorKind::ResizeHorizontal
        };
    }
    if let Some(role) = role {
        if is_text_role(role) {
            return CursorKind::Text;
        }
        if role.eq_ignore_ascii_case("crosshair") || role.eq_ignore_ascii_case("canvas") {
            return CursorKind::Crosshair;
        }
        if role.eq_ignore_ascii_case("link") || role.eq_ignore_ascii_case("pointer") {
            return CursorKind::Pointer;
        }
    }
    if press {
        CursorKind::Pointer
    } else {
        CursorKind::Default
    }
}

/// Width of the invisible resize border on undecorated windows, in logical px.
const WINDOW_EDGE_PX: f32 = 5.0;

/// Resize direction for a logical point near the edge of a `w` x `h` window.
pub(super) fn resize_direction_at(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    border: f32,
) -> Option<ResizeDirection> {
    if ![x, y, w, h, border].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    if x < 0.0 || y < 0.0 || x > w || y > h {
        return None;
    }
    let left = x < border;
    let right = x > w - border;
    let top = y < border;
    let bottom = y > h - border;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

fn resize_cursor_icon(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::NeswResize,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::NwseResize,
    }
}

/// Run the app's pointer-move callbacks and mark the view dirty only when one
/// of them changed something. The plain callback cannot say, so it always
/// rebuilds; the `_changed` flavor rebuilds only when it returns true, which
/// lets a pointer drifting inside one hit target cost nothing.
pub(super) fn deliver_pointer_move<S: 'static>(
    runtime: &mut Runtime<S>,
    plain: Option<fn(&mut S, f32, f32)>,
    changed: Option<fn(&mut S, f32, f32) -> bool>,
    (x, y): (f32, f32),
) -> bool {
    let mut repaint = false;
    if let Some(callback) = plain {
        callback(runtime.state_mut_clean(), x, y);
        repaint = true;
    }
    if let Some(callback) = changed {
        repaint |= callback(runtime.state_mut_clean(), x, y);
    }
    if repaint {
        runtime.mark_dirty();
    }
    repaint
}
