use crate::TreeId;
use crate::geometry::{Color, Rect};
use crate::runtime::Runtime;
use crate::runtime::pointer::topmost_hit;
use crate::theme::Theme;

/// Scene rebuilds a queued focus request waits for its target.
pub const FOCUS_REQUEST_FRAMES: u8 = 3;

impl<S: 'static> Runtime<S> {
    /// Move keyboard focus to the next focusable key in scene hit order.
    ///
    /// Returns `false` when the active layer has no focusable targets, so the
    /// host can pass Tab through to the application instead of swallowing it.
    pub fn focus_next(&mut self) -> bool {
        let keys = self.focusable_keys();
        if keys.is_empty() {
            let changed = self.focus_key.take().is_some() || self.focus_visible;
            self.focus_visible = false;
            if changed {
                self.dirty = true;
            }
            return false;
        }
        let next = match self.focus_key.as_deref() {
            Some(current) => keys
                .iter()
                .position(|key| key == current)
                .map(|index| (index + 1) % keys.len())
                .unwrap_or(0),
            None => self.resume_index(&keys).unwrap_or(0),
        };
        let changed = self.focus_key.as_deref() != Some(keys[next].as_str()) || !self.focus_visible;
        self.focus_key = Some(keys[next].clone());
        self.focus_visible = true;
        if changed {
            self.dirty = true;
        }
        true
    }

    /// Move keyboard focus to the previous focusable key in scene hit order.
    ///
    /// Returns `false` when the active layer has no focusable targets.
    pub fn focus_previous(&mut self) -> bool {
        let keys = self.focusable_keys();
        if keys.is_empty() {
            let changed = self.focus_key.take().is_some() || self.focus_visible;
            self.focus_visible = false;
            if changed {
                self.dirty = true;
            }
            return false;
        }
        let previous = match self.focus_key.as_deref() {
            Some(current) => keys
                .iter()
                .position(|key| key == current)
                .map(|index| (index + keys.len() - 1) % keys.len())
                .unwrap_or(keys.len() - 1),
            None => self.resume_index(&keys).map_or(keys.len() - 1, |index| {
                (index + keys.len() - 1) % keys.len()
            }),
        };
        let changed =
            self.focus_key.as_deref() != Some(keys[previous].as_str()) || !self.focus_visible;
        self.focus_key = Some(keys[previous].clone());
        self.focus_visible = true;
        if changed {
            self.dirty = true;
        }
        true
    }

    /// The first of `keys` at or below the place a vanished focus target had on this layer
    /// (the last one when all are above), so Tab goes on from there instead of from the start.
    fn resume_index(&self, keys: &[String]) -> Option<usize> {
        let (layer, y) = self.focus_at?;
        if layer != self.active_layer {
            return None;
        }
        let below = keys.iter().position(|key| {
            self.scene
                .hits
                .iter()
                .any(|hit| hit.key.as_deref() == Some(key.as_str()) && hit.rect.y >= y)
        });
        Some(below.unwrap_or(keys.len().saturating_sub(1)))
    }

    /// Clear keyboard focus and hide the focus ring.
    pub fn clear_focus(&mut self) {
        self.focus_at = None;
        let changed = self.focus_key.take().is_some() || self.focus_visible;
        self.focus_visible = false;
        if changed {
            self.dirty = true;
        }
    }

    /// Key of the focused element, if any.
    pub fn focused_key(&self) -> Option<&str> {
        self.focus_key.as_deref()
    }

    /// Whether the focus ring shows (focus moved by keyboard, not set by a pointer click).
    pub const fn focus_visible(&self) -> bool {
        self.focus_visible
    }

    /// The opaque colour the default focus ring paints for the current theme (pulled from
    /// `theme.ring` toward the text colour until it clears 3:1 on every chrome surface).
    #[cfg(test)]
    pub fn focus_ring_color(&self) -> Color {
        visible_ring(&self.theme)
    }

    /// True when the active input layer exposes at least one focusable key.
    pub fn has_focusable(&self) -> bool {
        self.scene.hits.iter().any(|hit| {
            hit.focusable
                && hit.takes_input(self.active_layer)
                && hit.key.as_deref().is_some_and(|key| !key.is_empty())
        })
    }

    fn hit_in_active_layer(&self, key: &str, press: bool) -> bool {
        self.scene.hits.iter().any(|hit| {
            hit.takes_input(self.active_layer)
                && hit.key.as_deref() == Some(key)
                && if press { hit.press } else { hit.focusable }
        })
    }

    /// Centre of the focused target: where a menu opened by a keyboard activation anchors.
    pub fn focused_center(&self) -> Option<(f32, f32)> {
        let key = self.focus_key.as_deref()?;
        let hit = self.scene.hits.iter().rev().find(|hit| {
            hit.takes_input(self.active_layer) && hit.press && hit.key.as_deref() == Some(key)
        })?;
        Some((hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0))
    }

    /// Box of the focused target on the active layer: where a keyboard-opened
    /// context menu belongs. Unlike [`Runtime::focused_center`] it also covers a
    /// target that is focusable but has no press handler.
    pub fn focused_rect(&self) -> Option<Rect> {
        let key = self.focus_key.as_deref()?;
        let hit = self.scene.hits.iter().rev().find(|hit| {
            hit.takes_input(self.active_layer)
                && (hit.press || hit.focusable)
                && hit.key.as_deref() == Some(key)
        })?;
        Some(hit.rect)
    }

    /// The layer that takes input now: it rises when a menu or dialog opens.
    pub const fn input_layer(&self) -> u8 {
        self.active_layer
    }

    /// Activate the focused hit's press handler, if any.
    pub fn activate_focused(&mut self) -> bool {
        let Some(key) = self.focus_key.clone() else {
            return false;
        };
        if !self.hit_in_active_layer(&key, true) {
            return false;
        }
        self.invoke_press(&key);
        true
    }

    /// Activate the press handler for a keyed hit target, if any.
    /// Returns true only when a pressable hit with that key exists.
    pub fn activate_key(&mut self, key: &str) -> bool {
        if key.is_empty() || !self.hit_in_active_layer(key, true) {
            return false;
        }
        self.invoke_press(key);
        self.dirty = true;
        true
    }

    /// Focus a focusable keyed hit target and show the keyboard focus ring.
    /// Returns true only when a focusable hit with that key exists.
    pub fn focus_key_by_key(&mut self, key: &str) -> bool {
        if key.is_empty() || !self.hit_in_active_layer(key, false) {
            return false;
        }
        self.focus_key = Some(key.to_owned());
        self.focus_visible = true;
        self.dirty = true;
        true
    }

    /// Move keyboard focus to `key` from application code (a menu that just
    /// opened, a dialog's first field, a result list after a search) and show
    /// the focus ring.
    ///
    /// When the target is already focusable on the active layer, focus moves
    /// at once and this returns `true`. Otherwise (the view that creates the
    /// target has not been laid out yet) the request is remembered and applied
    /// after the next scene rebuilds that exposes the key, for at most
    /// [`FOCUS_REQUEST_FRAMES`] rebuilds; this returns `false`. A newer
    /// request replaces an older one.
    ///
    /// Opening an overlay layer saves the previous focus and closing it puts it
    /// back, so a menu focused this way hands focus back to its invoker when it
    /// closes.
    pub fn request_focus(&mut self, key: &str) -> bool {
        self.pending_focus = None;
        self.pending_focus_id = None;
        if key.is_empty() {
            return false;
        }
        if self.focus_key_by_key(key) {
            return true;
        }
        self.pending_focus = Some((key.to_owned(), FOCUS_REQUEST_FRAMES));
        // Make sure the frame that will expose the key is built.
        self.dirty = true;
        false
    }

    /// Focus the element whose accessibility-tree node id is `id`.
    ///
    /// Ids are derived from element keys ([`TreeId::from_key`]) and resolved
    /// against the current scene, with the same retry and focus-restore rules
    /// as [`Runtime::request_focus`]. Returns `false` while the request waits.
    pub fn request_focus_id(&mut self, id: TreeId) -> bool {
        self.pending_focus = None;
        self.pending_focus_id = None;
        if let Some(key) = self.key_for_tree_id(id) {
            return self.request_focus(&key);
        }
        self.pending_focus_id = Some((id, FOCUS_REQUEST_FRAMES));
        self.dirty = true;
        false
    }

    /// True while a [`Runtime::request_focus`] or [`Runtime::request_focus_id`]
    /// is waiting for its target.
    #[cfg(test)]
    pub const fn focus_request_pending(&self) -> bool {
        self.pending_focus.is_some() || self.pending_focus_id.is_some()
    }

    pub(super) fn key_for_tree_id(&self, id: TreeId) -> Option<String> {
        self.scene.hits.iter().find_map(|hit| {
            let key = hit.key.as_deref()?;
            (TreeId::from_key(key) == id).then(|| key.to_owned())
        })
    }

    /// Apply a queued focus request once its target exists; called after each
    /// scene rebuild, when the active layer and stale focus are settled.
    pub(super) fn resolve_pending_focus(&mut self) {
        if let Some((id, frames)) = self.pending_focus_id.take() {
            if let Some(key) = self.key_for_tree_id(id)
                && self.focus_key_by_key(&key)
            {
                return;
            }
            if frames > 1 {
                self.pending_focus_id = Some((id, frames - 1));
            }
        }
        let Some((key, frames)) = self.pending_focus.take() else {
            return;
        };
        if self.focus_key_by_key(&key) {
            return;
        }
        if frames > 1 {
            self.pending_focus = Some((key, frames - 1));
        }
    }

    /// Update focus from a pointer press without showing the keyboard focus ring.
    pub fn set_pointer_focus(&mut self, x: f32, y: f32) {
        let focusable = topmost_hit(&self.scene.hits, self.hit_max_layer, |hit| {
            hit.focusable
                && hit.rect.contains(x, y)
                && hit.clip_round.is_none_or(|clip| clip.contains(x, y))
        });
        let top_interactive_layer = self.interactive_hit_at(x, y).map(|hit| hit.layer);
        let next = focusable.and_then(|hit| {
            if !hit.takes_input(self.active_layer) {
                return None;
            }
            if top_interactive_layer.is_some_and(|layer| layer > hit.layer) {
                return None;
            }
            hit.key.as_deref().map(str::to_owned)
        });
        let changed = self.focus_key != next || self.focus_visible;
        self.focus_key = next;
        self.focus_visible = false;
        if changed {
            self.dirty = true;
        }
    }

    /// Dialog focus entry: when the active layer holds a `dialog`/`alertdialog` and nothing has
    /// focus, focus its first focusable key without showing the ring (the next Tab shows it).
    /// Returns whether focus moved. The runtime calls it when a new input layer becomes active.
    pub fn enter_dialog_focus(&mut self) -> bool {
        if self.focus_key.is_some() || self.active_layer == 0 {
            return false;
        }
        let layer = self.active_layer;
        let is_dialog = self.scene.hits.iter().any(|hit| {
            hit.layer == layer
                && hit.role.as_deref().is_some_and(|role| {
                    role.eq_ignore_ascii_case("dialog") || role.eq_ignore_ascii_case("alertdialog")
                })
        });
        if !is_dialog {
            return false;
        }
        let keys = self.focusable_keys();
        let Some(first) = self.dialog_start(&keys).cloned() else {
            return false;
        };
        self.focus_key = Some(first);
        self.focus_visible = false;
        self.dirty = true;
        true
    }

    /// Where a dialog opens: its first text field, else the element marked as the safe
    /// start, else the first focusable one.
    fn dialog_start<'a>(&self, keys: &'a [String]) -> Option<&'a String> {
        let hit = |key: &String| {
            self.scene.hits.iter().find(|hit| {
                hit.takes_input(self.active_layer) && hit.key.as_deref() == Some(key.as_str())
            })
        };
        let field = |key: &&String| {
            hit(key).is_some_and(|hit| {
                matches!(
                    hit.role.as_deref(),
                    Some("textbox" | "searchbox" | "combobox" | "textarea" | "text")
                )
            })
        };
        let marked = |key: &&String| {
            hit(key).is_some_and(|hit| hit.access.as_ref().is_some_and(|a| a.initial_focus))
        };
        keys.iter()
            .find(field)
            .or_else(|| keys.iter().find(marked))
            .or_else(|| keys.first())
    }

    /// Keys Tab visits on the active layer, in focus order: landmark order (main content first,
    /// navigation last, see `landmark_rank`) and one stop per roving group (`tablist`, `menu`,
    /// radio `group`, `listbox`), where the focused member or else the first member stands in
    /// for the whole group.
    pub fn tab_stops(&self) -> Vec<String> {
        self.focusable_keys()
    }

    fn focusable_keys(&self) -> Vec<String> {
        let hits = &self.scene.hits;
        let mut stops: Vec<(u8, usize, String)> = Vec::new();
        let mut roving: Vec<(usize, Option<String>, Option<String>)> = Vec::new();
        // (container hit index, first member key, focused member key)
        for (index, hit) in hits.iter().enumerate() {
            if !hit.focusable || !hit.takes_input(self.active_layer) {
                continue;
            }
            let Some(key) = hit.key.as_deref() else {
                continue;
            };
            if key.is_empty() {
                continue;
            }
            let rank = landmark_rank(hits, index);
            if let Some(group) = roving_group(hits, index) {
                let entry = roving.iter_mut().find(|(id, ..)| *id == group);
                let focused = (self.focus_key.as_deref() == Some(key)).then(|| key.to_owned());
                match entry {
                    Some((_, _, active)) => {
                        if focused.is_some() {
                            active.clone_from(&focused);
                        }
                    }
                    None => roving.push((group, Some(key.to_owned()), focused)),
                }
                continue;
            }
            stops.push((rank, index, key.to_owned()));
        }
        for (group, first, focused) in roving {
            let key = focused.or(first).unwrap_or_default();
            if key.is_empty() {
                continue;
            }
            let rank = landmark_rank(hits, group);
            stops.push((rank, group, key));
        }
        stops.sort_by_key(|(rank, order, _)| (*rank, *order));
        let mut keys: Vec<String> = Vec::with_capacity(stops.len());
        for (_, _, key) in stops {
            if !keys.iter().any(|existing| existing == &key) {
                keys.push(key);
            }
        }
        keys
    }
}

