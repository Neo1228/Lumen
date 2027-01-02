//! Shared overlay chrome: the full-window root, the dim scrim and the dialog/popover surfaces.

use crate::view::prelude::*;
use crate::view::theme::{Elevation, Material, RADIUS_LG, SPACE_MD, floating_border, locate, over};
use lumen_framework::{Shadow, ShadowLayer};

/// How far the root view raises each window-level overlay (see [`El::raise`]). Every layer is
/// composited whole, so an overlay covers the text of everything in a lower band. Inside one
/// overlay, and in the base panes below the first band, layers stay between 0 and 5.
pub(in crate::view) mod lift {
    pub(in crate::view) const BROWSER: u8 = 9;
    pub(in crate::view) const PAGE: u8 = 15;
    pub(in crate::view) const PANEL: u8 = 21;
    pub(in crate::view) const TOAST: u8 = 28;
    pub(in crate::view) const FLOATING: u8 = 35;
    pub(in crate::view) const DIALOG: u8 = 50;
    pub(in crate::view) const ONBOARDING: u8 = 60;
    pub(in crate::view) const CRASH: u8 = 70;
    pub(in crate::view) const ABOUT: u8 = 90;
    pub(in crate::view) const PRODUCT_DIALOG: u8 = 100;
    pub(in crate::view) const LIGHTBOX: u8 = 110;
    pub(in crate::view) const SWITCHER: u8 = 120;
    /// Menus and dropdowns, which also open over dialogs.
    pub(in crate::view) const MENU: u8 = 130;
    pub(in crate::view) const APP_MENU: u8 = 140;
    pub(in crate::view) const TOOLTIP: u8 = 150;
    pub(in crate::view) const DRAG: u8 = 160;
}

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
        .child(if panel.role.is_none() {
            super::frame::with_safe_start(panel).role("dialog").modal()
        } else {
            super::frame::with_safe_start(panel).modal()
        })
}

/// Give an overlay panel its material: fill and matching hairline border. The one place the
/// look of popovers and sheets is decided.
pub(in crate::view) fn material_surface(el: El, material: Material) -> El {
    let fill = material.fill();
    let border = if material == Material::Popover {
        t().border_raised
    } else {
        floating_border()
    };
    el.fill(fill).border(over(border, fill), 1.0)
}

/// Centred dialog panel surface: rounded, with the floating border on the opaque dialog surface.
pub(in crate::view) fn dialog_surface(key: impl Into<String>) -> El {
    let key = key.into();
    material_surface(
        col().enter(super::enter::dialog(&key)).key(key),
        Material::Sheet,
    )
    .radius(RADIUS_LG)
    .shadow(Elevation::Dialog.shadow())
    .clip_rounded()
}

/// The drop layer of `level` under a panel at `(left, top)` of size `w x h`. Add the returned
/// elements to the overlay root before the panel.
pub(in crate::view) fn elevate(
    level: Elevation,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    radius: f32,
) -> Vec<El> {
    level.drop_layer().map_or_else(Vec::new, |layer| {
        drop_shadow(
            left,
            top,
            w,
            h,
            radius,
            layer.dy,
            layer.blur,
            (layer.dark_alpha, layer.light_alpha),
        )
    })
}

/// Soft drop shadow behind a panel at `(left, top)` of size `w x h`: offset `dy`, blur `blur`
/// and the peak alpha of each theme. Add the returned layer element to the overlay root before
/// the panel.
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
    let total = if t().dark { dark_alpha } else { light_alpha };
    let alpha = (total.clamp(0.0, 1.0) * 255.0).round() as u8;
    let layer = ShadowLayer::new(0.0, dy, blur, 0.0, Color::rgba(0, 0, 0, alpha));
    vec![
        row()
            .size(Size::Fixed(w), Size::Fixed(h))
            .absolute(left, top)
            .radius(radius)
            .shadow(Shadow::one(layer))
            .enter(super::enter::shadow(left, top)),
    ]
}

