//! Enter and exit motion of the shared overlay surfaces, as the reference's overlay primitives
//! play it: menus and popovers fade and scale in from 95% while sliding 8 px in, dialogs fade and
//! scale in from 95%, scrims fade, and every surface plays the same motion back on its way out.
//!
//! The runtime patches the retained scene ([`lumen_framework::El::enter`]), so none of this reruns the view.
//! Reduced motion and the first frame show the settled surface.

use lumen_framework::{Easing, Enter, Transition, transitions};

/// Where a popover opens relative to its trigger; the slide starts on the trigger's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) enum Side {
    /// Below the trigger (the default of menus and selects).
    Bottom,
    /// Above the trigger.
    Top,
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

/// Update card: slides in from the right by its own width over 200 ms ease-out and fades out
/// over 150 ms ease-in when dismissed (`update-card-enter` / `update-card-exit`).
pub(in crate::view) fn update_card(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::UPDATE_CARD_IN)
        .with_exit(transitions::UPDATE_CARD_OUT)
        .with_slide_fraction(1.0, 0.0)
}

/// Bottom subagent sheet: slides up from below over 220 ms `cubic-bezier(0.2, 0.8, 0.2, 1)`
/// (the native chat subagent sheet's `slide-in-from-bottom`), no fade, no exit slide.
pub(in crate::view) fn worker_sheet(key: &str) -> Enter {
    let slide = Transition::new(0.220, Easing::Sheet);
    Enter::fade(Enter::id_of(key), slide)
        .with_alpha(1.0)
        .with_slide_fraction(0.0, 1.0)
}

/// Sidebar board sheet: revealed by a left-to-right clip over 300 ms
/// `cubic-bezier(0.16, 1, 0.3, 1)` and closed back over 200 ms `cubic-bezier(0.7, 0, 0.84, 0)`.
pub(in crate::view) fn kanban_sheet(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::KANBAN_IN)
        .with_exit(transitions::KANBAN_OUT)
        .with_alpha(1.0)
        .with_clip_x()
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
    fn the_update_card_slides_its_own_width_and_the_worker_sheet_rises() {
        let card = update_card("u");
        assert_eq!(card.slide_fraction, (1.0, 0.0));
        assert_eq!(card.enter, transitions::UPDATE_CARD_IN);
        assert_eq!(card.exit, Some(transitions::UPDATE_CARD_OUT));
        let sheet = worker_sheet("s");
        assert_eq!(sheet.slide_fraction, (0.0, 1.0));
        assert_eq!(sheet.alpha, 1.0);
        assert_eq!(sheet.enter.duration, 0.220);
        assert_eq!(sheet.enter.easing, Easing::Sheet);
        let board = kanban_sheet("b");
        assert!(board.clip_x);
        assert_eq!(board.enter, transitions::KANBAN_IN);
        assert_eq!(board.exit, Some(transitions::KANBAN_OUT));
    }

    #[test]
    fn a_shadow_keeps_its_id_while_the_panel_grows() {
        assert_eq!(shadow(10.2, 20.4).id, shadow(10.0, 20.0).id);
        assert_ne!(shadow(10.0, 20.0).id, shadow(11.0, 20.0).id);
    }
}
