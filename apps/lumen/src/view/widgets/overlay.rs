//! Shared overlay chrome: the full-window root, the dim scrim and the dialog/popover surfaces.

use crate::view::prelude::*;
use crate::view::theme::{RADIUS_LG, floating_border, over};

/// Full-window overlay root painted above the app (absolute at the origin, layer 1).
pub(in crate::view) fn overlay_root(width: f32, height: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
}

/// Full-window scrim behind an overlay; pressing it runs `press` (usually closing the overlay).
pub(in crate::view) fn scrim(
    key: &str,
    label: &str,
    width: f32,
    height: f32,
    alpha: u8,
    press: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .fill(Color::rgba(0, 0, 0, alpha))
        .enter(super::enter::scrim(key))
        .on_press(press)
}

/// Overlay root holding a scrim under an absolutely positioned panel. The panel is exposed as a
/// modal dialog, so assistive technology keeps focus inside it while it is open.
pub(in crate::view) fn modal_overlay(width: f32, height: f32, scrim: El, panel: El) -> El {
    overlay_root(width, height)
        .child(scrim)
        .child(panel.modal())
}

/// Centred dialog panel surface: `rounded-lg border border-floating-border` on the
/// dialog surface (96% background).
pub(in crate::view) fn dialog_surface(key: impl Into<String>) -> El {
    let key = key.into();
    col()
        .enter(super::enter::dialog(&key))
        .key(key)
        .fill(t().dialog_surface)
        .border(over(floating_border(), t().dialog_surface), 1.0)
        .radius(RADIUS_LG)
        .clip()
}

/// Soft drop shadow behind a panel at `(left, top)` of size `w x h`, drawn as stacked translucent
/// rounded rectangles (the framework has no blur): offset `dy`, blur `blur` and the peak alpha of
/// each theme, as in `shadow-[0_12px_32px_rgba(0,0,0,0.45)]`. Add the returned layers to the
/// overlay root before the panel.
#[allow(
    clippy::too_many_arguments,
    reason = "a panel rectangle, its radius, offset, blur and the two theme alphas"
)]
pub(in crate::view) fn drop_shadow(
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    radius: f32,
    dy: f32,
    blur: f32,
    (dark_alpha, light_alpha): (f32, f32),
) -> Vec<El> {
    const LAYERS: usize = 6;
    let total = if t().dark { dark_alpha } else { light_alpha };
    // Each layer adds its alpha where layers overlap, so the centre reaches roughly `total`
    // and the rim fades out over `blur / 2` (a gaussian of sigma `blur / 2` has about that reach).
    let per_layer = 1.0 - (1.0 - total).powf(1.0 / LAYERS as f32);
    (0..LAYERS)
        .map(|index| {
            let spread = blur * 0.5 * (LAYERS - index) as f32 / LAYERS as f32;
            row()
                .size(Size::Fixed(w + 2.0 * spread), Size::Fixed(h + 2.0 * spread))
                .absolute(left - spread, top + dy - spread)
                .radius(radius + spread)
                .fill(Color::rgba(0, 0, 0, (per_layer * 255.0).round() as u8))
                .enter(super::enter::shadow(left, top))
        })
        .collect()
}

/// Menu/popover panel surface: `rounded-[12px] border p-[6px]` (the 1px border folded into 7px).
pub(in crate::view) fn popover_surface(key: impl Into<String>) -> El {
    let key = key.into();
    col()
        .enter(super::enter::popover(&key, super::enter::Side::Bottom))
        .key(key)
        .fill(t().popover)
        .border(over(t().menu_border, t().popover), 1.0)
        .radius(12.0)
        .padding(Edges::all(8.0))
        .gap(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::theme::t;
    use lumen_framework::Position;

    #[test]
    fn overlay_root_covers_the_window_on_the_top_layer() {
        let root = overlay_root(800.0, 600.0);
        assert_eq!(root.style.width, Size::Fixed(800.0));
        assert_eq!(root.style.height, Size::Fixed(600.0));
        assert_eq!(root.style.layer, 1);
        assert_eq!(root.style.position, Position::Absolute { x: 0.0, y: 0.0 });
    }

    #[test]
    fn scrim_carries_key_role_label_fill_and_size() {
        let el = scrim("x.scrim", "Close dialog", 800.0, 600.0, 140, |_s| {});
        assert_eq!(el.key.as_deref(), Some("x.scrim"));
        assert_eq!(el.role.as_deref(), Some("button"));
        assert_eq!(el.label.as_deref(), Some("Close dialog"));
        assert_eq!(el.style.width, Size::Fixed(800.0));
        assert_eq!(el.style.height, Size::Fixed(600.0));
        assert_eq!(el.style.fill, Some(Color::rgba(0, 0, 0, 140)));
        assert_eq!(el.style.position, Position::Absolute { x: 0.0, y: 0.0 });
    }

    #[test]
    fn modal_overlay_orders_scrim_then_panel() {
        let s = scrim("x.scrim", "Dismiss", 400.0, 300.0, 12, |_s| {});
        let p = dialog_surface("x.dialog");
        let root = modal_overlay(400.0, 300.0, s, p);
        assert_eq!(root.children.len(), 2);
        assert_eq!(root.children[0].key.as_deref(), Some("x.scrim"));
        assert_eq!(root.children[1].key.as_deref(), Some("x.dialog"));
        assert!(
            root.children[1]
                .access
                .as_deref()
                .is_some_and(|access| access.modal),
            "the panel of a modal overlay carries the modal flag"
        );
        assert!(
            root.children[0]
                .access
                .as_deref()
                .is_none_or(|access| !access.modal),
            "the scrim stays a plain button"
        );
    }

    #[test]
    fn dialog_and_popover_surfaces_use_their_tokens() {
        crate::theme_tokens::set_dark(true);
        let dialog = dialog_surface("d");
        assert_eq!(dialog.style.fill, Some(t().dialog_surface));
        assert_eq!(dialog.style.radius, RADIUS_LG);
        assert_eq!(
            dialog.style.border,
            Some(over(floating_border(), t().dialog_surface))
        );
        assert!(dialog.style.clip_children);

        let pop = popover_surface("p");
        assert_eq!(pop.style.fill, Some(t().popover));
        assert_eq!(pop.style.radius, 12.0);
        assert_eq!(pop.style.padding, Edges::all(8.0));
        assert!(!pop.style.clip_children);
    }
}
