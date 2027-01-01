//! About dialog opened from Help > About Lumen and the palette command.

use crate::state::{SettingsPane, UpdateStatus};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_LARGE, FS_SMALL, FS_TITLE, LINE_H_SMALL, LINE_H_TITLE, SCRIM_ALPHA,
    SPACE_3XL, SPACE_MD, fg_body, fg_text, muted,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, modal_overlay, scrim, spacer,
};
use lumen_i18n::Arg;

const PANEL_PAD: f32 = SPACE_3XL;
const PANEL_W: f32 = 488.0;
const PANEL_H: f32 = 300.0;

/// The outcome of an update check; nothing before one was asked for, as the button says it.
fn update_status(state: &State) -> Option<String> {
    Some(match state.update_status() {
        UpdateStatus::Idle => return None,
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
    })
}

/// The release feed as a person reads it: a GitHub API address becomes the repository.
fn feed_label(url: &str) -> String {
    let short = url.trim_start_matches("https://");
    short.strip_prefix("api.github.com/repos/").map_or_else(
        || short.to_owned(),
        |path| {
            let repo: Vec<&str> = path.split('/').take(2).collect();
            format!("github.com/{}", repo.join("/"))
        },
    )
}

/// A labelled fact; a long value takes a second line instead of being cut off.
fn info_row(label: &str, value: &str, width: f32) -> El {
    let value_w = (width - 106.0).max(80.0);
    let mut lines = wrap_to_width(value, FS_SMALL, value_w, false);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(fit_text(&rest, FS_SMALL, value_w, false));
    }
    let mut column = col().size(Size::Fixed(value_w), Size::Fixed(16.0 * lines.len() as f32));
    for text in &lines {
        column = column.child(
            El::text(text.clone(), FS_SMALL, fg_body())
                .size(Size::Fixed(value_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    row()
        .size(
            Size::Grow(1.0),
            Size::Fixed(SPACE_MD + LINE_H_SMALL * lines.len().max(1) as f32),
        )
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(label.to_owned(), FS_SMALL, muted())
                .size(Size::Fixed(96.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(column)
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
    let channel = feed_label(&state.feed_url());
    let status = update_status(state);
    let title = tr("about.title");
    let panel = dialog_surface("about.dialog")
        .role("dialog")
        .label(title.clone())
        .padding(Edges::all(PANEL_PAD))
        .gap(SPACE_MD)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &title,
                    FS_TITLE,
                    fg_text(),
                    LINE_H_TITLE,
                )),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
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
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        )
        .child(spacer())
        .child(info_row(
            &tr("about.platform"),
            &platform_name(std::env::consts::OS, std::env::consts::ARCH),
            inner_w,
        ))
        .child(info_row(&tr("about.release_feed"), &channel, inner_w))
        .children(status.map(|status| info_row(&tr("about.status"), &status, inner_w)))
        .child(spacer())
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_LARGE))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(crate::view::widgets::controls::dialog_button(
                    state,
                    "about.check",
                    &tr("about.check_updates"),
                    crate::view::widgets::controls::ButtonVariant::Outline,
                    false,
                    |s| s.check_for_updates(),
                ))
                .child(crate::view::widgets::controls::dialog_button(
                    state,
                    "about.settings",
                    &tr("about.about_settings"),
                    crate::view::widgets::controls::ButtonVariant::Outline,
                    false,
                    |s| {
                        s.close_about_dialog();
                        s.show_settings_pane(SettingsPane::About);
                    },
                ))
                .child(spacer())
                .child(crate::view::widgets::controls::dialog_button(
                    state,
                    "about.close",
                    &tr("about.close"),
                    crate::view::widgets::controls::ButtonVariant::Primary,
                    false,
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

/// The platform as its maker names it, not the Rust target triple's words.
pub(in crate::view) fn platform_name(os: &str, arch: &str) -> String {
    let system = os_name(os);
    let chip = cpu_name(os, arch);
    format!("{system} · {chip}") // i18n-ignore
}

/// `macos` → `macOS`.
pub(in crate::view) fn os_name(os: &str) -> &str {
    match os {
        "macos" => "macOS",     // i18n-ignore: product name
        "windows" => "Windows", // i18n-ignore: product name
        "linux" => "Linux",     // i18n-ignore: product name
        other => other,
    }
}

/// `aarch64` on a Mac is Apple silicon; elsewhere it is ARM64.
pub(in crate::view) fn cpu_name(os: &str, arch: &str) -> String {
    match (os, arch) {
        ("macos", "aarch64") => tr("ui_polish.chip_apple_silicon"),
        ("macos", "x86_64") => "Intel".to_owned(), // i18n-ignore: product name
        (_, "aarch64") => "ARM64".to_owned(),      // i18n-ignore: architecture name
        (_, "x86_64") => "x64".to_owned(),         // i18n-ignore: architecture name
        _ => arch.to_owned(),
    }
}

#[cfg(test)]
mod platform_name_tests {
    #[test]
    fn about_names_the_platform_in_words() {
        assert_eq!(
            super::platform_name("macos", "aarch64"),
            "macOS · Apple silicon"
        );
        assert_eq!(super::platform_name("windows", "x86_64"), "Windows · x64");
        assert_eq!(super::platform_name("linux", "aarch64"), "Linux · ARM64");
    }
}
