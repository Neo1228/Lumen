//! Status bar under the main card: chips on the left, status text on the right.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::metrics::{
    STATUS_BLAME_MAX_W_PX, STATUS_COMPACT_BELOW_PX, STATUS_LEFT_BUDGET_RATIO, STATUS_SIDE_MIN_W_PX,
    STATUS_TEXT_MIN_W_PX,
};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_TINY, LINE_H_SMALL, RADIUS_XS, STATUS_H, cyan, dim, edges, fg_text, muted,
};
use crate::view::widgets::{fixed_label, is_hovered, spacer};

/// Status bar: `h-6 px-3.5 gap-4`; each segment is an `inline-flex rounded
/// px-1 py-0.5` chip with 11px text (`StatusBarUsageArea.tsx:106,129`).
const BAR_PAD: f32 = 14.0;
const CHIP_PAD: f32 = 4.0;
const CHIP_H: f32 = 20.0;
const CHIP_GAP: f32 = 8.0;
const AREA_GAP: f32 = 16.0;
const ICON_W: f32 = 12.0;

/// Integer chip width: leading icon gap, padded 11px text.
fn chip_width(text: &str, icon: bool) -> f32 {
    let icon_w = if icon { ICON_W + CHIP_GAP } else { 0.0 };
    (2.0 * CHIP_PAD + icon_w + text_width_px(text, FS_TINY, false)).ceil()
}

/// A status chip: optional leading icon, then 11px text, inside `CHIP_PAD` on both sides.
fn chip(text: &str, color: Color, icon: Option<(AppIcon, Color)>) -> El {
    let mut chip = row()
        .size(
            Size::Fixed(chip_width(text, icon.is_some())),
            Size::Fixed(CHIP_H),
        )
        .padding(edges(CHIP_PAD, 0.0, CHIP_PAD, 0.0))
        .radius(RADIUS_XS)
        .gap(CHIP_GAP)
        .align(Align::Center);
    if let Some((icon, tint)) = icon {
        chip = chip.child(El::icon(icons::svg(icon), ICON_W, tint));
    }
    chip.child(fixed_label(text, FS_TINY, color, LINE_H_SMALL))
}

/// The right-hand text: agent count while busy, otherwise provider and status.
fn right_text(state: &State, width: f32) -> String {
    let agents = state.active_agents();
    if state.is_active() {
        if agents > 0 {
            tr_args(
                "shell.status.agents_busy",
                &[
                    ("n", Arg::Usize(agents)),
                    ("status", Arg::Str(state.status())),
                ],
            )
        } else {
            state.status().to_owned()
        }
    } else if width < STATUS_COMPACT_BELOW_PX {
        state.status().to_owned()
    } else {
        format!("{} · {}", state.provider_label(), state.status())
    }
}

