//! Mobile pane: start the companion, read the pairing code or scan its QR code, copy the address,
//! and list or revoke paired devices.

use std::cell::RefCell;
use std::rc::Rc;

use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, muted_line, named_button};
use crate::view::settings::general::choice_options;
use crate::view::settings::i18n::{lang, tr};
use crate::view::settings::metrics::{
    DESC_LINE_H_PX, LABEL_H_COMFORTABLE_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::qr;
use crate::view::settings::rows::settings_label_col;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
    settings_toggle_row,
};
use crate::view::text::{fit_text, short_time_ago};
use crate::view::theme::{FS_LABEL, RADIUS_MD, dim, fg_body, fg_text};

const QR_SIZE: f32 = 192.0;
const QR_QUIET: usize = 4;

thread_local! {
    /// Last pairing address encoded: the pane rebuilds every frame, encoding does not.
    static QR_CACHE: RefCell<Option<(String, Rc<qr::QrCode>)>> = const { RefCell::new(None) };
}

fn cached_qr(url: &str) -> Option<Rc<qr::QrCode>> {
    let hit = QR_CACHE.with(|cache| {
        let cache = cache.borrow();
        cache
            .as_ref()
            .and_then(|(cached, code)| (cached == url).then(|| Rc::clone(code)))
    });
    if let Some(code) = hit {
        return Some(code);
    }
    let code = Rc::new(qr::encode(url)?);
    QR_CACHE.with(|cache| {
        *cache.borrow_mut() = Some((url.to_owned(), Rc::clone(&code)));
    });
    Some(code)
}

/// `123456` as `123 456`.
fn grouped(code: &str) -> String {
    let mut out = String::new();
    for (index, c) in code.chars().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Pairing QR code drawing: dark modules as rectangles on a white quiet-zone card.
fn pairing_qr_row(matrix: &qr::QrCode, url: &str, cols: SettingsCols, kp: &str) -> El {
    let total = matrix.size + 2 * QR_QUIET;
    let cell = (QR_SIZE / total as f32).floor().max(1.0);
    let drawn = cell * total as f32;
    let offset = (QR_SIZE - drawn) / 2.0;
    let mut card = row()
        .key(format!("{kp}settings.mobile.qr"))
        .role("img")
        .label("Pairing QR code")
        .access(lumen_framework::AccessInfo::default().with_description(url))
        .size(Size::Fixed(QR_SIZE), Size::Fixed(QR_SIZE))
        .fill(Color::rgb(255, 255, 255))
        .radius(RADIUS_MD)
        .clip();
    for row_index in 0..matrix.size {
        for col_index in 0..matrix.size {
            if !matrix.module(row_index, col_index) {
                continue;
            }
            let x = offset + (col_index + QR_QUIET) as f32 * cell;
            let y = offset + (row_index + QR_QUIET) as f32 * cell;
            card = card.child(
                row()
                    .size(Size::Fixed(cell), Size::Fixed(cell))
                    .fill(Color::rgb(0, 0, 0))
                    .absolute(x, y),
            );
        }
    }
    let description = match lang() {
        crate::state::Language::En => "Scan with the phone to open the pairing address.".to_owned(),
        crate::state::Language::Ko => "휴대폰으로 스캔해 연결 주소를 엽니다.".to_owned(),
    };
    let desc_w = if cols.stacked {
        (cols.content_w - 16.0).max(80.0)
    } else {
        (cols.content_w - QR_SIZE - 56.0).max(120.0)
    };
    let label = settings_label_col(
        "Pairing QR code",
        fit_text(&description, FS_LABEL, desc_w, false),
        LABEL_H_COMFORTABLE_PX,
        4.0,
    );
    let height = QR_SIZE + 24.0;
    if cols.stacked {
        col()
            .size(Size::Grow(1.0), Size::Fixed(height + 54.0))
            .align(Align::Start)
            .gap(8.0)
            .padding(Edges::xy(0.0, 12.0))
            .child(label)
            .child(card)
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::Center)
            .gap(16.0)
            .padding(Edges::xy(0.0, 12.0))
            .child(label)
            .child(card)
    }
}

