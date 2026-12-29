//! Enter and exit motion of the shared overlay surfaces, as the reference's overlay primitives
//! play it: menus and popovers fade and scale in from 95% while sliding 8 px in, dialogs fade and
//! scale in from 95%, scrims fade, and every surface plays the same motion back on its way out.
//!
//! The runtime patches the retained scene ([`lumen_framework::El::enter`]), so none of this reruns the view.
//! Reduced motion and the first frame show the settled surface.

#[cfg(test)]
use lumen_framework::{Easing, Transition};
use lumen_framework::{Enter, Flash, FlashStop, transitions};

/// Where a popover opens relative to its trigger; the slide starts on the trigger's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) enum Side {
    /// Below the trigger (the default of menus and selects).
    Bottom,
    /// Above the trigger.
    Top,
    /// Right of the trigger.
    Right,
    /// Left of the trigger.
    Left,
}

/// Slide distance of a popover (`slide-in-from-*-2`: 0.5rem).
pub(in crate::view) const POPOVER_SLIDE_PX: f32 = 8.0;
/// Scale a popover or dialog starts from (`zoom-in-95`).
pub(in crate::view) const ZOOM_FROM: f32 = 0.95;

/// Menu, popover and tooltip surface keyed `key` opening on `side` of its trigger.
pub(in crate::view) fn popover(key: &str, side: Side) -> Enter {
    let (slide, origin) = from_side(side);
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
    Enter::fade(Enter::id_of(key), transitions::WORKER_SHEET)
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
        .with_exit(transitions::TOAST_OUT)
        .with_slide(0.0, TOAST_RISE_PX)
}

/// A drawer or side sheet sliding its whole width in from the screen edge on `from` (`Left` or
/// `Right`), and back on the way out.
pub(in crate::view) fn drawer(key: &str, from: Side) -> Enter {
    let x = if from == Side::Left { -1.0 } else { 1.0 };
    Enter::fade(Enter::id_of(key), transitions::DRAWER_IN)
        .with_exit(transitions::DRAWER_OUT)
        .with_alpha(1.0)
        .with_slide_fraction(x, 0.0)
}

/// An inline bar (find, rename, filter) or banner that appears on `side` of its anchor: a fade
/// with a short slide from the anchor.
pub(in crate::view) fn panel(key: &str, side: Side) -> Enter {
    let (slide, _) = from_side(side);
    Enter::fade(Enter::id_of(key), transitions::INLINE_IN)
        .with_exit(transitions::INLINE_OUT)
        .with_slide(slide.0, slide.1)
}

/// A row appended to a list. Only inserts move: a removed row leaves at once, so a ghost never
/// covers the rows that close the gap.
pub(in crate::view) fn list_insert(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::LIST_INSERT).with_slide(0.0, -LIST_INSERT_PX)
}

/// Distance a new list row settles down from.
pub(in crate::view) const LIST_INSERT_PX: f32 = 4.0;

/// Content that changes state (loading, empty, ready): key it by the state so a change fades in.
pub(in crate::view) fn state_swap(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::STATE_SWAP)
}

/// Offset an overlay starts from, and the point it scales about, when it opens on `side`.
fn from_side(side: Side) -> ((f32, f32), (f32, f32)) {
    match side {
        Side::Bottom => ((0.0, -POPOVER_SLIDE_PX), (0.5, 0.0)),
        Side::Top => ((0.0, POPOVER_SLIDE_PX), (0.5, 1.0)),
        Side::Right => ((-POPOVER_SLIDE_PX, 0.0), (0.0, 0.5)),
        Side::Left => ((POPOVER_SLIDE_PX, 0.0), (1.0, 0.5)),
    }
}

/// Distance a toast rises while entering.
pub(in crate::view) const TOAST_RISE_PX: f32 = 24.0;

/// Settings shell enter: `settings-shell-enter`, 180 ms ease-out, opacity 0 and translateY(8px)
/// to settled. One-shot on mount of the settings view shell.
pub(in crate::view) fn settings_shell(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::SETTINGS_SHELL)
        .with_slide(0.0, SETTINGS_SHELL_RISE_PX)
}

/// Settings shell translate distance (`translateY(8px)`).
pub(in crate::view) const SETTINGS_SHELL_RISE_PX: f32 = 8.0;

/// Media stage image swap: `media-stage-crossfade`, 120 ms ease-out, opacity 0.28 to 1.
/// Key it by the displayed media so a swap replays the crossfade.
pub(in crate::view) fn media_stage(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::MEDIA_CROSSFADE).with_alpha(MEDIA_CROSSFADE_FROM)
}

/// Opacity a media stage image starts its crossfade from (`media-stage-crossfade`).
pub(in crate::view) const MEDIA_CROSSFADE_FROM: f32 = 0.28;

/// Browser agent cursor glow breathe: `browser-agent-glow-breathe`, 2.4 s ease-in-out infinite,
/// opacity 0.55 -> 1 -> 0.55. Reduced motion holds the glow steady at full opacity.
pub(in crate::view) fn browser_agent_glow() -> Flash {
    let t = transitions::BROWSER_GLOW;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.55))
        .with_stop(FlashStop::new(0.50, 1.0))
        .with_stop(FlashStop::new(1.0, 0.55))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 1.0))
}