/// A pressable status segment: the chip with the folder-style hover wash.
fn segment_button(state: &State, key: &str, label: &str, chip_el: El, on: bool) -> El {
    let hovered = is_hovered(state, key);
    chip_el
        .button(key, label.to_owned())
        .fill(if hovered || on {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
}

/// Width one extra segment takes: its chip plus the gap that separates it.
fn segment_width(text: &str, icon: bool) -> f32 {
    chip_width(text, icon) + AREA_GAP
}

pub(in crate::view) fn status_row(state: &State, width: f32) -> El {
    let show_agents = state.is_active() && state.active_agents() > 0;
    let right_raw = right_text(state, width);
    let agent_extra = if show_agents { ICON_W + CHIP_GAP } else { 0.0 };
    // Status bar: blame on the left of the spacer; ports and usage before the text.
    let ports_text = match state.port_count() {
        0 => None,
        n => Some(tr_args("shell.status.ports", &[("n", Arg::Usize(n))])),
    };
    let usage_text = state.usage_label();
    let pet_text = state.pet_segment_label();
    let mut extra_w = 0.0;
    if let Some(text) = &ports_text {
        extra_w += segment_width(text, true);
    }
    if let Some(text) = &usage_text {
        extra_w += segment_width(text, false);
    }
    if let Some(text) = &pet_text {
        extra_w += segment_width(text, true);
    }
    let blame_raw = state.blame_chip();
    // Bar padding, both chips' padding, the folder icon and its gap, the area gap.
    let fixed_w =
        2.0 * BAR_PAD + 4.0 * CHIP_PAD + ICON_W + CHIP_GAP + AREA_GAP + agent_extra + extra_w;
    let text_budget = (width - fixed_w).max(STATUS_TEXT_MIN_W_PX);
    let left_budget = (text_budget * STATUS_LEFT_BUDGET_RATIO).max(STATUS_SIDE_MIN_W_PX);
    let cwd = state.cwd_display();
    let left = fit_text(&cwd, FS_TINY, left_budget, false);
    let left_w = text_width_px(&left, FS_TINY, false) + 1.0;
    // `max-w-64` (256px), and never more than the room the folder and status text leave.
    let blame = blame_raw.as_deref().map(|text| {
        let room = (text_budget
            - left_w
            - STATUS_TEXT_MIN_W_PX
            - AREA_GAP
            - 2.0 * CHIP_PAD
            - ICON_W
            - CHIP_GAP)
            .clamp(0.0, STATUS_BLAME_MAX_W_PX);
        fit_text(text, FS_TINY, room, false)
    });
    let blame_w = blame.as_deref().map_or(0.0, |text| {
        if text.is_empty() {
            0.0
        } else {
            segment_width(text, true) - 0.0
        }
    });
    let right = fit_text(
        &right_raw,
        FS_TINY,
        (text_budget - left_w - blame_w).max(STATUS_SIDE_MIN_W_PX),
        false,
    );
    let hovered = is_hovered(state, "status.files");
    let folder = chip(&left, fg_text(), Some((AppIcon::FolderOpen, muted())));
    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(STATUS_H))
        .fill(t().worktree_sidebar)
        .padding(edges(BAR_PAD, 0.0, BAR_PAD, 0.0))
        .gap(AREA_GAP)
        .align(Align::Center)
        .child(
            folder
                .button(
                    "status.files",
                    tr_args(
                        "shell.status.show_files",
                        &[("cwd", Arg::Str(cwd.as_str()))],
                    ),
                )
                .fill(if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(|s: &mut State| s.show_files()),
        );
    if let Some(text) = blame.filter(|text| !text.is_empty()) {
        bar = bar.child(
            chip(&text, muted(), Some((AppIcon::GitCommit, muted())))
                .button(
                    "status.blame",
                    tr_args(
                        "shell.status.open_commit",
                        &[("commit", Arg::Str(blame_raw.as_deref().unwrap_or("")))],
                    ),
                )
                .on_press(|s: &mut State| s.open_blame_commit()),
        );
    }
    bar = bar.child(spacer());
    if let Some(text) = &ports_text {
        let on = state.nav_overlay() == crate::state::NavOverlay::Ports;
        bar = bar.child(segment_button(
            state,
            "status.ports",
            &tr_args("shell.status.listening_ports", &[("text", Arg::Str(text))]),
            chip(
                text,
                if on { fg_text() } else { muted() },
                Some((AppIcon::Server, muted())),
            ),
            on,
        ));
    }
    if let Some(text) = &usage_text {
        bar = bar.child(
            chip(text, muted(), None)
                .key("status.usage")
                .role("status")
                .label(tr_args("shell.status.usage", &[("text", Arg::Str(text))])),
        );
    }
    if let Some(text) = &pet_text {
        let visible = state.pet_visible();
        bar = bar.child(
            segment_button(
                state,
                "status.pet",
                &if visible {
                    tr("shell.status.hide_pet")
                } else {
                    tr("shell.status.show_pet")
                },
                chip(
                    text,
                    if visible { muted() } else { dim() },
                    Some((AppIcon::Bot, muted())),
                ),
                false,
            )
            .on_press(|s: &mut State| s.toggle_pet_visible()),
        );
    }
    // No status-bar rule: the line above it is the shell card's own bottom border.
    col()
        .size(Size::Fixed(width), Size::Fixed(STATUS_H))
        .fill(t().worktree_sidebar)
        .child(
            bar.child(
                // The status text is a polite live region: "Thinking", "Waiting for approval",
                // errors and saves are announced when they change.
                if show_agents {
                    chip(&right, muted(), Some((AppIcon::CircleDot, cyan())))
                } else {
                    chip(&right, muted(), None)
                }
                .key("status.text")
                .role("status")
                .label(right_raw),
            ),
        )
}