fn device_row(
    state: &State,
    kp: &str,
    cols: SettingsCols,
    (id, name, last_seen): (&str, &str, u64),
    now: u64,
) -> El {
    let id = id.to_owned();
    let ago = short_time_ago(last_seen, now);
    let seen = if last_seen == 0 || ago == "now" {
        match lang() {
            crate::state::Language::En => "active just now".to_owned(),
            crate::state::Language::Ko => "방금 사용".to_owned(),
        }
    } else {
        match lang() {
            crate::state::Language::En => format!("last seen {ago} ago"),
            crate::state::Language::Ko => format!("{ago} 전 마지막 접속"),
        }
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(20.0, 0.0))
        .child(
            El::text(
                fit_text(name, TITLE_FS_PX, (cols.content_w - 220.0).max(40.0), false),
                TITLE_FS_PX,
                fg_body(),
            )
            .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
        )
        .child(
            El::text(fit_text(&seen, FS_LABEL, 140.0, false), FS_LABEL, dim())
                .size(Size::Fixed(140.0), Size::Fixed(DESC_LINE_H_PX)),
        )
        .child(named_button(
            state,
            kp,
            &format!("mobile.revoke.{id}"),
            "Revoke",
            format!("Revoke {name}"),
            move |s| s.mobile_revoke(&id),
        ))
}

