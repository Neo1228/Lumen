//! Audio and video viewer: a card with the container metadata and a play button that hands the
//! file to the OS default player.

use crate::view::theme::{
    ALPHA_GHOST, CONTROL_COMPACT, FS_SMALL, LINE_H_SMALL, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_XS,
    accent, divider, fg_text, muted, reading_line, sidebar_surface,
};
use lumen_editor::media_info::{MediaInfo, MediaKind};

use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_bytes};
use crate::view::widgets::small_button;
use lumen_i18n::Arg;

fn clock(ms: u64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// One `label  value` row of the card.
fn fact(label: String, value: String, width: f32, key: String) -> El {
    row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(label, FS_SMALL, muted()).size(Size::Fixed(84.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::text(
                fit_text(&value, FS_SMALL, (width - 84.0 - 8.0).max(40.0), false),
                FS_SMALL,
                fg_text(),
            )
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
}

fn facts(info: &MediaInfo, size: u64, inner_w: f32) -> Vec<El> {
    let mut rows = vec![fact(
        tr("inspector.media.format"),
        info.format.clone(),
        inner_w,
        "viewer.media.format".into(),
    )];
    if let Some(ms) = info.duration_ms {
        rows.push(fact(
            tr("inspector.media.duration"),
            clock(ms),
            inner_w,
            "viewer.media.duration".into(),
        ));
    }
    if let (Some(w), Some(h)) = (info.width, info.height) {
        rows.push(fact(
            tr("inspector.media.resolution"),
            format!("{w} × {h}"),
            inner_w,
            "viewer.media.resolution".into(),
        ));
    }
    if let Some(rate) = info.rate_hz {
        let channels = info
            .channels
            .map_or_else(String::new, |c| format!(" · {c} ch"));
        rows.push(fact(
            tr("inspector.media.audio"),
            format!("{rate} Hz{channels}"),
            inner_w,
            "viewer.media.audio".into(),
        ));
    }
    if let Some(title) = &info.title {
        rows.push(fact(
            tr("inspector.media.title"),
            title.clone(),
            inner_w,
            "viewer.media.title".into(),
        ));
    }
    if let Some(artist) = &info.artist {
        rows.push(fact(
            tr("inspector.media.artist"),
            artist.clone(),
            inner_w,
            "viewer.media.artist".into(),
        ));
    }
    rows.push(fact(
        tr("inspector.media.size"),
        format_bytes(size),
        inner_w,
        "viewer.media.size".into(),
    ));
    rows
}

/// The one footer line of a file shown as media, in the words of its type; `None` for a text or
/// hex view. A PDF says it in the bar under its pages, so its line here is empty.
pub(super) fn media_note(state: &State) -> Option<String> {
    let size = format_bytes(state.inspector().viewer?.size);
    if state.viewer_pdf_active() {
        return Some(String::new());
    }
    let kind = match state.viewer_media().map(|media| media.kind) {
        Some(MediaKind::Audio) => tr("inspector.media.audio_file"),
        Some(MediaKind::Video) => tr("inspector.media.video_file"),
        None => state.viewer_image_note()?,
    };
    Some(format!("{kind} · {size}"))
}

/// The media viewer body.
pub(in crate::view) fn viewer_media_body(state: &State, width: f32, body_h: f32) -> El {
    let Some(media) = state.viewer_media() else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    let card_w = (width - 32.0).clamp(180.0, 380.0);
    let inner_w = card_w - 28.0;
    let kind = match media.kind {
        MediaKind::Audio => tr("inspector.media.audio_file"),
        MediaKind::Video => tr("inspector.media.video_file"),
    };
    let mut card = col()
        .key("viewer.media.card")
        .role("group")
        .label(tr_args(
            "inspector.media.card_label",
            &[("name", Arg::Str(&media.name))],
        ))
        .fill(sidebar_surface())
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_LG, SPACE_LG))
        .gap(SPACE_XS)
        .child(
            El::text(
                fit_text(&media.name, FS_SMALL, inner_w, false),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::text(kind, FS_SMALL, accent())
                .key("viewer.media.kind")
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    let mut rows = 0.0_f32;
    // What wrapped lines are taller than a fact.
    let mut extra = 0.0_f32;
    match &media.info {
        None => {
            card = card.child(
                El::text(tr("inspector.media.reading"), FS_SMALL, muted())
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            );
            rows = 1.0;
        }
        Some(None) => {
            card = card.child(fact(
                tr("inspector.media.size"),
                format_bytes(media.size),
                inner_w,
                "viewer.media.size".into(),
            ));
            let lines = crate::view::text::wrap_to_width(
                &tr("inspector.media.unreadable"),
                FS_SMALL,
                inner_w,
                false,
            );
            rows = 1.0 + lines.len() as f32;
            let line_h = reading_line(FS_SMALL, lines.len());
            extra = lines.len() as f32 * (line_h - LINE_H_SMALL);
            for line in lines {
                card = card.child(
                    El::text(line, FS_SMALL, muted()).size(Size::Grow(1.0), Size::Fixed(line_h)),
                );
            }
        }
        Some(Some(info)) => {
            for fact_row in facts(info, media.size, inner_w) {
                card = card.child(fact_row);
                rows += 1.0;
            }
        }
    }
    let card_h = 2.0 * SPACE_LG
        + 2.0 * (LINE_H_SMALL + SPACE_XS)
        + rows * (LINE_H_SMALL + SPACE_XS)
        + extra
        + CONTROL_COMPACT;
    let playing = state.media_player_active() && !state.media_player_paused();
    let (play_label, play_aria) = if playing {
        (
            tr("editor_files.media.pause"),
            tr("editor_files.media.pause_label"),
        )
    } else {
        (tr("inspector.media.play"), tr("inspector.media.play_label"))
    };
    let button_w = ((inner_w - 8.0) / 2.0).clamp(60.0, 96.0);
    let mut controls = row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_MD);
    controls = controls.child(
        small_button(state, &play_label, "viewer.media.play", button_w)
            .border(fg_u8(ALPHA_GHOST), 1.0)
            .label(play_aria)
            .on_press(|s: &mut State| {
                s.media_play();
            }),
    );
    if state.media_player_active() {
        controls = controls.child(
            small_button(
                state,
                &tr("editor_files.media.stop"),
                "viewer.media.stop",
                button_w,
            )
            .border(fg_u8(ALPHA_GHOST), 1.0)
            .label(tr("editor_files.media.stop_label"))
            .on_press(|s: &mut State| {
                s.media_stop();
            }),
        );
    }
    card = card.child(controls);
    row()
        .key("viewer.media")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .center()
        .child(card.size(Size::Fixed(card_w), Size::Fixed(card_h.min(body_h - 8.0))))
}