/// Sidebar section fold/unfold: `sidebar-workspaces-fold` / `-unfold`, 180 ms
/// `cubic-bezier(0.16, 1, 0.3, 1)`, clipping from `inset(0)` to `inset(0 0 100% 0)` (vertical
/// collapse) while the header shift `shift` moves the list the other way on exit than on enter.
pub(in crate::view) fn sidebar_fold(key: &str, shift: f32) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::SIDEBAR_FOLD)
        .with_alpha(1.0)
        .with_clip_y()
        .with_slide(0.0, -shift)
        .with_exit_slide(0.0, shift)
        .with_exit(transitions::SIDEBAR_FOLD)
}

/// Agent board card: enter 240 ms `cubic-bezier(0.2, 0, 0, 1)` from opacity 0 and scale 0.96,
/// exit 180 ms `cubic-bezier(0.4, 0, 1, 1)` back to opacity 0 and scale 0.96.
pub(in crate::view) fn board_card(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::BOARD_CARD_IN)
        .with_exit(transitions::BOARD_CARD_OUT)
        .with_scale(0.96, (0.5, 0.5))
}

/// Context menu, submenu and dropdown menu open: 150 ms CSS `ease` fade, slide 8 px from the
/// trigger side and scale from 0.98 (`zoom-in-[0.98]`); closes at 95% (`zoom-out-95`).
pub(in crate::view) fn context_menu(key: &str, side: Side) -> Enter {
    let (slide, origin) = from_side(side);
    Enter::fade(Enter::id_of(key), transitions::POPOVER_IN)
        .with_exit(transitions::POPOVER_OUT)
        .with_scale(CONTEXT_MENU_ZOOM_FROM, origin)
        .with_exit_scale(CONTEXT_MENU_ZOOM_OUT)
        .with_slide(slide.0, slide.1)
}

/// Starting scale of a context menu (`zoom-in-[0.98]`).
pub(in crate::view) const CONTEXT_MENU_ZOOM_FROM: f32 = 0.98;
/// Ending scale of a closing context menu (`zoom-out-95`).
pub(in crate::view) const CONTEXT_MENU_ZOOM_OUT: f32 = 0.95;

/// Tab-entry caret: `tab-entry-caret`, 850 ms step-end infinite (visible 425 ms, hidden 425 ms).
/// Draw the caret as its own keyed element with this flash; reduced motion holds it visible.
pub(in crate::view) fn tab_entry_caret() -> Flash {
    let t = transitions::TAB_ENTRY_CARET;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0))
        .with_stop(FlashStop::new(0.50, 0.0))
        .with_stop(FlashStop::new(1.0, 1.0))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 1.0))
}

#[cfg(test)]
/// Compact agent expansion content reveal: 180 ms `cubic-bezier(0.16, 1, 0.3, 1)`, opacity 0 and
/// translateY(-2px) to settled. The grid row height uses the same curve (see
/// [`transitions::COMPACT_EXPANSION`]).
pub(in crate::view) fn compact_expansion_content(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::COMPACT_EXPANSION).with_slide(0.0, -2.0)
}

#[cfg(test)]
/// Quiet turn leave: `native-chat-quiet-turn-leave`, 580 ms linear overall; the rows fade over
/// the first 300 ms (ease) and only then collapse their space and the 16 px gap over the last
/// 280 ms (`cubic-bezier(0.2, 0, 0, 1)`). Mount is instant (only the exit plays).
pub(in crate::view) fn quiet_turn_leave(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), Transition::new(0.0, Easing::Linear))
        .with_alpha(1.0)
        .with_clip_y()
        .with_exit_slide(0.0, -QUIET_TURN_GAP_PX)
        .with_exit(transitions::QUIET_TURN_LEAVE)
        .with_exit_fade(transitions::QUIET_TURN_FADE)
        .with_exit_collapse(0.300, transitions::QUIET_TURN_COLLAPSE)
}

#[cfg(test)]
/// Gap closed while a quiet turn leaves (`-1rem` margins).
pub(in crate::view) const QUIET_TURN_GAP_PX: f32 = 16.0;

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
        assert_eq!(popover("menu", Side::Left).slide, (8.0, 0.0));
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
    fn drawers_slide_their_own_width_from_their_edge_and_back() {
        let right = drawer("d", Side::Right);
        assert_eq!(right.slide_fraction, (1.0, 0.0));
        assert_eq!(right.alpha, 1.0);
        assert_eq!(right.exit, Some(transitions::DRAWER_OUT));
        assert_eq!(drawer("d", Side::Left).slide_fraction, (-1.0, 0.0));
    }

    #[test]
    fn inline_motion_is_shorter_than_overlay_motion_and_inserts_never_ghost() {
        assert_eq!(panel("b", Side::Bottom).slide, (0.0, -8.0));
        assert_eq!(panel("b", Side::Bottom).exit, Some(transitions::INLINE_OUT));
        assert_eq!(list_insert("row").exit, None);
        assert_eq!(state_swap("s").exit, None);
        assert_eq!(state_swap("s").slide, (0.0, 0.0));
    }

    #[test]
    fn every_enter_is_settled_under_reduced_motion() {
        for enter in [
            drawer("d", Side::Right),
            panel("b", Side::Top),
            list_insert("r"),
            state_swap("s"),
        ] {
            assert_eq!(enter.enter_progress(0.0, true), 1.0);
        }
    }

    #[test]
    fn a_shadow_keeps_its_id_while_the_panel_grows() {
        assert_eq!(shadow(10.2, 20.4).id, shadow(10.0, 20.0).id);
        assert_ne!(shadow(10.0, 20.0).id, shadow(11.0, 20.0).id);
    }
}
