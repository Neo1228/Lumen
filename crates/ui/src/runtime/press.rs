//! The hover and pressed feedback every pressable gets from the runtime, so that no widget draws
//! its own: a faint layer under the pointer, and while the button is held a stronger layer with an
//! edge. See `docs/design/scale.md`, "States".

use crate::geometry::{Color, Rect};
use crate::runtime::Runtime;
use crate::runtime::animate_spec::transitions;
use crate::runtime::build::outline_of;
use crate::runtime::focus::{composite, contrast_ratio, mix};
use crate::scene::{HitTarget, RectPrimitive, Scene};

/// Alpha of the layer over a hovered target. Most widgets add their own hover fill.
const HOVER_ALPHA: f32 = 8.0;
/// Alpha of the layer over a held target: 12 %, the pressed state layer of Material 3.
const PRESSED_ALPHA: f32 = 31.0;
/// Least contrast between the edge of a held target and its fill (WCAG 2.2 SC 1.4.11).
const EDGE_MIN_CONTRAST: f32 = 3.0;
/// Width of that edge.
const EDGE_W: f32 = 1.0;

/// Roles a press does not "push in": a text field takes the caret, a backdrop closes its dialog.
const PASSIVE_ROLES: &[&str] = &["textbox", "searchbox", "multiline", "presentation"];

fn passive(hit: &HitTarget) -> bool {
    hit.role
        .as_deref()
        .is_some_and(|role| PASSIVE_ROLES.contains(&role))
}

/// Black or white, whichever stands out more from `under`.
fn ink_on(under: Color) -> Color {
    let (white, black) = (Color::rgb(255, 255, 255), Color::rgb(0, 0, 0));
    if contrast_ratio(white, under) >= contrast_ratio(black, under) {
        white
    } else {
        black
    }
}

/// The quietest step from `fill` toward `ink` that reaches [`EDGE_MIN_CONTRAST`] against `fill`.
fn edge_on(fill: Color, ink: Color) -> Color {
    (1..=20)
        .map(|step| mix(fill, ink, step * 5))
        .find(|edge| contrast_ratio(*edge, fill) >= EDGE_MIN_CONTRAST)
        .unwrap_or(ink)
}

/// The opaque colour painted under the left end of `rect`, up to `layer`: that end is free of
/// icons and labels, which start after the side padding.
fn colour_under(scene: &Scene, base: Color, rect: Rect, layer: u8) -> Color {
    let (x, y) = (
        rect.x + (rect.w * 0.5).min(3.0),
        rect.y + (rect.h * 0.5).max(0.0),
    );
    let covers = |r: &Rect| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
    let mut under: Vec<&RectPrimitive> = scene
        .rects
        .iter()
        .filter(|r| r.layer <= layer && r.fill.a > 0 && covers(&r.rect))
        .filter(|r| r.clip.as_ref().is_none_or(covers))
        .collect();
    under.sort_by_key(|r| r.layer);
    under
        .iter()
        .fold(base.alpha(255), |below, r| composite(r.fill, below))
}

impl<S: 'static> Runtime<S> {
    /// Hold the element keyed `key` down, as a pointer over its centre would. `false` when no
    /// such pressable is on screen.
    pub fn press_key(&mut self, key: &str) -> bool {
        let centre = self
            .scene
            .hits
            .iter()
            .rev()
            .find(|hit| hit.press && hit.key.as_deref() == Some(key))
            .map(|hit| (hit.rect.x + hit.rect.w * 0.5, hit.rect.y + hit.rect.h * 0.5));
        let Some((x, y)) = centre else {
            return false;
        };
        self.pointer_move(x, y);
        self.pointer_down(x, y);
        self.pressed.as_deref() == Some(key)
    }

    /// The layer over the hovered and the held pressable. A press lands in the frame it happens
    /// in; hover and release fade.
    pub(super) fn paint_hover_overlay(&mut self) {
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
                PRESSED_ALPHA,
                now,
                transitions::PRESS,
                instant,
            );
        }
        if let Some(key) = hovered.as_deref() {
            keep.push(key);
            // Leaving press back to hover eases down; arriving on a fresh target eases up.
            let transition = if pressed.is_some()
                || self.fades.value(&format!("tint:{key}"), now) > HOVER_ALPHA
            {
                transitions::HOVER_OUT
            } else {
                transitions::HOVER_IN
            };
            self.fades.retarget(
                &format!("tint:{key}"),
                HOVER_ALPHA,
                now,
                transition,
                instant,
            );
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
            self.paint_pressable_tint(&key, alpha);
        }
    }

    fn paint_pressable_tint(&mut self, key: &str, alpha: f32) {
        // All candidates share `active_layer`, so the topmost is the last in paint order.
        let target = self.scene.hits.iter().rev().find(|hit| {
            hit.key.as_deref() == Some(key) && hit.press && hit.takes_input(self.active_layer)
        });
        let Some(hit) = target else {
            return;
        };
        let (rect, radii) = outline_of(hit);
        let (clip, clip_round, layer) = (hit.clip, hit.clip_round, hit.layer);
        let alpha = if passive(hit) {
            alpha.min(HOVER_ALPHA)
        } else {
            alpha
        };
        // The layer is light on a dark fill and dark on a light one, whatever the theme: a primary
        // button is the other way round than the page it sits on.
        let under = colour_under(&self.scene, self.theme.bg, rect, layer);
        let ink = ink_on(under);
        let layer_fill = ink.alpha(alpha.round().clamp(1.0, 255.0) as u8);
        let mut push = |fill: Color, border_width: f32, border_color: Color| {
            self.scene.rects.push(RectPrimitive {
                rect,
                radius: 0.0,
                radii: Some(radii),
                fill,
                border_width,
                border_color,
                backdrop: false,
                glass: false,
                clip,
                clip_round,
                layer,
            });
        };
        push(layer_fill, 0.0, Color::TRANSPARENT);
        let held = (alpha - HOVER_ALPHA) / (PRESSED_ALPHA - HOVER_ALPHA);
        if held > 0.0 {
            let edge = edge_on(composite(ink.alpha(PRESSED_ALPHA as u8), under), ink);
            let strength = (held * 255.0).round().clamp(0.0, 255.0) as u8;
            push(Color::TRANSPARENT, EDGE_W, edge.alpha(strength));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_of_a_held_target_stands_out_from_every_fill() {
        for level in 0..=255u8 {
            for fill in [
                Color::rgb(level, level, level),
                Color::rgb(level, 90, 220),
                Color::rgb(200, level, 40),
            ] {
                let ink = ink_on(fill);
                let held = composite(ink.alpha(PRESSED_ALPHA as u8), fill);
                let edge = edge_on(held, ink);
                assert!(
                    contrast_ratio(edge, held) >= EDGE_MIN_CONTRAST,
                    "{fill:?}: {}",
                    contrast_ratio(edge, held)
                );
            }
        }
    }
}
