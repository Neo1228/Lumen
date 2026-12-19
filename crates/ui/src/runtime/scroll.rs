//! Horizontal scroll state: offsets by key, wheel / keyboard / scrollbar
//! routing, and thumb painting for [`crate::El::scroll_x`] containers.

use crate::geometry::{Color, Rect};
use crate::runtime::Runtime;
use crate::runtime::animate_spec::transitions;
use crate::runtime::pointer::topmost_hit;
use crate::scene::RectPrimitive;
use crate::scroll::ScrollRegion;

/// Arrow-key step and wheel line, in px (Chromium scrolls 40 px per arrow).
pub const SCROLL_LINE_PX: f32 = 40.0;
/// Page keys and track clicks scroll this fraction of the viewport.
const PAGE_FRACTION: f32 = 0.875;
/// Entries kept in the offset map before off-screen keys are pruned.
const SCROLL_MAP_LIMIT: usize = 256;

/// Keyboard scroll commands for a focused scroll container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollKey {
    Left,
    Right,
    PageLeft,
    PageRight,
    Home,
    End,
}

/// An in-flight scrollbar thumb drag.
pub(super) struct ScrollDrag {
    key: String,
    /// Pointer x minus the thumb's outer start, kept constant while dragging.
    grab: f32,
}

fn thumb_outer(region: &ScrollRegion) -> Option<Rect> {
    let track = region.track?;
    let (len, start) = region.thumb_span()?;
    Some(Rect::new(track.x + start, track.y, len, track.h))
}

fn region_for<'a>(regions: &'a [ScrollRegion], key: &str) -> Option<&'a ScrollRegion> {
    regions
        .iter()
        .rev()
        .find(|region| region.key.as_deref() == Some(key))
}

