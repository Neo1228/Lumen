use std::cell::OnceCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::iter::Rev;
use std::slice::IterMut;
use std::sync::Arc;

use crate::el::{El, MAX_TREE_DEPTH, NodeKind};
use crate::geometry::{Color, Rect};
use crate::layout::LayoutCx;
use crate::runtime::animate::sync_motion;
use crate::runtime::animate_spec::transitions;
use crate::runtime::focus::focus_ring_style;
use crate::runtime::input::{FieldState, sync_field};
use crate::runtime::{Cx, FocusFrame, MotionTrack, Runtime};
use crate::scene::{HitTarget, RectPrimitive, build_scene_into};

impl<S: 'static> Runtime<S> {
    pub(super) fn commit(&mut self) {
        self.sync_text_measure_context();
        let mut cx = Cx::<S>::new(self.theme);
        let mut tree = (self.view)(&self.state, &mut cx);
        self.motion_generation = self.motion_generation.wrapping_add(1);
        let generation = self.motion_generation;
        walk_committed(&mut tree, &mut self.motions, &mut self.fields, generation);
        self.motions
            .retain(|_, track| track.generation == generation);
        self.sweep_fields(generation);
        self.tree = Some(tree);
        self.dirty = false;
    }

    pub(super) fn rebuild_scene(&mut self) {
        self.sync_text_measure_context();
        self.tree_text = OnceCell::new();
        self.render_hash.set(None);
        self.scene_dirty = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        self.settle_collapse_targets();
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        {
            let width = self.width;
            let height = self.height;
            let motions = &self.motions;
            let scroll_x = &self.scroll_x;
            let collapses = &self.collapses;
            let now = self.time;
            let (fields, focus) = (&self.fields, self.focus_key.as_deref());
            let drop_caret = self.drop_caret.as_ref();
            let cx = LayoutCx {
                lookup_field: &|key| Self::field_render(fields, focus, drop_caret, key),
                lookup_motion: &|key| motions.get(key).map(|track| [track.x, track.y]),
                lookup_scroll: &|key| scroll_x.get(key).copied().unwrap_or(0.0),
                lookup_collapse: &|key| collapses.shown(key, now),
                trace: false,
                text_pool: &self.text_pool,
                viewport: Rect::new(0.0, 0.0, width.max(1.0), height.max(1.0)),
            };
            build_scene_into(tree, width, height, &cx, &mut self.scene);
        }
        self.hit_max_layer = self
            .scene
            .hits
            .iter()
            .map(|hit| hit.layer)
            .max()
            .unwrap_or(0);
        self.sync_scroll_offsets();
        self.sync_input_scroll();
        self.sync_input_layer();
        self.drop_stale_focus();
        self.resolve_pending_focus();

        // Layout, layers, or state changes under a stationary pointer can move
        // or remove the hovered target. Recompute from the new hit map.
        if let Some((px, py)) = self.pointer {
            let next_hover = self.hover_key_at(px, py);
            if next_hover != self.hovered {
                self.hovered = next_hover;
            }
        }

        self.paint_hover_overlay();
        self.paint_focus_ring();
        self.paint_scrollbars();
        self.settle_blinkers();
        self.settle_fill_fades();
        self.settle_pulse();
        self.settle_turns();
        self.settle_spin();
        self.settle_enters();
        self.apply_shimmer();
        self.apply_sweep();
        self.apply_collapse_opacity();
        self.settle_flashes();
    }

    /// The topmost layer with any interactable hit becomes the active input
    /// layer. Focus cycles and activation are isolated to it, and focus from
    /// lower layers is suspended while an overlay is open.
    fn sync_input_layer(&mut self) {
        let next_layer = self
            .scene
            .hits
            .iter()
            .filter(|hit| hit.press || hit.focusable)
            .map(|hit| hit.layer)
            .max()
            .unwrap_or(0);
        if next_layer > self.active_layer {
            let saved_key = self.focus_key.take();
            let saved_visible = self.focus_visible;
            self.focus_visible = false;
            self.focus_stack.push(FocusFrame {
                from_layer: self.active_layer,
                key: saved_key,
                visible: saved_visible,
            });
            self.active_layer = next_layer;
            self.enter_dialog_focus();
        } else if next_layer < self.active_layer {
            let mut restored: Option<(Option<String>, bool)> = None;
            while let Some(frame) = self.focus_stack.pop() {
                if frame.from_layer >= next_layer {
                    restored = Some((frame.key, frame.visible));
                } else {
                    self.focus_stack.push(frame);
                    break;
                }
            }
            if let Some((key, visible)) = restored {
                self.focus_key = key;
                self.focus_visible = visible;
            }
        }
        self.active_layer = next_layer;
    }

    /// Focus survives a rebuild only while its target is still focusable on the
    /// active layer.
    fn drop_stale_focus(&mut self) {
        if let Some(focused) = self.focus_key.as_deref() {
            let valid = self.scene.hits.iter().any(|hit| {
                hit.layer == self.active_layer
                    && hit.focusable
                    && hit.key.as_deref() == Some(focused)
            });
            if !valid {
                self.focus_key = None;
                self.focus_visible = false;
            }
        }
        if self.focus_key.is_none() {
            self.focus_visible = false;
        }
    }

    /// The hover/press tint over the hovered and pressed pressables, faded in and out.
    fn paint_hover_overlay(&mut self) {
        // The pressed target keeps its tint even when the pointer leaves it while held, and a
        // keyboard activation leaves the pointer hover on another element.
        let now = self.time;
        let instant = self.instant_frame || self.reduce_motion;
        let pressed = self.pressed.clone();
        let hovered = self
            .hovered
            .clone()
            .filter(|key| Some(key) != pressed.as_ref());
        let mut keep: Vec<&str> = Vec::new();
        if let Some(key) = pressed.as_deref() {
            keep.push(key);
            self.fades.retarget(
                &format!("tint:{key}"),
                20.0,
                now,
                transitions::PRESS,
                instant,
            );
        }
        if let Some(key) = hovered.as_deref() {
            keep.push(key);
            // Leaving press back to hover eases down; arriving on a fresh target eases up.
            let transition =
                if pressed.is_some() || self.fades.value(&format!("tint:{key}"), now) > 8.0 {
                    transitions::HOVER_OUT
                } else {
                    transitions::HOVER_IN
                };
            self.fades
                .retarget(&format!("tint:{key}"), 8.0, now, transition, instant);
        }
        for key in self.fades.others("tint:", &keep) {
            self.fades.retarget(
                &format!("tint:{key}"),
                0.0,
                now,
                transitions::HOVER_OUT,
                instant,
            );
        }
        for (key, alpha) in self.fades.live("tint:", now, 0.5) {
            self.paint_pressable_tint(Some(&key), alpha.round().clamp(1.0, 255.0) as u8);
        }
    }

    fn paint_pressable_tint(&mut self, key: Option<&str>, alpha: u8) {
        let Some(key) = key else {
            return;
        };
        // All candidates share `active_layer`, so the topmost is the last in paint order.
        let target = self
            .scene
            .hits
            .iter()
            .rev()
            .find(|hit| {
                hit.key.as_deref() == Some(key) && hit.press && hit.layer == self.active_layer
            })
            .map(|hit| (outline_of(hit), hit.clip, hit.clip_round, hit.layer));
        let Some(((rect, radii), clip, clip_round, layer)) = target else {
            return;
        };
        let fill = if self.theme.dark {
            Color::rgba(255, 255, 255, alpha)
        } else {
            Color::rgba(0, 0, 0, alpha)
        };
        self.scene.rects.push(RectPrimitive {
            rect,
            radius: 0.0,
            radii: Some(radii),
            fill,
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
            backdrop: false,
            glass: false,
            clip,
            clip_round,
            layer,
        });
    }

    /// The keyboard focus ring around the focused element, faded in and out.
    fn paint_focus_ring(&mut self) {
        let now = self.time;
        let instant = self.instant_frame || self.reduce_motion;
        let focused = if self.focus_visible {
            self.focus_key.clone()
        } else {
            None
        };
        let keep: Vec<&str> = focused.as_deref().into_iter().collect();
        if let Some(key) = focused.as_deref() {
            self.fades.retarget(
                &format!("ring:{key}"),
                1.0,
                now,
                transitions::FOCUS_RING,
                instant,
            );
        }
        for key in self.fades.others("ring:", &keep) {
            self.fades.retarget(
                &format!("ring:{key}"),
                0.0,
                now,
                transitions::FOCUS_RING,
                instant,
            );
        }
        for (key, level) in self.fades.live("ring:", now, 0.01) {
            self.paint_ring_for(&key, level);
        }
    }

    fn paint_ring_for(&mut self, key: &str, level: f32) {
        let focus_hit = self
            .scene
            .hits
            .iter()
            .rev()
            .find(|hit| hit.key.as_deref() == Some(key) && hit.layer == self.active_layer)
            .map(|hit| {
                (
                    outline_of(hit),
                    hit.clip,
                    hit.clip_round,
                    hit.layer,
                    hit.role.clone(),
                )
            });
        let Some(((rect, radii), clip, clip_round, layer, role)) = focus_hit else {
            return;
        };
        let (width, color) = focus_ring_style(role.as_deref(), &self.theme);
        let color = if level >= 0.999 {
            color
        } else {
            color.alpha((f32::from(color.a) * level).round().clamp(0.0, 255.0) as u8)
        };
        self.scene.rects.push(RectPrimitive {
            rect,
            radius: 0.0,
            radii: Some(radii),
            fill: Color::TRANSPARENT,
            border_width: width,
            border_color: color,
            backdrop: false,
            glass: false,
            clip,
            clip_round,
            layer,
        });
    }
}

