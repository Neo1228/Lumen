//! Wheel and scroll-key routing between scroll containers and the app.
//!
//! Horizontal gestures (trackpad `x`, or shift + wheel on Windows/Linux where
//! the OS does not swap the axes) go to the scroll container under the pointer
//! first; whatever it does not consume still reaches the app's
//! `on_scroll`/`on_scroll_at` exactly as before.

use crate::KeyInput;
use lumen_ui::{Runtime, ScrollKey};
use winit::event::MouseScrollDelta;

/// Logical px one mouse-wheel notch (`LineDelta` line) scrolls. Chromium on
/// macOS uses 40 px per Cocoa tick; trackpads (`PixelDelta`) are pixel-exact.
pub(super) const WHEEL_LINE_PX: f32 = 40.0;

/// A wheel event in logical px, the unit every consumer (scroll containers
/// and the app's `on_scroll`/`on_scroll_at`) receives. winit sign: positive =
/// content moves right / down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WheelDelta {
    pub(super) dx: f32,
    pub(super) dy: f32,
}

impl WheelDelta {
    /// `LineDelta` is `WHEEL_LINE_PX` per line at any scale; `PixelDelta`
    /// arrives in physical px and is divided by the scale factor. Non-finite
    /// components become 0 (an inertia `Ended` event carries no travel).
    pub(super) fn from_winit(delta: MouseScrollDelta, scale: f32) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        match delta {
            MouseScrollDelta::LineDelta(x, y) => Self {
                dx: clean(x) * WHEEL_LINE_PX,
                dy: clean(y) * WHEEL_LINE_PX,
            },
            MouseScrollDelta::PixelDelta(position) => Self {
                dx: clean(position.x as f32) / scale,
                dy: clean(position.y as f32) / scale,
            },
        }
    }
}

/// What a wheel event did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WheelRoute {
    /// A scroll container moved; the frame needs a redraw.
    pub(super) scrolled: bool,
    /// Vertical delta to hand to the app's scroll callbacks, if any.
    pub(super) app_delta: Option<f32>,
}

/// Route a wheel event at logical `pos`. `shift` turns a pure vertical wheel
/// into horizontal travel for scroll containers; if none can move, the original
/// vertical delta still goes to the app.
pub(super) fn route_wheel<S: 'static>(
    runtime: &mut Runtime<S>,
    pos: (f32, f32),
    wheel: WheelDelta,
    shift: bool,
) -> WheelRoute {
    let swapped = shift && wheel.dx == 0.0 && wheel.dy != 0.0;
    let dx = if swapped { wheel.dy } else { wheel.dx };
    let scrolled = dx != 0.0 && runtime.scroll_wheel(pos.0, pos.1, dx);
    let horizontal_gesture = swapped || wheel.dx.abs() >= wheel.dy.abs();
    let app_delta = if scrolled && horizontal_gesture {
        None
    } else if wheel.dy != 0.0 {
        Some(wheel.dy)
    } else {
        None
    };
    WheelRoute {
        scrolled,
        app_delta,
    }
}

/// Keys a focused scroll container handles itself instead of the app.
pub(super) fn scroll_key_for(key: &KeyInput) -> Option<ScrollKey> {
    match key {
        KeyInput::Left => Some(ScrollKey::Left),
        KeyInput::Right => Some(ScrollKey::Right),
        KeyInput::Home => Some(ScrollKey::Home),
        KeyInput::End => Some(ScrollKey::End),
        _ => None,
    }
}
