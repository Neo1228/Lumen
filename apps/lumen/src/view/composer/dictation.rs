//! Dictation in the control row: the microphone button and the recording strip.

use super::CONTROL_ROW_H_PX;
use crate::icons::{self, AppIcon};
use crate::state::DictationPhase;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::composer_chrome;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_SMALL, RADIUS_MD, edges, fg_text, inline_code, muted, red, wash};
use crate::view::theme::{ICON_SM, RADIUS_XS};
use crate::view::theme::{RADIUS_LG};
use crate::view::widgets::{ghost_hover_fill, is_hovered, spacer};
use lumen_framework::AccessInfo;
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT};

/// The microphone button at rest, with the chord that does the same.
pub(in crate::view) fn idle_label(state: &State) -> String {
    crate::view::overlays::with_shortcut(state, tr("chat.composer.dictate"), "chat.dictation")
}

/// Microphone button: starts dictation when idle, finishes recording while recording and cancels
/// while transcribing.
pub(super) fn mic_button(state: &State) -> El {
    let phase = state.dictation_phase();
    let active = phase != DictationPhase::Idle;
    let key = "ctrl.mic";
    let hovered = is_hovered(state, key);
    let tint = red();
    let fill = if active {
        wash(tint, if hovered { 48 } else { 32 })
    } else if hovered {
        ghost_hover_fill()
    } else {
        Color::TRANSPARENT
    };
    let color = match phase {
        DictationPhase::Idle => {
            if hovered {
                fg_text()
            } else {
                muted()
            }
        }
        DictationPhase::Recording => tint,
        DictationPhase::Transcribing => muted(),
    };
    let label = match phase {
        DictationPhase::Idle => idle_label(state),
        DictationPhase::Recording => tr("chat.composer.dictation_stop"),
        DictationPhase::Transcribing => tr("chat.composer.dictation_cancel"),
    };
    let glyph = if phase == DictationPhase::Recording {
        icons::svg(AppIcon::Stop)
    } else {
        composer_chrome::MIC
    };
    let icon = El::icon(glyph, composer_chrome::TOOL_ICON_PX, color);
    row()
        .key(key)
        .focusable(true)
        .size(
            Size::Fixed(composer_chrome::TOOL_PX),
            Size::Fixed(composer_chrome::TOOL_PX),
        )
        .fill(fill)
        .border(if active { tint } else { Color::TRANSPARENT }, 1.0)
        .radius(RADIUS_MD)
        .center()
        .on_press(|s: &mut State| s.toggle_composer_dictation())
        .role("button")
        .label(label)
        .child(icon)
}

/// Recording and transcription status strip inside the composer control row: red dot, elapsed
/// clock, live input meter while recording, and a cancel button.
pub(super) fn dictation_indicator(state: &State, bar_w: f32) -> El {
    let phase = state.dictation_phase();
    let recording = phase == DictationPhase::Recording;
    let seconds = state.dictation_elapsed_secs();
    let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
    let status = if recording {
        tr_args("chat.composer.dictating", &[("time", Arg::Str(&clock))])
    } else {
        tr_args("chat.composer.transcribing", &[("time", Arg::Str(&clock))])
    };
    let text_w = (bar_w - 120.0).clamp(40.0, 220.0);
    let partial = state
        .dictation_partial()
        .map(partial_tail)
        .filter(|text| !text.is_empty());
    let caption = partial.clone().unwrap_or_else(|| status.clone());
    let aria = match &partial {
        Some(text) => format!("{status} · {text}"), // i18n-ignore
        None => status.clone(),
    };
    let shown = fit_text(&caption, FS_SMALL, text_w, false);
    let dot = row()
        .size(Size::Fixed(8.0), Size::Fixed(8.0))
        .fill(red())
        .radius(RADIUS_XS);
    let mut bar = row()
        .key("ctrl.dictation")
        .role("status")
        .label(aria)
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_ROW_H_PX))
        .gap(SPACE_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_XS, 0.0))
        .align(Align::Center)
        .fill(inline_code())
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .child(dot)
        .child(El::text(shown.clone(), FS_SMALL, fg_text()).size(
            Size::Fixed(text_width_px(&shown, FS_SMALL, false).min(text_w) + 2.0),
            Size::Fixed(LINE_H_SMALL),
        ));
    if recording {
        let level = state.dictation_level().clamp(0.0, 1.0);
        let meter_w = 54.0;
        let fill_w = (meter_w * level).round().max(2.0);
        let meter = row()
            .key("ctrl.dictation.meter")
            .role("progressbar")
            .label(status)
            .access(AccessInfo::default().with_numeric(f64::from(level), 0.0, 1.0, 0.01))
            .size(Size::Fixed(meter_w), Size::Fixed(6.0))
            .fill(t().border)
            .radius(RADIUS_XS)
            .align(Align::Start)
            .child(
                row()
                    .size(Size::Fixed(fill_w), Size::Fixed(6.0))
                    .fill(red())
                    .radius(RADIUS_XS),
            );
        bar = bar.child(meter);
    }
    let cancel_hover = is_hovered(state, "ctrl.dictation.cancel");
    let cancel = row()
        .key("ctrl.dictation.cancel")
        .focusable(true)
        .role("button")
        .label(tr("chat.composer.dictation_cancel"))
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .radius(RADIUS_LG)
        .center()
        .fill(if cancel_hover {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .on_press(|s: &mut State| s.cancel_dictation())
        .child(El::icon(icons::svg(AppIcon::Close), ICON_SM, muted()));
    bar.child(spacer()).child(cancel)
}

/// The newest words of a live partial transcript: one line, at most 64 characters.
fn partial_tail(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= 64 {
        return flat;
    }
    let tail: String = flat
        .chars()
        .rev()
        .take(64)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    match tail.split_once(' ') {
        Some((_, rest)) if !rest.is_empty() => format!("…{rest}"), // i18n-ignore
        _ => format!("…{tail}"),                                   // i18n-ignore
    }
}
