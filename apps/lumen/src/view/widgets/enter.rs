//! Enter and exit motion of the shared overlay surfaces, as the reference's overlay primitives
//! play it: menus and popovers fade and scale in from 95% while sliding 8 px in, dialogs fade and
//! scale in from 95%, scrims fade, and every surface plays the same motion back on its way out.
//!
//! The runtime patches the retained scene ([`lumen_framework::El::enter`]), so none of this reruns the view.
//! Reduced motion and the first frame show the settled surface.

#![allow(
    dead_code,
    reason = "shared motion helpers; view call sites are wired by their owners"
)]

use lumen_framework::{Color, Easing, Enter, Flash, FlashStop, Transition, transitions};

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

/// Compact agent expansion content reveal: 180 ms `cubic-bezier(0.16, 1, 0.3, 1)`, opacity 0 and
/// translateY(-2px) to settled. The grid row height uses the same curve (see
/// [`transitions::COMPACT_EXPANSION`]).
pub(in crate::view) fn compact_expansion_content(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::COMPACT_EXPANSION).with_slide(0.0, -2.0)
}

/// Contextual tour target ring: `contextual-tour-target-ring`, 1.8 s ease-out infinite, scale
/// 0.68 -> 2.4 and opacity 0.72 -> 0 (reaching 0 at 72%). Reduced motion shows the static ring at
/// opacity 0.72 and scale 1.28.
pub(in crate::view) fn tour_target_ring() -> Flash {
    let t = transitions::TOUR_RING;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.72).scaled(0.68))
        .with_stop(FlashStop::new(0.72, 0.0).scaled(2.4))
        .with_stop(FlashStop::new(1.0, 0.0).scaled(2.4))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 0.72).scaled(1.28))
}

/// Feature wall marquee: `feature-wall-marquee-flow`, 36 s linear infinite, translating the
/// duplicated track by half its own width (`-50%`) so the loop is seamless.
pub(in crate::view) fn feature_marquee() -> Flash {
    let t = transitions::FEATURE_MARQUEE;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).shift_fraction(0.0, 0.0))
        .with_stop(FlashStop::new(1.0, 1.0).shift_fraction(-0.5, 0.0))
        .repeating()
}

/// Feature wall fake cursor click pulse: `feature-wall-click-ring`, 460 ms ease-out, scale 0.4 ->
/// 1.4 and opacity 0.9 -> 0, holding the settled transparent state (`forwards`).
pub(in crate::view) fn feature_click_ring() -> Flash {
    let t = transitions::FEATURE_CLICK_RING;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.9).scaled(0.4))
        .with_stop(FlashStop::new(1.0, 0.0).scaled(1.4))
        .with_reduced_stop(FlashStop::new(1.0, 0.0).scaled(1.4))
}

/// Feature wall received-message tint: `feature-wall-msg-pop`, 1100 ms ease-out, colour
/// `rgb(180 83 9)` held to 70% then fading to the foreground `foreground`.
pub(in crate::view) fn feature_msg_pop(foreground: Color) -> Flash {
    let amber = Color::rgb(180, 83, 9);
    let t = transitions::FEATURE_POP;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).tinted(amber))
        .with_stop(FlashStop::new(0.70, 1.0).tinted(amber))
        .with_stop(FlashStop::new(1.0, 1.0).tinted(foreground))
        .with_reduced_stop(FlashStop::new(1.0, 1.0).tinted(foreground))
}

/// Feature wall child card enter: `feature-wall-child-card-in`, 260 ms ease-out, opacity 0 and
/// translateY(4px) to settled (`both`).
pub(in crate::view) fn feature_child_card(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::FEATURE_CHILD_CARD).with_slide(0.0, 4.0)
}