/// Hit targets whose role is one member of a roving group, keyed by the container role that must be
/// an ancestor. Tab visits the group once, arrows move inside.
fn roving_parent_role(role: &str) -> &'static [&'static str] {
    match role {
        "tab" => &["tablist"],
        "menuitem" | "menuitemradio" | "menuitemcheckbox" => &["menu", "menubar"],
        "radio" => &["radiogroup", "group"],
        "option" => &["listbox"],
        "treeitem" => &["tree", "treeitem"],
        _ => &[],
    }
}

/// Index of the nearest ancestor hit that is the roving container of `index`, if any.
fn roving_group(hits: &[crate::scene::HitTarget], index: usize) -> Option<usize> {
    let hit = hits.get(index)?;
    let role = hit.role.as_deref().unwrap_or_default();
    let containers = roving_parent_role(role);
    if containers.is_empty() {
        return None;
    }
    let mut current = hit.parent;
    for _ in 0..64 {
        let parent_index = current? as usize;
        let parent = hits.get(parent_index)?;
        let parent_role = parent.role.as_deref().unwrap_or_default();
        if containers.contains(&parent_role) {
            return Some(parent_index);
        }
        current = parent.parent;
    }
    None
}

/// Focus-order rank by landmark ancestor: `main` (or the composer) first, then the rest of the
/// page, then navigation, banner and footer landmarks. Lower ranks come first in Tab order.
fn landmark_rank(hits: &[crate::scene::HitTarget], index: usize) -> u8 {
    let hit = hits.get(index);
    if hit.and_then(|hit| hit.key.as_deref()) == Some("composer") {
        return 1;
    }
    let mut best = 3_u8;
    let mut current = hit.and_then(|hit| hit.parent);
    let mut steps = 0_u8;
    while let Some(parent_index) = current {
        if steps >= 64 {
            break;
        }
        steps += 1;
        let Some(parent) = hits.get(parent_index as usize) else {
            break;
        };
        let rank = match parent.role.as_deref().unwrap_or_default() {
            "main" => 0,
            "search" | "form" => 2,
            "navigation" => 4,
            "banner" => 5,
            "contentinfo" => 6,
            _ => 3,
        };
        best = best.min(rank);
        current = parent.parent;
    }
    best
}

