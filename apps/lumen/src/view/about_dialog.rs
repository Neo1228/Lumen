//! About dialog opened from Help > About Lumen and the palette command.

use crate::state::i18n::Arg;
use crate::state::{SettingsPane, UpdateStatus};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_CAPTION, FS_SMALL, RADIUS_MD, SCRIM_ALPHA, fg_body, fg_text, muted, over,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, modal_overlay, scrim, spacer,
};

const PANEL_PAD: f32 = 24.0;
const PANEL_W: f32 = 440.0;
const PANEL_H: f32 = 278.0;

fn update_status(state: &State) -> String {
    match state.update_status() {
        UpdateStatus::Idle => tr("about.idle_hint"),
        UpdateStatus::NoChannel => tr("about.no_channel"),
        UpdateStatus::Checking => tr("about.checking"),
        UpdateStatus::UpToDate { latest, .. } => {
            tr_args("about.up_to_date", &[("latest", Arg::Str(latest))])
        }
        UpdateStatus::Available { latest, url, .. } => {
            if url.is_empty() {
                tr_args("about.update_available", &[("latest", Arg::Str(latest))])
            } else {
                tr_args(
                    "about.update_available_url",
                    &[("latest", Arg::Str(latest)), ("url", Arg::Str(url))],
                )
            }
        }
        UpdateStatus::Failed(message) => message.clone(),
    }
}

fn info_row(label: &str, value: &str, width: f32) -> El {
    let value_w = (width - 106.0).max(80.0);
    row()
        .size(Size::Grow(1.0), Size::Fixed(22.0))
        .gap(10.0)
        .align(Align::Center)
        .child(
            El::text(label.to_owned(), FS_CAPTION, muted())
                .size(Size::Fixed(96.0), Size::Fixed(16.0)),
        )
        .child(
            El::text(
                fit_text(value, FS_SMALL, value_w, false),
                FS_SMALL,
                fg_body(),
            )
            .size(Size::Fixed(value_w), Size::Fixed(16.0)),
        )
}

fn dialog_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let label_w = text_width_px(label, FS_SMALL, true) + 1.0;
    let width = ((label_w + 24.0).max(48.0) / 4.0).ceil() * 4.0;
    let hovered = state.input().hovered == Some(key);
    let (fill, color) = if primary {
        (
            if hovered {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            },
            t().primary_foreground,
        )
    } else if hovered {
        (fg_u8(ALPHA_HOVER), fg_text())
    } else {
        (Color::TRANSPARENT, muted())
    };
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(32.0))
        .radius(RADIUS_MD)
        .fill(fill)
        .center()
        .on_press(press)
        .child(
            El::text(label.to_owned(), FS_SMALL, color)
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
}

/// The About dialog overlay, when open.
pub(in crate::view) fn about_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.about_dialog_open() {
        return None;
    }
    let panel_w = PANEL_W.min((width - 32.0).max(300.0));
    let panel_h = PANEL_H.min((height - 48.0).max(240.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let url = state.releases_url();
    let channel = if url.is_empty() {
        tr("about.no_channel")
    } else {
        url
    };
    let status = update_status(state);
    let title = tr("about.title");
    let panel = dialog_surface("about.dialog")
        .role("dialog")
        .label(title.clone())
        .padding(Edges::all(PANEL_PAD))
        .gap(6.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .align(Align::Center)
                .child(fixed_label_semibold(&title, 18.0, fg_text(), 26.0)),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(18.0))
                .align(Align::Center)
                .child(fixed_label(
                    &tr_args(
                        "about.version_line",
                        &[
                            ("version", Arg::Str(&tr("about.version"))),
                            ("app_version", Arg::Str(env!("CARGO_PKG_VERSION"))),
                            ("build", Arg::Str(build)),
                        ],
                    ),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
        )
        .child(spacer())
        .child(info_row(
            &tr("about.platform"),
            &format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
            inner_w,
        ))
        .child(info_row(&tr("about.update_channel"), &channel, inner_w))
        .child(info_row(&tr("about.release_feed"), &status, inner_w))
        .child(spacer())
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .gap(8.0)
                .align(Align::Center)
                .child(dialog_button(
                    state,
                    "about.check",
                    &tr("about.check_updates"),
                    false,
                    |s| s.check_for_updates(),
                ))
                .child(dialog_button(
                    state,
                    "about.settings",
                    &tr("about.about_settings"),
                    false,
                    |s| {
                        s.close_about_dialog();
                        s.show_settings_pane(SettingsPane::About);
                    },
                ))
                .child(spacer())
                .child(dialog_button(
                    state,
                    "about.close",
                    &tr("about.close"),
                    true,
                    |s| s.close_about_dialog(),
                )),
        );
    let scrim_el = scrim(
        "about.scrim",
        &tr("about.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.close_about_dialog(),
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}