/// Feature wall limits meta pulse: `feature-wall-meta-pulse`, 1100 ms ease-out once, colour
/// `rgb(220 38 38)` -> `rgb(22 163 74)` at 20% with scale 1.08 then back to scale 1.
pub(in crate::view) fn feature_meta_pulse() -> Flash {
    let red = Color::rgb(220, 38, 38);
    let green = Color::rgb(22, 163, 74);
    let t = transitions::FEATURE_POP;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).tinted(red).scaled(1.0))
        .with_stop(FlashStop::new(0.20, 1.0).tinted(green).scaled(1.08))
        .with_stop(FlashStop::new(1.0, 1.0).tinted(green).scaled(1.0))
        .with_reduced_stop(FlashStop::new(1.0, 1.0).tinted(green).scaled(1.0))
}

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
/// exit 180 ms `cubic-bezier(0.4, 0, 1, 1)` back to opacity 0 and scale 0.96. The group move
/// between lanes uses [`transitions::BOARD_MOVE`] (260 ms).
pub(in crate::view) fn board_card(key: &str) -> Enter {
    Enter::fade(Enter::id_of(key), transitions::BOARD_CARD_IN)
        .with_exit(transitions::BOARD_CARD_OUT)
        .with_scale(0.96, (0.5, 0.5))
}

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

/// Gap closed while a quiet turn leaves (`-1rem` margins).
pub(in crate::view) const QUIET_TURN_GAP_PX: f32 = 16.0;

/// Context menu, submenu and dropdown menu open: 150 ms CSS `ease` fade, slide 8 px from the
/// trigger side and scale from 0.98 (`zoom-in-[0.98]`); closes at 95% (`zoom-out-95`).
pub(in crate::view) fn context_menu(key: &str, side: Side) -> Enter {
    let (slide, origin) = match side {
        Side::Bottom => ((0.0, -POPOVER_SLIDE_PX), (0.5, 0.0)),
        Side::Top => ((0.0, POPOVER_SLIDE_PX), (0.5, 1.0)),
        Side::Right => ((-POPOVER_SLIDE_PX, 0.0), (0.0, 0.5)),
    };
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

/// Onboarding launch demo cursor: 7 s loop, ease-in-out; clicks +, picks an agent and opens a
/// terminal. Coordinates are relative to the cursor's starting point at `translate(240px, 140px)`,
/// which is where the demo view places the cursor. Reduced motion holds it at `translate(130px,
/// 112px)`.
pub(in crate::view) fn onboarding_demo_cursor() -> Flash {
    let t = transitions::ONBOARDING_CURSOR;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).shifted(0.0, 0.0))
        .with_stop(FlashStop::new(0.10, 1.0).shifted(0.0, 0.0))
        .with_stop(FlashStop::new(0.24, 1.0).shifted(-160.0, -130.0))
        .with_stop(
            FlashStop::new(0.26, 1.0)
                .shifted(-160.0, -130.0)
                .scaled(0.82),
        )
        .with_stop(FlashStop::new(0.28, 1.0).shifted(-160.0, -130.0))
        .with_stop(FlashStop::new(0.36, 1.0).shifted(-90.0, -100.0))
        .with_stop(FlashStop::new(0.40, 1.0).shifted(-90.0, -100.0))
        .with_stop(FlashStop::new(0.52, 1.0).shifted(-110.0, -28.0))
        .with_stop(
            FlashStop::new(0.55, 1.0)
                .shifted(-110.0, -28.0)
                .scaled(0.82),
        )
        .with_stop(FlashStop::new(0.57, 1.0).shifted(-110.0, -28.0))
        .with_stop(FlashStop::new(0.88, 1.0).shifted(-110.0, -28.0))
        .with_stop(FlashStop::new(1.0, 1.0).shifted(0.0, 0.0))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 1.0).shifted(-110.0, -28.0))
}

/// Onboarding launch demo menu: 7 s `steps(1, end)` loop, opacity 0 -> 1 at 27% -> 0 at 56%.
/// Reduced motion holds it visible.
pub(in crate::view) fn onboarding_demo_menu() -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.0))
        .with_stop(FlashStop::new(0.27, 1.0))
        .with_stop(FlashStop::new(0.56, 0.0))
        .with_stop(FlashStop::new(1.0, 0.0))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 1.0))
}

/// Width the new-tab pill takes in the launch demo bar while shown (`max-width: 90px` plus
/// its 4 px gap), so the plus button sits right after the Claude chip while the pill is hidden.
pub(in crate::view) const ONBOARDING_NEW_TAB_SPACE: f32 = 94.0;