impl<S: 'static> Runtime<S> {
    /// Current horizontal offset of the scroll container `key` (0 when unknown).
    pub fn scroll_offset_x(&self, key: &str) -> f32 {
        self.scroll_x.get(key).copied().unwrap_or(0.0)
    }

    /// The laid-out scroll region for `key`, if one is on screen.
    pub fn scroll_region(&self, key: &str) -> Option<&ScrollRegion> {
        region_for(&self.scene.scrolls, key)
    }

    /// Set the offset of `key` (clamped at layout). Returns true when the
    /// effective offset changed. Re-lays out without re-running the view.
    pub fn set_scroll_x(&mut self, key: &str, offset: f32) -> bool {
        let Some(region) = region_for(&self.scene.scrolls, key) else {
            // Not laid out yet: remember the request, layout clamps it later, but keep
            // the map bounded when callers name keys that never appear in the scene.
            if offset.is_finite() && offset >= 0.0 && !self.scroll_x.contains_key(key) {
                if self.scroll_x.len() >= SCROLL_MAP_LIMIT {
                    let scene = &self.scene;
                    self.scroll_x
                        .retain(|known, _| region_for(&scene.scrolls, known).is_some());
                    if self.scroll_x.len() >= SCROLL_MAP_LIMIT {
                        return false;
                    }
                }
                self.scroll_x.insert(key.to_owned(), offset);
            }
            return false;
        };
        let target = if offset.is_finite() {
            offset.clamp(0.0, region.max_offset_x)
        } else {
            0.0
        };
        if (target - region.offset_x).abs() < 1e-4 {
            return false;
        }
        self.scroll_x.insert(key.to_owned(), target);
        self.note_scroll_activity();
        self.rebuild_scene();
        true
    }

    /// Scroll `key` by `delta` px (positive scrolls toward the end).
    pub fn scroll_by_x(&mut self, key: &str, delta: f32) -> bool {
        let current = self.scroll_offset_x(key);
        self.set_scroll_x(key, current + delta)
    }

    /// Route a wheel gesture at logical `(x, y)` to the innermost scroll
    /// container under the pointer that can move. `dx` follows winit: positive
    /// means the content moves right (the offset decreases). Containers at
    /// their limit chain to the next ancestor. Returns true when consumed.
    pub fn scroll_wheel(&mut self, x: f32, y: f32, dx: f32) -> bool {
        if !dx.is_finite() || dx == 0.0 {
            return false;
        }
        let top_layer = self.top_layer_at(x, y);
        let mut target: Option<(String, f32)> = None;
        for region in self.scene.scrolls.iter().rev() {
            let Some(key) = region.key.as_deref() else {
                continue;
            };
            if !region.overflows()
                || !region.contains(x, y)
                || top_layer.is_some_and(|layer| layer > region.layer)
            {
                continue;
            }
            let next = (region.offset_x - dx).clamp(0.0, region.max_offset_x);
            if (next - region.offset_x).abs() >= 1e-4 {
                target = Some((key.to_owned(), next));
                break;
            }
        }
        match target {
            Some((key, next)) => {
                self.scroll_x.insert(key, next);
                self.rebuild_scene();
                true
            }
            None => false,
        }
    }

    /// Apply a keyboard scroll command to the focused scroll container.
    /// Returns true when the focused element is an overflowing scroll
    /// container (consumed even at its limits, like a browser scroller).
    pub fn scroll_focused(&mut self, command: ScrollKey) -> bool {
        let Some(key) = self.focus_key.clone() else {
            return false;
        };
        let Some(region) = region_for(&self.scene.scrolls, &key) else {
            return false;
        };
        if !region.overflows() {
            return false;
        }
        let page = region.rect.w * PAGE_FRACTION;
        let offset = region.offset_x;
        let max = region.max_offset_x;
        let target = match command {
            ScrollKey::Left => offset - SCROLL_LINE_PX,
            ScrollKey::Right => offset + SCROLL_LINE_PX,
            ScrollKey::PageLeft => offset - page,
            ScrollKey::PageRight => offset + page,
            ScrollKey::Home => 0.0,
            ScrollKey::End => max,
        };
        self.set_scroll_x(&key, target);
        true
    }

    /// Start a scrollbar interaction at `(x, y)`: a press on the thumb begins
    /// a drag, a press on the bare track pages toward the pointer. Returns
    /// true when the press was consumed.
    pub fn scrollbar_pointer_down(&mut self, x: f32, y: f32) -> bool {
        let top_layer = self.top_layer_at(x, y);
        let mut action: Option<(String, Option<f32>, f32)> = None;
        for region in self.scene.scrolls.iter().rev() {
            let (Some(key), Some(track)) = (region.key.as_deref(), region.track) else {
                continue;
            };
            if !region.contains(x, y)
                || !track.contains(x, y)
                || top_layer.is_some_and(|layer| layer > region.layer)
            {
                continue;
            }
            let Some(outer) = thumb_outer(region) else {
                continue;
            };
            if outer.contains(x, y) {
                action = Some((key.to_owned(), Some(x - outer.x), region.offset_x));
            } else {
                let page = region.rect.w * PAGE_FRACTION;
                let toward = if x < outer.x { -page } else { page };
                action = Some((key.to_owned(), None, region.offset_x + toward));
            }
            break;
        }
        let Some((key, grab, offset)) = action else {
            return false;
        };
        match grab {
            Some(grab) => {
                self.scroll_drag = Some(ScrollDrag { key, grab });
                self.note_scroll_activity();
                self.rebuild_scene();
            }
            None => {
                self.set_scroll_x(&key, offset);
            }
        }
        true
    }

    /// Move an active thumb drag to pointer x. Returns true while dragging.
    pub fn scrollbar_pointer_move(&mut self, x: f32) -> bool {
        let Some(drag) = self.scroll_drag.as_ref() else {
            return false;
        };
        let (key, grab) = (drag.key.clone(), drag.grab);
        let Some(region) = region_for(&self.scene.scrolls, &key) else {
            self.scroll_drag = None;
            return false;
        };
        let (Some(track), Some((len, _))) = (region.track, region.thumb_span()) else {
            return true;
        };
        let room = track.w - len;
        let offset = if room > 0.0 {
            (x - grab - track.x) / room * region.max_offset_x
        } else {
            0.0
        };
        self.set_scroll_x(&key, offset);
        true
    }

    /// End a thumb drag. Returns true when one was active.
    pub fn scrollbar_pointer_up(&mut self) -> bool {
        let was = self.scroll_drag.take().is_some();
        if was {
            self.rebuild_scene();
        }
        was
    }

    /// True while a scrollbar thumb is being dragged.
    pub const fn scrollbar_dragging(&self) -> bool {
        self.scroll_drag.is_some()
    }

    /// Topmost scrollbar thumb under `(x, y)`, by key.
    pub(super) fn scroll_thumb_at(&self, x: f32, y: f32) -> Option<String> {
        // Only a pointer over a thumb needs the (hit-list) layer lookup, and then once.
        let mut top_layer: Option<Option<u8>> = None;
        self.scene.scrolls.iter().rev().find_map(|region| {
            let key = region.key.as_deref()?;
            let outer = thumb_outer(region)?;
            if !(outer.contains(x, y) && region.contains(x, y)) {
                return None;
            }
            let top = *top_layer.get_or_insert_with(|| self.top_layer_at(x, y));
            (!top.is_some_and(|layer| layer > region.layer)).then(|| key.to_owned())
        })
    }

    /// Recompute which thumb is hovered; true when it changed.
    pub(super) fn update_scroll_hover(&mut self, x: f32, y: f32) -> bool {
        let next = self.scroll_thumb_at(x, y);
        let changed = next != self.scroll_hover;
        if next.is_some() {
            self.note_scroll_activity();
        }
        self.scroll_hover = next;
        changed
    }

    pub(super) fn clear_scroll_hover(&mut self) -> bool {
        self.scroll_hover.take().is_some()
    }

    /// Highest layer of any hit target at the point (overlays block scrolling
    /// of what lies beneath them).
    fn top_layer_at(&self, x: f32, y: f32) -> Option<u8> {
        topmost_hit(&self.scene.hits, self.hit_max_layer, |hit| {
            hit.rect.contains(x, y) && hit.clip_round.is_none_or(|c| c.contains(x, y))
        })
        .map(|hit| hit.layer)
    }

    /// Store the offsets layout clamped, and drop entries for keys that are
    /// no longer on screen once the map grows large.
    pub(super) fn sync_scroll_offsets(&mut self) {
        for region in &self.scene.scrolls {
            let Some(key) = region.key.as_deref() else {
                continue;
            };
            match self.scroll_x.get_mut(key) {
                Some(value) => {
                    if (*value - region.offset_x).abs() > f32::EPSILON {
                        *value = region.offset_x;
                    }
                }
                None => {
                    if region.offset_x != 0.0 {
                        self.scroll_x.insert(key.to_owned(), region.offset_x);
                    }
                }
            }
        }
        if self.scroll_x.len() > SCROLL_MAP_LIMIT {
            let scene = &self.scene;
            self.scroll_x
                .retain(|key, _| region_for(&scene.scrolls, key).is_some());
        }
    }

    /// Paint one thumb per overflowing scroll region (rest / hover / active), easing between
    /// the three states and, with auto-hide on, fading out after [`SCROLLBAR_IDLE`] idle.
    pub(super) fn paint_scrollbars(&mut self) {
        let theme = self.theme;
        let now = self.time;
        let instant = self.instant_frame || self.reduce_motion;
        let dragging = self.scroll_drag.as_ref().map(|d| d.key.clone());
        let hovered = self.scroll_hover.clone();
        let mut keep: Vec<&str> = Vec::new();
        for region in &self.scene.scrolls {
            let (Some(key), Some(_)) = (region.key.as_deref(), region.thumb) else {
                continue;
            };
            let level = if dragging.as_deref() == Some(key) {
                2.0
            } else if hovered.as_deref() == Some(key) {
                1.0
            } else {
                0.0
            };
            keep.push(key);
            self.fades.retarget(
                &format!("thumb:{key}"),
                level,
                now,
                transitions::SCROLLBAR,
                instant,
            );
        }
        for key in self.fades.others("thumb:", &keep) {
            self.fades.retarget(
                &format!("thumb:{key}"),
                0.0,
                now,
                transitions::SCROLLBAR,
                true,
            );
        }
        let hide = if self.scrollbar_autohide {
            let hidden = if self.thumbs_wanted() { 0.0 } else { 1.0 };
            self.fades
                .retarget("thumbhide:", hidden, now, transitions::SCROLLBAR, instant);
            self.fades.value("thumbhide:", now)
        } else {
            0.0
        };
        let scene = &mut self.scene;
        for region in &scene.scrolls {
            let Some(thumb) = region.thumb else {
                continue;
            };
            let style = region.style;
            let rest = style.color.unwrap_or(theme.muted.alpha(71));
            let hover = style.hover_color.unwrap_or(theme.muted.alpha(122));
            let active = style.active_color.unwrap_or(theme.text.alpha(92));
            let level = region
                .key
                .as_deref()
                .map_or(0.0, |key| self.fades.value(&format!("thumb:{key}"), now));
            let color = if level <= 1.0 {
                lerp_color(rest, hover, level)
            } else {
                lerp_color(hover, active, level - 1.0)
            };
            let color = color.alpha((f32::from(color.a) * (1.0 - hide)).round() as u8);
            if color.a == 0 {
                continue;
            }
            scene.rects.push(RectPrimitive {
                rect: thumb,
                radius: style.radius,
                radii: None,
                fill: color,
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
                backdrop: false,
                glass: false,
                clip: region.clip,
                clip_round: region.clip_round,
                layer: region.layer,
            });
        }
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::rgba(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), ch(a.a, b.a))
}