pub(super) fn mobile_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mobile = state.settings_ui().mobile();
    let running = mobile.running();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let status = if running {
        match (mobile.pair_url(), lang()) {
            (Some(url), crate::state::Language::En) => format!("Listening · {url}"),
            (Some(url), crate::state::Language::Ko) => format!("수신 중 · {url}"),
            (None, _) => tr("Not found").into_owned(),
        }
    } else if let Some(error) = mobile.error() {
        error.to_owned()
    } else {
        tr("Pair a phone to read sessions and answer approvals. Nothing leaves this machine unless you allow the network.").into_owned()
    };
    let network = mobile.network();
    let mut rows = vec![
        settings_group_marker("Mobile companion"),
        anchored(
            state,
            kp,
            "companion",
            settings_action_row(
                cols,
                "Mobile companion",
                &fit_text(&status, FS_LABEL, (cols.content_w - 130.0).max(80.0), false),
                vec![if running {
                    action_button(state, kp, "mobile.stop", "Stop", |s| s.mobile_stop())
                } else {
                    action_button(state, kp, "mobile.start", "Start", |s| {
                        let network = s.settings_ui().mobile().network();
                        s.mobile_start(network);
                    })
                }],
            ),
        ),
        settings_toggle_row(
            state,
            small,
            "Network access",
            "Local network serves plain HTTP; use it on a network you trust.",
            &choice_options(
                network,
                &[
                    ("This machine only", "settings.mobile.local", false),
                    ("Local network", "settings.mobile.lan", true),
                ],
            ),
            kp,
            State::mobile_set_network,
        ),
    ];
    if running {
        let now_instant = std::time::Instant::now();
        let (code_text, hint) = match mobile.code() {
            Some(code) => {
                let minutes = mobile.minutes_left(now_instant).unwrap_or(0);
                (
                    grouped(code),
                    match lang() {
                        crate::state::Language::En => format!(
                            "Type this code on the phone. It works once, for {minutes} more min."
                        ),
                        crate::state::Language::Ko => {
                            format!(
                                "휴대폰에 이 코드를 입력하세요. 한 번만, {minutes}분 더 쓸 수 있습니다."
                            )
                        }
                    },
                )
            }
            None => (
                "— — —".to_owned(),
                match lang() {
                    crate::state::Language::En => {
                        "Used or expired. Press New code for another.".to_owned()
                    }
                    crate::state::Language::Ko => {
                        "사용했거나 만료되었습니다. 새 코드를 누르세요.".to_owned()
                    }
                },
            ),
        };
        let code_w = 112.0;
        let mut controls = vec![
            El::mono(code_text, 18.0, fg_text())
                .semibold()
                .size(Size::Fixed(code_w), Size::Fixed(26.0)),
        ];
        if mobile.code().is_some() {
            controls.push(action_button(state, kp, "mobile.copy.code", "Copy", |s| {
                s.mobile_copy_code();
            }));
        }
        controls.push(action_button(
            state,
            kp,
            "mobile.newcode",
            "New code",
            |s| {
                s.mobile_new_code();
            },
        ));
        rows.push(anchored(
            state,
            kp,
            "pairing",
            settings_action_row(cols, "Pairing code", &hint, controls),
        ));
        if let Some(url) = mobile.pair_url() {
            if let Some(matrix) = cached_qr(&url) {
                rows.push(anchored(
                    state,
                    kp,
                    "pairing-qr",
                    pairing_qr_row(&matrix, &url, cols, kp),
                ));
            }
            rows.push(settings_action_row(
                cols,
                "Pairing address",
                &fit_text(&url, FS_LABEL, (cols.content_w - 130.0).max(80.0), false),
                vec![action_button(state, kp, "mobile.copy.url", "Copy", |s| {
                    s.mobile_copy_pair_url();
                })],
            ));
        }
    }
    if !running {
        rows.push(anchored(
            state,
            kp,
            "pairing",
            settings_info_row(
                "Pairing code",
                tr("Start the companion to get a code.").into_owned(),
            ),
        ));
        rows.push(anchored(
            state,
            kp,
            "pairing-qr",
            settings_info_row(
                "Pairing QR code",
                tr("Start the companion to get a QR code.").into_owned(),
            ),
        ));
    }
    rows.push(settings_group_marker("Paired devices"));
    rows.push(anchored(
        state,
        kp,
        "devices",
        settings_info_row(
            "Paired devices",
            match lang() {
                crate::state::Language::En => format!("{} paired", mobile.devices().len()),
                crate::state::Language::Ko => format!("{}개 연결됨", mobile.devices().len()),
            },
        ),
    ));
    let now = lumen_core::timeutil::now_secs();
    for device in mobile.devices() {
        rows.push(device_row(
            state,
            kp,
            cols,
            (&device.id, &device.name, device.last_seen_unix),
            now,
        ));
    }
    if mobile.devices().is_empty() {
        rows.push(muted_line(
            match lang() {
                crate::state::Language::En => "No phone is paired yet.".to_owned(),
                crate::state::Language::Ko => "연결된 휴대폰이 없습니다.".to_owned(),
            },
            cols.content_w - 32.0,
        ));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_qr_is_encoded_once_per_address() {
        let first = cached_qr("https://pair.test/a").expect("encodes");
        let again = cached_qr("https://pair.test/a").expect("encodes");
        assert!(Rc::ptr_eq(&first, &again));
        let other = cached_qr("https://pair.test/b").expect("encodes");
        assert!(!Rc::ptr_eq(&first, &other));
    }

    #[test]
    fn pairing_qr_draws_dark_modules_as_rects() {
        let matrix = qr::encode("hello").expect("encodes");
        let cols = SettingsCols {
            stacked: false,
            content_w: 678.0,
            label_w: 400.0,
            small: false,
        };
        let row = pairing_qr_row(&matrix, "hello", cols, "");
        fn count_modules(el: &El) -> usize {
            let own = usize::from(matches!(
                el.style.position,
                lumen_framework::Position::Absolute { .. }
            ));
            own + el.children.iter().map(count_modules).sum::<usize>()
        }
        let dark = matrix.dark.iter().filter(|&&on| on).count();
        assert_eq!(count_modules(&row), dark);
        assert!(
            row.children
                .iter()
                .any(|child| child.key.as_deref() == Some("settings.mobile.qr"))
        );
    }
}