/// The shape and corner radii the hover tint and focus ring of `hit` follow.
fn outline_of(hit: &HitTarget) -> (Rect, [f32; 4]) {
    hit.outline.map_or((hit.shape, hit.radii), |rect| {
        (rect, [rect.w.min(rect.h) * 0.5; 4])
    })
}

/// One depth-first pass over a freshly built view, replacing three separate walks (access-tree
/// keys, motion tracks, text-input state) that each visited every node and, for the keys, built a
/// path `String` per node.
///
/// - Every [`El::accessible_tree`] wrapper without a key gets the structural key
///   `\0a11y\0tree\0.<child index>.<child index>...`, so the accessibility tree can expose it as
///   one node. The path text is only built for such a wrapper, not for every node.
/// - Nodes down to [`MAX_TREE_DEPTH`] (the depth layout descends to) sync their motion track and
///   input state; the key pass covers the whole tree, as it always did.
///
/// Iterative, reverse document order: a view can nest far past the layout cap, and the walk must
/// survive it like drop and layout do. The visit order is the order the separate walks used, so
/// duplicate keys resolve the same way.
fn walk_committed(
    root: &mut El,
    motions: &mut HashMap<String, MotionTrack>,
    fields: &mut HashMap<String, FieldState>,
    generation: u64,
) {
    /// The children of one ancestor still to visit, and the index of the child last yielded.
    struct Level<'a> {
        rest: Rev<IterMut<'a, El>>,
        index: usize,
    }
    fn visit(
        el: &mut El,
        depth: usize,
        path: impl FnOnce() -> String,
        motions: &mut HashMap<String, MotionTrack>,
        fields: &mut HashMap<String, FieldState>,
        generation: u64,
    ) {
        if matches!(el.kind, NodeKind::AccessTree(_)) && el.key.is_none() {
            el.key = Some(Arc::from(format!("\u{0}a11y\u{0}tree\u{0}{}", path())));
        }
        if depth <= MAX_TREE_DEPTH {
            sync_motion(el, motions, generation);
            sync_field(fields, el, generation);
        }
    }
    let mut stack: Vec<Level<'_>> = Vec::new();
    visit(root, 0, String::new, motions, fields, generation);
    stack.push(Level {
        index: root.children.len(),
        rest: root.children.iter_mut().rev(),
    });
    while let Some(level) = stack.last_mut() {
        let Some(child) = level.rest.next() else {
            stack.pop();
            continue;
        };
        level.index -= 1;
        let depth = stack.len();
        let path = || {
            let mut path = String::new();
            for level in &stack {
                let _ = write!(path, ".{}", level.index);
            }
            path
        };
        visit(child, depth, path, motions, fields, generation);
        stack.push(Level {
            index: child.children.len(),
            rest: child.children.iter_mut().rev(),
        });
    }
}

/// First node (depth-first, document order) with `key`, within `MAX_TREE_DEPTH`.
pub(super) fn find_node<'a>(root: &'a El, key: &str) -> Option<&'a El> {
    let mut pending = vec![(root, 0_usize)];
    while let Some((el, depth)) = pending.pop() {
        if el.key.as_deref() == Some(key) {
            return Some(el);
        }
        if depth < MAX_TREE_DEPTH {
            // Reversed so the first child is visited first.
            pending.extend(el.children.iter().rev().map(|child| (child, depth + 1)));
        }
    }
    None
}
