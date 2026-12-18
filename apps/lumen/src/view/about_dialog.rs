//! About dialog opened from Help > About Lumen and the palette command.

use crate::state::{Language, NO_CHANNEL, SettingsPane, UpdateStatus};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width};
use crate::view::theme::{
    ALPHA_HOVER, FS_CAPTION, FS_SMALL, RADIUS_MD, SCRIM_ALPHA, fg_body, fg_text, muted, over,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_semibold, modal_overlay, scrim, spacer,
};

const PANEL_PAD: f32 = 24.0;
const PANEL_W: f32 = 440.0;
const PANEL_H: f32 = 278.0;

fn pick(lang: Language, en: &'static str, ko: &'static str) -> &'static str {
    match lang {
        Language::En => en,
        Language::Ko => ko,
    }
}

fn update_status(state: &State, lang: Language) -> String {
    match state.update_status() {
        UpdateStatus::Idle => pick(
            lang,
            "Check the configured release feed for a newer version.",
            "설정된 릴리스 피드에서 새 버전을 확인합니다.",
        )
        .to_owned(),
        UpdateStatus::NoChannel => {
            pick(lang, NO_CHANNEL, "업데이트 채널이 설정되지 않았습니다").to_owned()
        }
        UpdateStatus::Checking => {
            pick(lang, "Checking for updates…", "업데이트 확인 중…").to_owned()
        }
        UpdateStatus::UpToDate { latest, .. } => match lang {
            Language::En => format!("Up to date · newest release {latest}"),
            Language::Ko => format!("최신 버전입니다 · 최신 릴리스 {latest}"),
        },
        UpdateStatus::Available { latest, url, .. } => {
            if url.is_empty() {
                match lang {
                    Language::En => format!("Update available: {latest}"),
                    Language::Ko => format!("업데이트 있음: {latest}"),
                }
            } else {
                match lang {
                    Language::En => format!("Update available: {latest} · {url}"),
                    Language::Ko => format!("업데이트 있음: {latest} · {url}"),
                }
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
    let label_w = text_width(label, FS_SMALL, true) + 1.0;
    let width = (label_w + 24.0).max(48.0);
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
        .size(Size::Fixed(width), Size::Fixed(30.0))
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
    let lang = state.settings_ui().prefs().lang.resolve();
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
        pick(lang, NO_CHANNEL, "업데이트 채널이 설정되지 않았습니다").to_owned()
    } else {
        url
    };
    let status = update_status(state, lang);
    let title = pick(lang, "About Lumen", "Lumen 정보");
    let panel = dialog_surface("about.dialog")
        .role("dialog")
        .label(title.to_owned())
        .padding(Edges::all(PANEL_PAD))
        .gap(6.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .align(Align::Center)
                .child(fixed_label_semibold(title, 18.0, fg_text(), 26.0)),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(18.0))
                .align(Align::Center)
                .child(fixed_label(
                    &format!(
                        "{} {} · {}",
                        pick(lang, "Version", "버전"),
                        env!("CARGO_PKG_VERSION"),
                        build
                    ),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
        )
        .child(spacer())
        .child(info_row(
            pick(lang, "Platform", "플랫폼"),
            &format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
            inner_w,
        ))
        .child(info_row(
            pick(lang, "Update channel", "업데이트 채널"),
            &channel,
            inner_w,
        ))
        .child(info_row(
            pick(lang, "Release feed", "릴리스 피드"),
            &status,
            inner_w,
        ))
        .child(spacer())
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(30.0))
                .gap(8.0)
                .align(Align::Center)
                .child(dialog_button(
                    state,
                    "about.check",
                    pick(lang, "Check for updates", "업데이트 확인"),
                    false,
                    |s| s.check_for_updates(),
                ))
                .child(dialog_button(
                    state,
                    "about.settings",
                    pick(lang, "About settings", "정보 설정"),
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
                    pick(lang, "Close", "닫기"),
                    true,
                    |s| s.close_about_dialog(),
                )),
        );
    let scrim_el = scrim(
        "about.scrim",
        pick(lang, "Close dialog", "대화상자 닫기"),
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
