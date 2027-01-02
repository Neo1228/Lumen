//! The two turning marks: the generic loading spinner and the agent "working" ring.
//!
//! Both turn on the runtime's shared spinner clock ([`El::spin`]): twelve steps a second, every
//! spinner at the same angle, the host waking twelve times a second and no more. Under reduced
//! motion nothing turns: the working ring becomes a whole ring, the loader an hourglass.

use crate::icons::{self, AppIcon};
use crate::view::prelude::*;
use crate::view::shell::agent_glyphs::{SPINNER_RING, SPINNER_RING_FULL};

/// A still hourglass: the loader under reduced motion.
const HOURGLASS: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
    r#"<path d="M5 22h14"/><path d="M5 2h14"/><path d="M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22"/><path d="M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2"/>"#,
    "</svg>" // i18n-ignore
);

/// A disclosure chevron: points right when closed and turns 90 degrees clockwise (down) over
/// 200 ms when `expanded`. Keyed `key`, which the runtime needs to ease the turn.
pub(in crate::view) fn disclosure_chevron(
    key: impl Into<String>,
    expanded: bool,
    size: f32,
    color: Color,
) -> El {
    El::icon(icons::svg(AppIcon::ChevronRight), size, color)
        .key(key.into())
        .rotate_eased(if expanded {
            std::f32::consts::FRAC_PI_2
        } else {
            0.0
        })
}

/// The fill of a determinate progress bar of full width `track_w`, `filled` px of it showing. The
/// bar is full width, slid left behind its clipped track, so a new value glides into place on a
/// spring (about 300 ms) instead of jumping. Key it (`key`) and clip the track with
/// `clip_rounded`.
pub(in crate::view) fn progress_fill(
    key: &str,
    track_w: f32,
    filled: f32,
    height: f32,
    color: Color,
) -> El {
    row()
        .key(key)
        .size(Size::Fixed(track_w), Size::Fixed(height))
        .radius(height / 2.0)
        .fill(color)
        .absolute(filled.clamp(0.0, track_w) - track_w, 0.0)
        .motion(lumen_framework::motion::PROGRESS)
}

/// The loading mark: a three-quarter ring that turns (an hourglass when motion is reduced).
pub(in crate::view) fn loading_spinner(size: f32, color: Color) -> El {
    if crate::theme_tokens::motion::reduced() {
        El::icon(HOURGLASS, size, color)
    } else {
        El::icon(icons::svg(AppIcon::Loader), size, color).spin()
    }
}

/// The agent working mark: a faint ring with a bright arc that turns (a whole ring when motion is
/// reduced).
pub(in crate::view) fn working_spinner(size: f32, color: Color) -> El {
    if crate::theme_tokens::motion::reduced() {
        El::icon(SPINNER_RING_FULL, size, color)
    } else {
        El::icon(SPINNER_RING, size, color).spin()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::theme::FS_SMALL;

    #[test]
    fn a_chevron_points_right_closed_and_down_open() {
        let closed = disclosure_chevron("c", false, FS_SMALL, Color::rgb(1, 2, 3));
        let open = disclosure_chevron("c", true, FS_SMALL, Color::rgb(1, 2, 3));
        assert_eq!(closed.style.rotation, 0.0);
        assert!((open.style.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!(open.style.ease_rotation && closed.style.ease_rotation);
        assert_eq!(open.key.as_deref(), Some("c"));
    }

    #[test]
    fn a_progress_fill_sits_left_of_its_track_by_what_is_missing() {
        let bar = progress_fill("p", 100.0, 40.0, 6.0, Color::rgb(1, 2, 3));
        assert_eq!(
            bar.style.position,
            lumen_framework::Position::Absolute { x: -60.0, y: 0.0 }
        );
        assert!(bar.style.motion.is_some());
        let full = progress_fill("p", 100.0, 400.0, 6.0, Color::rgb(1, 2, 3));
        assert_eq!(
            full.style.position,
            lumen_framework::Position::Absolute { x: 0.0, y: 0.0 }
        );
    }

    #[test]
    fn the_marks_turn_unless_motion_is_reduced() {
        crate::theme_tokens::motion::set_reduced(false);
        assert_ne!(working_spinner(FS_SMALL, Color::rgb(1, 2, 3)).style.spin, 0);
        assert_ne!(loading_spinner(16.0, Color::rgb(1, 2, 3)).style.spin, 0);
        crate::theme_tokens::motion::set_reduced(true);
        assert_eq!(working_spinner(FS_SMALL, Color::rgb(1, 2, 3)).style.spin, 0);
        assert_eq!(loading_spinner(16.0, Color::rgb(1, 2, 3)).style.spin, 0);
        crate::theme_tokens::motion::set_reduced(false);
    }
}
