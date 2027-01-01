//! The desktop pet overlay: a small mascot drawn from plain shapes and existing icons (no
//! images, no gradients). It sits above the status bar at the bottom-right, reacts to agent state
//! (`idle`, `running`, `waiting`, `review`) and jumps while hovered.

use crate::icons::{self, AppIcon};
use crate::state::PetMood;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::theme::{ICON_MD, RADIUS_XS, RADIUS_MD, RADIUS_SM};
use crate::view::theme::{cyan, dim, green, muted, yellow};
use crate::view::widgets::is_hovered;
use lumen_i18n::Arg;
use crate::view::theme::{SPACE_XL};
use crate::view::theme::{CONTROL_COMPACT};

/// Size of the square pet hit area.
const PET_SIZE: f32 = 56.0;
/// Pet overlay inset from the right (64px) and bottom (16px) edges.
const RIGHT_INSET: f32 = 64.0;
const BOTTOM_INSET: f32 = SPACE_XL;

fn mood_color(mood: PetMood) -> Color {
    match mood {
        PetMood::Idle => muted(),
        PetMood::Running => cyan(),
        PetMood::Waiting => yellow(),
        PetMood::Review => green(),
    }
}

fn mood_icon(mood: PetMood) -> Option<AppIcon> {
    match mood {
        PetMood::Idle => None,
        PetMood::Running => Some(AppIcon::Refresh),
        PetMood::Waiting => Some(AppIcon::ShieldQuestion),
        PetMood::Review => Some(AppIcon::Check),
    }
}

/// Solid body tint that reads on both themes without a gradient.
fn body_color() -> Color {
    crate::view::brand::PET_BODY.get()
}

/// `Some(el)` when the pet feature is on and the status-bar dismiss toggle shows it.
pub(in crate::view) fn pet_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.pet_shown() {
        return None;
    }
    let mood = state.pet_mood();
    let frame = state.pet_frame();
    let hovered = is_hovered(state, "pet.overlay");
    let reduced = state.reduce_motion_effective();
    // Running alternates the feet and lifts on odd frames; waiting bobs gently; hover jumps.
    // Reduced motion keeps the pet still.
    let (bob, stride) = if reduced {
        (0.0, 0.0)
    } else {
        match mood {
            PetMood::Running => ((frame % 2) as f32, (frame % 2) as f32),
            PetMood::Waiting => ((frame % 2) as f32 * 1.5, 0.0),
            PetMood::Idle | PetMood::Review => (0.0, 0.0),
        }
    };
    let jump = if hovered { 4.0 } else { 0.0 };
    let lift = bob + jump;
    let accent = mood_color(mood);
    let body = body_color();
    let eye_y = 25.0 + lift;
    let eye_h = if mood == PetMood::Review || hovered {
        2.0
    } else if mood == PetMood::Waiting {
        3.0
    } else {
        4.0
    };
    let eye_w = if mood == PetMood::Waiting { 3.0 } else { 4.0 };
    let mut label = tr_args("shell.pet.aria", &[("mood", Arg::Str(mood.label()))]);
    if state.pet_visible() {
        label.push_str(&tr("shell.pet.hide_suffix"));
    }
    let mut pet = row()
        .key("pet.overlay")
        .role("button")
        .label(label)
        .size(Size::Fixed(PET_SIZE), Size::Fixed(PET_SIZE))
        .absolute(
            (width - PET_SIZE - RIGHT_INSET).max(8.0),
            (height - PET_SIZE - BOTTOM_INSET - state.status_bar_h()).max(8.0),
        )
        .on_press(|s: &mut State| s.toggle_pet_visible());
    // Shadow under the feet.
    pet = pet.child(
        row()
            .size(Size::Fixed(32.0), Size::Fixed(4.0))
            .absolute(12.0, 48.0)
            .radius(RADIUS_XS)
            .fill(crate::view::brand::black(30)),
    );
    // Ears.
    pet = pet
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .absolute(10.0, 12.0 + lift)
                .radius(RADIUS_XS)
                .fill(accent),
        )
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(8.0))
                .absolute(38.0, 12.0 + lift)
                .radius(RADIUS_XS)
                .fill(accent),
        );
    // Body.
    pet = pet.child(
        row()
            .size(Size::Fixed(32.0), Size::Fixed(CONTROL_COMPACT))
            .absolute(12.0, 16.0 + lift)
            .radius(RADIUS_MD)
            .fill(body),
    );
    // Visor.
    pet = pet.child(
        row()
            .size(Size::Fixed(22.0), Size::Fixed(11.0))
            .absolute(17.0, 21.0 + lift)
            .radius(RADIUS_SM)
            .fill(t().surface),
    );
    // Eyes.
    let (left_x, right_x) = if mood == PetMood::Running {
        (21.0 + stride, 32.0 + stride)
    } else if hovered {
        (22.0, 31.0)
    } else {
        (21.0, 31.0)
    };
    pet = pet
        .child(
            row()
                .size(Size::Fixed(eye_w), Size::Fixed(eye_h))
                .absolute(left_x, eye_y)
                .radius(RADIUS_XS)
                .fill(accent),
        )
        .child(
            row()
                .size(Size::Fixed(eye_w), Size::Fixed(eye_h))
                .absolute(right_x, eye_y)
                .radius(RADIUS_XS)
                .fill(accent),
        );
    // Mouth: a small mouth line, wider when happy (review or hover).
    let mouth_w = if mood == PetMood::Review || hovered {
        8.0
    } else {
        6.0
    };
    pet = pet.child(
        row()
            .size(Size::Fixed(mouth_w), Size::Fixed(2.0))
            .absolute(28.0 - mouth_w / 2.0, 35.0 + lift)
            .radius(RADIUS_XS)
            .fill(accent),
    );
    // Feet: running lifts one foot at a time.
    let left_foot = 2.0 * stride;
    let right_foot = 2.0 * (1.0 - stride);
    pet = pet
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(4.0))
                .absolute(15.0, 40.0 + lift - left_foot)
                .radius(RADIUS_XS)
                .fill(body),
        )
        .child(
            row()
                .size(Size::Fixed(8.0), Size::Fixed(4.0))
                .absolute(33.0, 40.0 + lift - right_foot)
                .radius(RADIUS_XS)
                .fill(body),
        );
    // State glyph above the right ear.
    if let Some(icon) = mood_icon(mood) {
        let icon_color = match mood {
            PetMood::Idle => dim(),
            _ => accent,
        };
        pet = pet.child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(14.0))
                .absolute(40.0, 0.0 + lift * 0.5)
                .center()
                .child(El::icon(icons::svg(icon), ICON_MD, icon_color)),
        );
    }
    Some(pet)
}