/// Focus ring widths (px). The default ring is opaque and darkened/lightened toward the text
/// colour until it reaches [`RING_MIN_CONTRAST`] against the window background (WCAG 1.4.11).
const RING_TAB_PX: f32 = 1.0;
const RING_SEPARATOR_PX: f32 = 2.0;
const RING_DEFAULT_PX: f32 = 3.0;
const RING_MIN_CONTRAST: f32 = 3.0;

fn channel_luminance(value: u8) -> f32 {
    let v = f32::from(value) / 255.0;
    if v <= 0.039_28 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(color: Color) -> f32 {
    0.2126 * channel_luminance(color.r)
        + 0.7152 * channel_luminance(color.g)
        + 0.0722 * channel_luminance(color.b)
}

/// WCAG 2.x contrast ratio of two opaque colours.
#[must_use]
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

pub(super) fn mix(from: Color, to: Color, percent: u16) -> Color {
    let blend = |a: u8, b: u8| {
        let (a, b, p) = (u16::from(a), u16::from(b), percent.min(100));
        u8::try_from((a * (100 - p) + b * p) / 100).unwrap_or(u8::MAX)
    };
    Color::rgb(
        blend(from.r, to.r),
        blend(from.g, to.g),
        blend(from.b, to.b),
    )
}

/// `top` at its own alpha over the opaque `below`.
pub(super) fn composite(top: Color, below: Color) -> Color {
    let a = f32::from(top.a) / 255.0;
    let blend = |t: u8, b: u8| (f32::from(t) * a + f32::from(b) * (1.0 - a)).round() as u8;
    Color::rgb(
        blend(top.r, below.r),
        blend(top.g, below.g),
        blend(top.b, below.b),
    )
}

/// Surfaces the opaque focus ring can sit on: window, card, side panels, the frame, quiet fills and
/// selected rows. The ring keeps [`RING_MIN_CONTRAST`] against all of them.
fn ring_surfaces(theme: &Theme) -> [Color; 6] {
    if theme.dark {
        [
            theme.bg,
            theme.surface,
            Color::rgb(0x1f, 0x1f, 0x22),
            Color::rgb(0x24, 0x24, 0x27),
            Color::rgb(0x30, 0x30, 0x33),
            Color::rgb(0x17, 0x17, 0x1a),
        ]
    } else {
        [
            theme.bg,
            theme.surface,
            Color::rgb(0xfa, 0xfa, 0xfe),
            Color::rgb(0xf5, 0xf5, 0xf9),
            Color::rgb(0xe6, 0xe6, 0xea),
            Color::rgb(0xff, 0xff, 0xff),
        ]
    }
}

/// The default ring colour: `--ring`, pulled toward the text colour in 10% steps until it
/// separates from every surface it can sit on by [`RING_MIN_CONTRAST`].
fn visible_ring(theme: &Theme) -> Color {
    let base = theme.ring.alpha(255);
    let surfaces = ring_surfaces(theme);
    (0..=10)
        .map(|step| mix(base, theme.text, step * 10))
        .find(|candidate| {
            surfaces
                .iter()
                .all(|surface| contrast_ratio(*candidate, *surface) >= RING_MIN_CONTRAST)
        })
        .unwrap_or(theme.text)
}

/// Runtime focus ring styling: buttons/inputs use a
/// 3px opaque `--ring`, tab pills use a 1px ring, and resize separators use a
/// 2px muted outline.
pub(super) fn focus_ring_style(role: Option<&str>, theme: &Theme) -> (f32, Color) {
    let role = role.unwrap_or_default().trim().to_ascii_lowercase();
    // A text field already draws its own focused border; a thin ring completes it.
    if role == "tab" || role == "tab-role" || role == "textbox" {
        (RING_TAB_PX, visible_ring(theme))
    } else if role == "separator" || role.contains("splitter") {
        (RING_SEPARATOR_PX, theme.muted)
    } else {
        (RING_DEFAULT_PX, visible_ring(theme))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_ring_style_matches_roles() {
        let dark = Theme::dark();
        let (width, color) = focus_ring_style(Some("tab"), &dark);
        assert_eq!(width, 1.0);
        assert!(contrast_ratio(color, dark.bg) >= RING_MIN_CONTRAST);
        assert_eq!(focus_ring_style(Some("textbox"), &dark), (1.0, color));
        assert_eq!(
            focus_ring_style(Some("separator"), &dark),
            (2.0, dark.muted)
        );
        for theme in [Theme::dark(), Theme::light()] {
            for role in [Some("button"), None] {
                let (width, color) = focus_ring_style(role, &theme);
                assert_eq!(width, 3.0);
                assert_eq!(color.a, 255);
                assert!(contrast_ratio(color, theme.bg) >= RING_MIN_CONTRAST);
            }
        }
    }

    #[test]
    fn dialog_entry_focuses_first_control_of_a_dialog_layer_only() {
        use crate::el::{col, el};
        use crate::runtime::{Cx, Env};
        struct Open(bool);
        fn view(open: &Open, _: &mut Cx<Open>) -> crate::el::El {
            let mut root = col().w_full().h_full().child(
                el().key("base")
                    .role("button")
                    .focusable(true)
                    .size_px(80.0, 30.0),
            );
            if open.0 {
                root = root.child(
                    el().key("dlg")
                        .role("dialog")
                        .layer(1)
                        .size_px(120.0, 80.0)
                        .absolute(0.0, 40.0)
                        .child(
                            el().key("dlg.ok")
                                .role("button")
                                .focusable(true)
                                .size_px(60.0, 24.0),
                        ),
                );
            }
            root
        }
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(Open(false), view, (200.0, 200.0), env);
        rt.frame(0.0);
        assert!(!rt.enter_dialog_focus());
        *rt.state_mut() = Open(true);
        // The runtime enters the dialog by itself when its layer becomes active.
        rt.frame(0.0);
        assert_eq!(rt.focused_key(), Some("dlg.ok"));
        assert!(!rt.focus_visible());
        assert!(!rt.enter_dialog_focus());
    }
}
