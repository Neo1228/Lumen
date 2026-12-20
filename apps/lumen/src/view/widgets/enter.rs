//! Enter and exit motion of the shared overlay surfaces, as the reference's overlay primitives
//! play it: menus and popovers fade and scale in from 95% while sliding 8 px in, dialogs fade and
//! scale in from 95%, scrims fade, and every surface plays the same motion back on its way out.
//!
//! The runtime patches the retained scene ([`El::enter`]), so none of this reruns the view.
//! Reduced motion and the first frame show the settled surface.

use lumen_framework::{Easing, Enter, Transition, transitions};

/// Where a popover opens relative to its trigger; the slide starts on the trigger's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) enum Side {
    /// Below the trigger (the default of menus and selects).
    Bottom,
    /// Above the trigger.
    Top,
    /// Left of the trigger.
    Left,
    /// Right of the trigger.
    Right,
}

/// Slide distance of a popover (`slide-in-from-*-2`: 0.5rem).
pub(in crate::view) const POPOVER_SLIDE_PX: f32 = 8.0;
/// Scale a popover or dialog starts from (`zoom-in-95`).
pub(in crate::view) const ZOOM_FROM: f32 = 0.95;

/// Menu, popover and tooltip surface keyed `key` opening on `side` of its trigger.
pub(in crate::view) fn popover(key: &str, side: Side) -> Enter {
    let (slide, origin) = match side {
        Side::Bottom => ((0.0, -POPOVER_SLIDE_PX), (0.5, 0.0)),
        Side::Top => ((0.0, POPOVER_SLIDE_PX), (0.5, 1.0)),
        Side::Left => ((POPOVER_SLIDE_PX, 0.0), (1.0, 0.5)),
        Side::Right => ((-POPOVER_SLIDE_PX, 0.0), (0.0, 0.5)),
    };
    Enter::fade(Enter::id_of(key), transitions::POPOVER_IN)
        .with_exit(transitions::POPOVER_OUT)
        .with_scale(ZOOM_FROM, origin)
        .with_slide(slide.0, slide.1)
}

/// Dialog panel keyed `key`: fade and scale from 95% about its centre, 200 ms both ways.
pub(in crate::view) fn dialog(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::DIALOG_IN)
        .with_exit(transitions::DIALOG_OUT)
        .with_scale(ZOOM_FROM, (0.5, 0.5))
}

/// Dim scrim keyed `key`: a plain fade, 200 ms both ways.
pub(in crate::view) fn scrim(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::DIALOG_IN).with_exit(transitions::DIALOG_OUT)
}

/// The soft shadow under a panel whose top-left is `(left, top)`: a fade shared by all its layers
/// (they sit in the same group), steady while the panel changes size.
pub(in crate::view) fn shadow(left: f32, top: f32) -> Enter {
    let id = Enter::id_of(&format!("shadow:{}:{}", left.round(), top.round()));
    Enter::fade(id, transitions::POPOVER_IN).with_exit(transitions::POPOVER_OUT)
}

/// A card of the toast stack: fades in while rising 24 px, and sinks away again.
pub(in crate::view) fn toast(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::TOAST_STACK)
        .with_exit(Transition::new(0.2, Easing::EaseIn))
        .with_slide(0.0, TOAST_RISE_PX)
}

/// Distance a toast rises while entering.
pub(in crate::view) const TOAST_RISE_PX: f32 = 24.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popovers_start_from_their_trigger_side_at_95_percent() {
        let below = popover("menu", Side::Bottom);
        assert_eq!(below.scale, 0.95);
        assert_eq!(below.slide, (0.0, -8.0));
        assert_eq!(below.origin, (0.5, 0.0));
        assert_eq!(popover("menu", Side::Top).slide, (0.0, 8.0));
        assert_eq!(popover("menu", Side::Left).slide, (8.0, 0.0));
        assert_eq!(popover("menu", Side::Right).slide, (-8.0, 0.0));
        assert_eq!(below.enter, transitions::POPOVER_IN);
        assert_eq!(below.exit, Some(transitions::POPOVER_OUT));
    }

    #[test]
    fn dialogs_scale_about_the_centre_and_scrims_only_fade() {
        let panel = dialog("d");
        assert_eq!((panel.scale, panel.origin), (0.95, (0.5, 0.5)));
        assert_eq!(panel.slide, (0.0, 0.0));
        assert_eq!(panel.enter.duration, 0.2);
        let dim = scrim("s");
        assert_eq!((dim.scale, dim.slide, dim.alpha), (1.0, (0.0, 0.0), 0.0));
    }

    #[test]
    fn a_shadow_keeps_its_id_while_the_panel_grows() {
        assert_eq!(shadow(10.2, 20.4).id, shadow(10.0, 20.0).id);
        assert_ne!(shadow(10.0, 20.0).id, shadow(11.0, 20.0).id);
    }
}
