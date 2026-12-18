//! About pane: version, build facts, update channel and the off-thread update check.

use crate::state::{Language, NO_CHANNEL, UpdateStatus};
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
};

fn pick(lang: Language, en: &'static str, ko: &'static str) -> &'static str {
    match lang {
        Language::En => en,
        Language::Ko => ko,
    }
}

fn status_text(lang: Language, status: &UpdateStatus, has_url: bool) -> String {
    match status {
        UpdateStatus::Idle => {
            if has_url {
                pick(
                    lang,
                    "Check the configured release feed for a newer version.",
                    "설정된 릴리스 피드에서 새 버전을 확인합니다.",
                )
                .to_owned()
            } else {
                pick(lang, NO_CHANNEL, "업데이트 채널이 설정되지 않았습니다").to_owned()
            }
        }
        UpdateStatus::NoChannel => {
            pick(lang, NO_CHANNEL, "업데이트 채널이 설정되지 않았습니다").to_owned()
        }
        UpdateStatus::Checking => {
            pick(lang, "Checking for updates…", "업데이트 확인 중…").to_owned()
        }
        UpdateStatus::UpToDate { latest, .. } => match lang {
            Language::En => format!("Lumen is up to date · newest release {latest}"),
            Language::Ko => format!("최신 버전입니다 · 최신 릴리스 {latest}"),
        },
        UpdateStatus::Available { latest, url, .. } => {
            if url.is_empty() {
                match lang {
                    Language::En => format!("Update available: Lumen {latest}"),
                    Language::Ko => format!("업데이트 있음: Lumen {latest}"),
                }
            } else {
                match lang {
                    Language::En => format!("Update available: Lumen {latest} · {url}"),
                    Language::Ko => format!("업데이트 있음: Lumen {latest} · {url}"),
                }
            }
        }
        UpdateStatus::Failed(message) => message.clone(),
    }
}

pub(in crate::view) fn about_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let lang = state.lang();
    let url = state.releases_url();
    let has_url = !url.is_empty();
    let channel = if has_url {
        url.clone()
    } else {
        pick(lang, NO_CHANNEL, "업데이트 채널이 설정되지 않았습니다").to_owned()
    };
    let status = status_text(lang, state.update_status(), has_url);
    let hint = pick(
        lang,
        "Set LUMEN_RELEASES_URL or updates.json in the data directory.",
        "데이터 폴더의 updates.json 또는 LUMEN_RELEASES_URL 환경 변수로 릴리스 URL을 설정합니다.",
    );
    let check_label = pick(lang, "Check now", "지금 확인");
    let checking = matches!(state.update_status(), UpdateStatus::Checking);
    vec![
        settings_group_marker("Lumen"),
        anchored(
            state,
            kp,
            "version",
            settings_info_row("Version", env!("CARGO_PKG_VERSION").to_owned()),
        ),
        settings_info_row(
            "Platform",
            format!(
                "{} · {} · {build} build",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        ),
        settings_group_marker(pick(lang, "Updates", "업데이트")),
        anchored(
            state,
            kp,
            "update-channel",
            settings_info_row(pick(lang, "Update channel", "업데이트 채널"), channel),
        ),
        anchored(
            state,
            kp,
            "update-check",
            settings_action_row(
                cols,
                pick(lang, "Check for updates", "업데이트 확인"),
                &status,
                vec![action_button(state, kp, "update-check", check_label, |s| {
                    s.check_for_updates();
                })],
            ),
        ),
        settings_info_row(
            pick(lang, "Release feed", "릴리스 피드"),
            if checking {
                format!("{}…", pick(lang, "Checking", "확인 중"))
            } else {
                hint.to_owned()
            },
        ),
    ]
}