/// Onboarding launch demo plus button: 7 s `steps(1, end)` loop, background transparent -> accent
/// at 25% -> transparent at 56% (paint only, so the "+" glyph keeps its muted colour).
pub(in crate::view) fn onboarding_demo_plus(accent: Color) -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).tinted(Color::TRANSPARENT))
        .with_stop(FlashStop::new(0.25, 1.0).tinted(accent))
        .with_stop(FlashStop::new(0.56, 1.0).tinted(Color::TRANSPARENT))
        .with_stop(FlashStop::new(1.0, 1.0).tinted(Color::TRANSPARENT))
        .repeating()
}

/// Horizontal slide of the launch demo plus button: while the new-tab pill is collapsed
/// (`max-width: 0` before 57% and after 94%) the plus sits right after the Claude chip; when the
/// 90 px pill + 4 px gap appear it slides right by [`ONBOARDING_NEW_TAB_SPACE`]. Applies to the
/// wrapper so the background and the "+" glyph move together.
pub(in crate::view) fn onboarding_demo_plus_slide() -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    let hidden = -ONBOARDING_NEW_TAB_SPACE;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).shifted(hidden, 0.0))
        .with_stop(FlashStop::new(0.56, 1.0).shifted(hidden, 0.0))
        .with_stop(FlashStop::new(0.57, 1.0).shifted(0.0, 0.0))
        .with_stop(FlashStop::new(0.935, 1.0).shifted(0.0, 0.0))
        .with_stop(FlashStop::new(0.94, 1.0).shifted(hidden, 0.0))
        .with_stop(FlashStop::new(1.0, 1.0).shifted(hidden, 0.0))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 1.0).shifted(hidden, 0.0))
}

/// Onboarding launch demo picked row: 7 s `steps(1, end)` loop, background transparent -> accent
/// at 50% -> transparent at 56%. Reduced motion holds the accent.
pub(in crate::view) fn onboarding_demo_picked_row(accent: Color) -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0).tinted(Color::TRANSPARENT))
        .with_stop(FlashStop::new(0.50, 1.0).tinted(accent))
        .with_stop(FlashStop::new(0.56, 1.0).tinted(Color::TRANSPARENT))
        .with_stop(FlashStop::new(1.0, 1.0).tinted(Color::TRANSPARENT))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 1.0).tinted(accent))
}

/// Onboarding launch demo modifier hint: 7 s `steps(1, end)` loop, opacity 0 -> 1 at 33% -> 0 at
/// 44%.
pub(in crate::view) fn onboarding_demo_alt() -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.0))
        .with_stop(FlashStop::new(0.33, 1.0))
        .with_stop(FlashStop::new(0.44, 0.0))
        .with_stop(FlashStop::new(1.0, 0.0))
        .repeating()
}

/// Onboarding launch demo messages: visible while neither the menu (27%..56%) nor the terminal
/// overlay (57%..94%) covers them; stepped on the same 7 s clock so their text never shows
/// through the opaque overlays. Reduced motion keeps them under the static menu.
pub(in crate::view) fn onboarding_demo_messages() -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 1.0))
        .with_stop(FlashStop::new(0.27, 0.0))
        .with_stop(FlashStop::new(0.94, 0.0))
        .with_stop(FlashStop::new(0.941, 1.0))
        .with_stop(FlashStop::new(1.0, 1.0))
        .repeating()
        .with_reduced_stop(FlashStop::new(0.0, 0.0))
}

/// Onboarding launch demo new-tab pill: 7 s `steps(1, end)` loop, visible at 57% and hidden at
/// 94% (the reference steps the max-width keyframes discretely).
pub(in crate::view) fn onboarding_demo_new_tab() -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.0))
        .with_stop(FlashStop::new(0.57, 1.0))
        .with_stop(FlashStop::new(0.94, 0.0))
        .with_stop(FlashStop::new(1.0, 0.0))
        .repeating()
}

/// Onboarding launch demo terminal surface: 7 s `steps(1, end)` loop, visible 57%..94%.
pub(in crate::view) fn onboarding_demo_terminal() -> Flash {
    let t = transitions::ONBOARDING_DEMO;
    Flash::new(t.duration, t.easing)
        .with_stop(FlashStop::new(0.0, 0.0))
        .with_stop(FlashStop::new(0.57, 1.0))
        .with_stop(FlashStop::new(0.94, 0.0))
        .with_stop(FlashStop::new(1.0, 0.0))
        .repeating()
}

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
