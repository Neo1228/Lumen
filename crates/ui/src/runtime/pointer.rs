use crate::el::{AdjustHandler, HandlerKind};
use crate::runtime::Runtime;
use crate::runtime::build::find_node;
use crate::scene::{HitInfo, HitTarget};

fn hit_contains(hit: &HitTarget, x: f32, y: f32) -> bool {
    hit.rect.contains(x, y) && hit.clip_round.is_none_or(|clip| clip.contains(x, y))
}

/// The accepted hit with the highest layer, ties going to the later one (paint
/// order: later is on top). Walks backwards and stops at the first accepted hit
/// on `max_layer` (the highest layer of any hit), which is always the winner, so
/// a pointer over the topmost content costs a few comparisons instead of a scan
/// of every hit.
pub(crate) fn topmost_hit(
    hits: &[HitTarget],
    max_layer: u8,
    accept: impl Fn(&HitTarget) -> bool,
) -> Option<&HitTarget> {
    let mut best: Option<&HitTarget> = None;
    for hit in hits.iter().rev() {
        if best.is_some_and(|best| hit.layer <= best.layer) || !accept(hit) {
            continue;
        }
        if hit.layer >= max_layer {
            return Some(hit);
        }
        best = Some(hit);
    }
    best
}

impl<S: 'static> Runtime<S> {
    pub(super) fn top_hit_for_key(&self, key: &str) -> Option<&HitTarget> {
        topmost_hit(&self.scene.hits, self.hit_max_layer, |hit| {
            hit.key.as_deref() == Some(key)
        })
    }

    pub(super) fn top_hit_at(&self, x: f32, y: f32) -> Option<&HitTarget> {
        topmost_hit(&self.scene.hits, self.hit_max_layer, |hit| {
            hit_contains(hit, x, y)
        })
    }

    /// Topmost pressable or focusable hit under the pointer. Higher layers win
    /// across both kinds so an overlay captures hits even when it only focuses.
    pub(super) fn interactive_hit_at(&self, x: f32, y: f32) -> Option<&HitTarget> {
        topmost_hit(&self.scene.hits, self.hit_max_layer, |hit| {
            (hit.press || hit.focusable) && hit_contains(hit, x, y)
        })
    }

    /// Return the topmost hit target under logical point `(x, y)`.
    ///
    /// Interactive targets win over passive ones so a passive overlay such as a
    /// tooltip does not mask the control beneath it. If no interactive target
    /// covers the point, the topmost keyed or unkeyed target is returned.
    pub fn hit_at(&self, x: f32, y: f32) -> Option<HitInfo> {
        self.interactive_hit_at(x, y)
            .or_else(|| self.top_hit_at(x, y))
            .map(|hit| HitInfo {
                key: hit.key.as_deref().map(str::to_owned),
                rect: hit.rect,
                press: hit.press,
                focusable: hit.focusable,
                role: hit.role.as_deref().map(str::to_owned),
            })
    }

    /// Update the hovered key for a logical pointer position.
    /// Returns true only when the hovered key changed.
    pub fn pointer_move(&mut self, x: f32, y: f32) -> bool {
        self.pointer = Some((x, y));
        let next = self.hover_key_at(x, y);
        let mut changed = next != self.hovered;
        if changed {
            self.hovered = next;
        }
        if self.update_scroll_hover(x, y) {
            changed = true;
        }
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// Clear the current hovered key. Returns true only when it changed.
    pub fn clear_hover(&mut self) -> bool {
        self.pointer = None;
        let mut changed = self.hovered.take().is_some();
        if self.clear_scroll_hover() {
            changed = true;
        }
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// Key of the element under the pointer, if any.
    pub fn hovered(&self) -> Option<&str> {
        self.hovered.as_deref()
    }

    /// Last pointer position in logical px; `None` once the pointer left the window.
    pub const fn pointer_position(&self) -> Option<(f32, f32)> {
        self.pointer
    }

    pub(super) fn hover_key_at(&self, x: f32, y: f32) -> Option<String> {
        // Highest layer wins across interactive targets; a keyless interactive
        // target (such as a modal backdrop) absorbs hover instead of
        // letting a lower layer glow through.
        if let Some(hit) = self.interactive_hit_at(x, y) {
            return hit.key.as_deref().map(str::to_owned);
        }
        self.top_hit_at(x, y)
            .and_then(|hit| hit.key.as_deref().map(str::to_owned))
    }

    /// Press the primary button at `x`, `y`: remembers the pressed target.
    pub fn pointer_down(&mut self, x: f32, y: f32) {
        let next = self
            .hit_press(x, y)
            .and_then(|hit| hit.key.as_deref().map(str::to_owned));
        if self.pressed != next {
            self.pressed = next;
            self.dirty = true;
        }
    }

    /// Drop an in-flight pointer press without invoking its click handler (used after a drag).
    pub fn cancel_press(&mut self) {
        if self.pressed.take().is_some() {
            self.dirty = true;
        }
    }

    /// Release the primary button at `x`, `y`: the press handler runs when the same
    /// target is still under the pointer.
    pub fn pointer_up(&mut self, x: f32, y: f32) {
        let candidate = self
            .hit_press(x, y)
            .and_then(|hit| hit.key.as_deref().map(str::to_owned));
        let pressed = self.pressed.take();
        if pressed.is_some() {
            self.dirty = true;
        }
        let should_press = matches!(
            (&pressed, &candidate),
            (Some(pressed), Some(candidate)) if pressed == candidate
        );
        if should_press && let Some(key) = candidate {
            self.invoke_press(&key);
        }
    }

    fn hit_press(&self, x: f32, y: f32) -> Option<&HitTarget> {
        let press = topmost_hit(&self.scene.hits, self.hit_max_layer, |hit| {
            hit.press && hit_contains(hit, x, y)
        })?;
        // A higher-layer focusable/pressable target captures the press even
        // when it has no press handler of its own. Same-layer children do not
        // block their pressable parent.
        if self
            .interactive_hit_at(x, y)
            .is_some_and(|top| top.layer > press.layer)
        {
            return None;
        }
        press.key.as_ref()?;
        Some(press)
    }

    /// Increment (`delta > 0`) or decrement an element with an adjust handler
    /// (the accessibility increment/decrement actions). `true` when handled.
    pub fn adjust_key(&mut self, key: &str, delta: i32) -> bool {
        let Some(node) = self.tree.as_ref().and_then(|tree| find_node(tree, key)) else {
            return false;
        };
        let direction = delta.signum();
        let mut handled = false;
        for handler in node
            .handlers
            .iter()
            .filter(|h| h.kind == HandlerKind::Adjust)
        {
            if let Some(callback) = handler.func.downcast_ref::<AdjustHandler<S>>() {
                callback(&mut self.state, direction);
                handled = true;
            }
        }
        self.dirty |= handled;
        handled
    }

    pub(super) fn invoke_press(&mut self, key: &str) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node) = find_node(tree, key) else {
            return;
        };
        for handler in &node.handlers {
            if handler.kind != HandlerKind::Press {
                continue;
            }
            if let Some(callback) = handler.func.downcast_ref::<Box<dyn Fn(&mut S)>>() {
                callback(&mut self.state);
                self.dirty = true;
            }
        }
    }
}