/// Menu/popover panel surface below its trigger: 12px corners and 8px padding.
pub(in crate::view) fn popover_surface(key: impl Into<String>) -> El {
    popover_surface_on(key, super::enter::Side::Bottom)
}

/// [`popover_surface`] opening on `side` of its trigger, so it slides out of the right edge.
pub(in crate::view) fn popover_surface_on(key: impl Into<String>, side: super::enter::Side) -> El {
    let key = key.into();
    material_surface(
        col().enter(super::enter::popover(&key, side)).key(key),
        Material::Popover,
    )
    .radius(RADIUS_LG)
    .padding(Edges::all(SPACE_MD))
    .gap(0.0)
}

/// A ring layer of a flash overlay: `inset` px outside the box, `width` px border and alpha.
fn rim_layer(width: f32, height: f32, radius: f32, inset: f32, border: f32, color: Color) -> El {
    row()
        .size(
            Size::Fixed(width + 2.0 * inset),
            Size::Fixed(height + 2.0 * inset),
        )
        .absolute(-inset, -inset)
        .border(color, border)
        .radius(radius + inset)
}

/// The pane focus rim flash over a pane of `width` x `height`: 1.5 px border at 68%, a 2 px
/// outer ring at 34% and a soft stacked halo for the 18 px glow, all played by `flash`.
pub(in crate::view) fn pane_focus_rim(
    key: String,
    width: f32,
    height: f32,
    radius: f32,
    flash: lumen_framework::Flash,
) -> El {
    let base = locate();
    let a = |pct: f32| base.alpha((pct * 255.0).round() as u8);
    col()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(3)
        .flash(flash)
        .child(rim_layer(width, height, radius, 0.0, 1.5, a(0.68)))
        .child(rim_layer(width, height, radius, 2.0, 2.0, a(0.34)))
        .child(rim_layer(width, height, radius, 5.0, 4.0, a(0.16)))
        .child(rim_layer(width, height, radius, 10.0, 5.0, a(0.10)))
        .child(rim_layer(width, height, radius, 16.0, 5.0, a(0.05)))
}

/// The reveal-current-workspace glow around a card of `width` x `height`: 1.5 px border at 68%,
/// a 1 px ring at 34% and a 14 px halo, scaled 0.992 -> 1.006 by `flash`.
pub(in crate::view) fn workspace_reveal_glow(
    key: String,
    width: f32,
    height: f32,
    radius: f32,
    flash: lumen_framework::Flash,
) -> El {
    let base = locate();
    let a = |pct: f32| base.alpha((pct * 255.0).round() as u8);
    col()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(3)
        .flash(flash)
        .child(rim_layer(width, height, radius, 0.0, 1.5, a(0.68)))
        .child(rim_layer(width, height, radius, 1.0, 1.0, a(0.34)))
        .child(rim_layer(width, height, radius, 4.0, 4.0, a(0.16)))
        .child(rim_layer(width, height, radius, 9.0, 5.0, a(0.10)))
        .child(rim_layer(width, height, radius, 14.0, 5.0, a(0.05)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popovers_slide_out_of_the_side_they_open_on() {
        use super::super::enter::Side;
        let below = popover_surface("p.below");
        let above = popover_surface_on("p.above", Side::Top);
        assert_eq!(
            below.style.enter.map(|enter| enter.slide),
            Some((0.0, -8.0))
        );
        assert_eq!(above.style.enter.map(|enter| enter.slide), Some((0.0, 8.0)));
    }

    #[test]
    fn elevation_drops_a_layer_only_for_floating_levels() {
        assert_eq!(
            elevate(Elevation::Popover, 0.0, 0.0, 10.0, 10.0, 4.0).len(),
            1
        );
        assert!(elevate(Elevation::Card, 0.0, 0.0, 10.0, 10.0, 4.0).is_empty());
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
}
