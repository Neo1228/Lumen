//! App-level Mobile page: intro, download QR and pairing QR with paired devices.

use crate::view::theme::{FS_2XL, ICON_MD};
use crate::view::theme::{FS_3XL, FS_HERO, RADIUS_CARD};
use std::cell::RefCell;
use std::rc::Rc;

use crate::icons::{self, AppIcon};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::settings::qr;
use crate::view::text::{fit_text, short_time_ago, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_MD, divider, fg_text, green, muted,
};
use crate::view::widgets::{fixed_label, fixed_label_semibold};

const QR_SIZE: f32 = 192.0;
const QR_QUIET: usize = 4;

thread_local! {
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
    QR_CACHE.with(|cache| *cache.borrow_mut() = Some((url.to_owned(), Rc::clone(&code))));
    Some(code)
}

fn qr_card(matrix: &qr::QrCode, url: &str, key: &str) -> El {
    let total = matrix.size + 2 * QR_QUIET;
    let cell = (QR_SIZE / total as f32).floor().max(1.0);
    let drawn = cell * total as f32;
    let offset = (QR_SIZE - drawn) / 2.0;
    let mut card = row()
        .key(key)
        .role("img")
        .label(tr("settings.pairing_qr_code"))
        .access(lumen_framework::AccessInfo::default().with_description(url))
        .size(Size::Fixed(QR_SIZE), Size::Fixed(QR_SIZE))
        .fill(crate::view::brand::WHITE)
        .radius(RADIUS_MD)
        .clip();
    for row_index in 0..matrix.size {
        for col_index in 0..matrix.size {
            if !matrix.module(row_index, col_index) {
                continue;
            }
            card = card.child(
                row()
                    .size(Size::Fixed(cell), Size::Fixed(cell))
                    .fill(crate::view::brand::BLACK)
                    .absolute(
                        offset + (col_index + QR_QUIET) as f32 * cell,
                        offset + (row_index + QR_QUIET) as f32 * cell,
                    ),
            );
        }
    }
    card
}

fn button(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    primary: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = crate::view::widgets::is_hovered(state, key);
    let (fill, ink) = if primary {
        (
            if hovered {
                crate::theme_tokens::mix(t().primary, t().background, 90.0)
            } else {
                t().primary
            },
            t().primary_foreground,
        )
    } else if hovered {
        (t().accent, fg_text())
    } else {
        (Color::TRANSPARENT, fg_text())
    };
    crate::view::widgets::press::Pressable::new(key.to_owned(), label.to_owned())
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(32.0))
                .radius(RADIUS_MD)
                .border(
                    if primary {
                        Color::TRANSPARENT
                    } else {
                        divider()
                    },
                    1.0,
                )
                .center()
                .child(
                    El::text(fit_text(label, FS_BODY, width - 20.0, false), FS_BODY, ink)
                        .medium()
                        .fit_content(),
                ),
            press,
        )
}

fn eyebrow(state: &State, step: Option<(u8, &str)>) -> El {
    let mut row_el = row()
        .size(Size::Grow(1.0), Size::Fixed(22.0))
        .align(Align::Center)
        .gap(8.0);
    if let Some((number, label)) = step {
        row_el = row_el.child(
            row()
                .size(Size::Fixed(22.0), Size::Fixed(22.0))
                .radius(RADIUS_CARD)
                .fill(t().accent)
                .center()
                .child(El::text(number.to_string(), FS_TINY, fg_text()).medium()),
        );
        row_el = row_el.child(fixed_label_semibold(label, FS_TINY, muted(), 16.0));
    } else {
        row_el = row_el.child(fixed_label_semibold(
            &tr("settings_a.mobile_page.eyebrow"),
            FS_TINY,
            muted(),
            16.0,
        ));
    }
    let _ = state;
    row_el
}

fn intro(state: &State, width: f32) -> (El, f32) {
    let body_w = (width - 64.0).clamp(260.0, 620.0);
    let lead = wrap_to_width(&tr("settings_a.mobile_page.lead"), FS_BODY, body_w, false);
    let mut body = col()
        .key("mobile.page.intro")
        .size(Size::Fixed(width), Size::Grow(1.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .gap(12.0)
        .child(
            col()
                .size(Size::Fixed(body_w), Size::Fixed(300.0))
                .gap(12.0)
                .justify(Justify::Center)
                .child(eyebrow(state, None))
                .child(
                    El::text(
                        fit_text(&tr("settings_a.mobile_page.title"), 24.0, body_w, true),
                        FS_HERO,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Fixed(body_w), Size::Fixed(32.0)),
                )
                .children(lead.into_iter().map(|line| {
                    El::text(line, FS_BODY, muted()).size(Size::Fixed(body_w), Size::Fixed(20.0))
                }))
                .child(
                    row()
                        .size(Size::Fixed(body_w), Size::Fixed(26.0))
                        .align(Align::Center)
                        .gap(8.0)
                        .child(fixed_label(
                            &tr("settings_a.mobile_page.available"),
                            FS_LABEL,
                            muted(),
                            18.0,
                        ))
                        .child(
                            row()
                                .size(Size::Fixed(66.0), Size::Fixed(24.0))
                                .radius(RADIUS_CARD)
                                .border(divider(), 1.0)
                                .center()
                                .child(fixed_label("iOS", FS_SMALL, fg_text(), 16.0)),
                        )
                        .child(
                            row()
                                .size(Size::Fixed(86.0), Size::Fixed(24.0))
                                .radius(RADIUS_CARD)
                                .border(divider(), 1.0)
                                .center()
                                .child(fixed_label("Android", FS_SMALL, fg_text(), 16.0)),
                        ),
                )
                .child(button(
                    state,
                    "mobile.page.start",
                    &tr("settings_a.mobile_page.get_started"),
                    132.0,
                    true,
                    |s| s.mobile_page_set_step(1),
                )),
        );
    let _ = &mut body;
    (body, 420.0)
}

fn download_step(state: &State, width: f32) -> (El, f32) {
    let platform = state.mobile_page_platform();
    let content_w = (width - 64.0).clamp(260.0, 680.0);
    let lead = wrap_to_width(
        &tr("settings_a.mobile_page.download_lead"),
        FS_BODY,
        content_w - 220.0,
        false,
    );
    let mut copy = col()
        .size(Size::Fixed(content_w - 220.0), Size::Grow(1.0))
        .justify(Justify::Center)
        .gap(10.0)
        .child(eyebrow(
            state,
            Some((1, &tr("settings_a.mobile_page.step1"))),
        ))
        .child(
            El::text(tr("settings_a.mobile_page.download"), FS_3XL, fg_text())
                .semibold()
                .size(Size::Fixed(content_w - 220.0), Size::Fixed(34.0)),
        )
        .children(lead.into_iter().map(|line| {
            El::text(line, FS_BODY, muted()).size(Size::Fixed(content_w - 220.0), Size::Fixed(20.0))
        }));
    let mut toggle = row()
        .size(Size::Fixed(content_w - 220.0), Size::Fixed(30.0))
        .align(Align::Center)
        .gap(6.0);
    for (index, label) in [(0u8, "iOS"), (1u8, "Android")] {
        let active = platform == index;
        let key = format!("mobile.page.platform.{index}");
        toggle = toggle.child(
            crate::view::widgets::press::Pressable::new(key.clone(), label.to_owned())
                .rest(if active {
                    t().accent
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(82.0), Size::Fixed(28.0))
                        .radius(RADIUS_MD)
                        .border(divider(), 1.0)
                        .center()
                        .child(El::text(
                            label,
                            FS_SMALL,
                            if active { fg_text() } else { muted() },
                        )),
                    move |s: &mut State| s.mobile_page_set_platform(index),
                ),
        );
    }
    copy = copy.child(toggle);
    copy = copy.child(
        row()
            .size(Size::Fixed(content_w - 220.0), Size::Fixed(32.0))
            .align(Align::Center)
            .gap(8.0)
            .child(button(
                state,
                "mobile.page.copy_install",
                &tr("settings_a.mobile_page.copy_install"),
                128.0,
                false,
                |s| s.mobile_copy_install_link(),
            ))
            .child(button(
                state,
                "mobile.page.open_install",
                &tr("settings_a.mobile_page.open_install"),
                120.0,
                false,
                |s| {
                    s.settings_show_note(&tr("settings_a.mobile_page.install_note"));
                },
            )),
    );
    copy = copy.child(fixed_label(
        &tr("settings_a.mobile_page.install_note"),
        FS_SMALL,
        muted(),
        18.0,
    ));
    let qr_el = cached_qr("https://lumen.app/mobile")
        .map(|code| qr_card(&code, "https://lumen.app/mobile", "mobile.page.install_qr"))
        .unwrap_or_else(|| {
            row()
                .key("mobile.page.install_qr")
                .size(Size::Fixed(QR_SIZE), Size::Fixed(QR_SIZE))
                .border(divider(), 1.0)
                .center()
                .child(fixed_label("QR", FS_SMALL, muted(), 16.0))
        });
    let content = row()
        .key("mobile.page.download_step")
        .size(Size::Fixed(content_w), Size::Fixed(300.0))
        .align(Align::Center)
        .gap(28.0)
        .child(copy)
        .child(qr_el);
    let footer = row()
        .size(Size::Fixed(content_w), Size::Fixed(40.0))
        .align(Align::Center)
        .justify(Justify::End)
        .gap(8.0)
        .child(button(
            state,
            "mobile.page.back",
            &tr("settings_a.mobile_page.back"),
            82.0,
            false,
            |s| s.mobile_page_set_step(0),
        ))
        .child(button(
            state,
            "mobile.page.continue",
            &tr("settings_a.mobile_page.continue"),
            92.0,
            true,
            |s| s.mobile_page_set_step(2),
        ));
    let body = col()
        .key("mobile.page.step1")
        .size(Size::Fixed(width), Size::Grow(1.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .gap(18.0)
        .child(content)
        .child(footer);
    (body, 380.0)
}

fn pair_step(state: &State, width: f32) -> (El, f32) {
    let content_w = (width - 64.0).clamp(260.0, 680.0);
    let mobile = state.settings_ui().mobile();
    let running = mobile.running();
    let qr_url = mobile.qr_url();
    let code = mobile.code().map(|code| {
        let mut out = String::new();
        for (index, c) in code.chars().enumerate() {
            if index > 0 && index % 3 == 0 {
                out.push(' ');
            }
            out.push(c);
        }
        out
    });
    let devices: Vec<(String, String, u64)> = mobile
        .devices()
        .iter()
        .map(|d| (d.id.clone(), d.name.clone(), d.last_seen_unix))
        .collect();
    let mut copy = col()
        .size(Size::Fixed(content_w - 220.0), Size::Grow(1.0))
        .justify(Justify::Center)
        .gap(10.0)
        .child(eyebrow(
            state,
            Some((2, &tr("settings_a.mobile_page.step2"))),
        ))
        .child(
            El::text(tr("settings_a.mobile_page.pair"), FS_3XL, fg_text())
                .semibold()
                .size(Size::Fixed(content_w - 220.0), Size::Fixed(34.0)),
        )
        .child(
            El::text(tr("settings_a.mobile_page.pair_lead"), FS_BODY, muted())
                .size(Size::Fixed(content_w - 220.0), Size::Fixed(20.0)),
        );
    if running {
        if let Some(code) = &code {
            copy = copy.child(
                El::text(code.clone(), FS_2XL, fg_text())
                    .semibold()
                    .size(Size::Fixed(content_w - 220.0), Size::Fixed(30.0)),
            );
        }
        copy = copy.child(
            row()
                .size(Size::Fixed(content_w - 220.0), Size::Fixed(32.0))
                .align(Align::Center)
                .gap(8.0)
                .child(button(
                    state,
                    "mobile.page.new_code",
                    &tr("settings_a.mobile_page.regenerate"),
                    142.0,
                    false,
                    |s| s.mobile_new_code(),
                ))
                .child(if let Some(code) = &code {
                    let code = code.clone();
                    button(
                        state,
                        "mobile.page.copy_code",
                        &tr("chat_agents.copy.copied"),
                        92.0,
                        false,
                        move |s| s.copy_text(&code, "pairing code"),
                    )
                } else {
                    row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                }),
        );
    } else {
        copy = copy.child(button(
            state,
            "mobile.page.generate",
            &tr("settings_a.mobile_page.generate"),
            186.0,
            true,
            |s| s.mobile_start(true),
        ));
    }
    if !devices.is_empty() {
        copy = copy.child(fixed_label_semibold(
            &tr("settings_a.mobile_page.paired"),
            FS_LABEL,
            muted(),
            18.0,
        ));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        for (id, name, last_seen) in devices.into_iter().take(4) {
            let seen = short_time_ago(last_seen, now);
            let revoke_id = id.clone();
            copy = copy.child(
                row()
                    .key(format!("mobile.page.device.{id}"))
                    .size(Size::Fixed(content_w - 220.0), Size::Fixed(30.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(El::icon(icons::svg(AppIcon::Globe), ICON_MD, green()))
                    .child(
                        El::text(
                            fit_text(&name, FS_BODY, content_w - 340.0, false),
                            FS_BODY,
                            fg_text(),
                        )
                        .size(Size::Grow(1.0), Size::Fixed(18.0)),
                    )
                    .child(fixed_label(&seen, FS_TINY, muted(), 15.0))
                    .child({
                        let armed = state
                            .settings_ui()
                            .confirm_armed(&crate::state::Confirm::DeviceRevoke(revoke_id.clone()));
                        button(
                            state,
                            &format!("mobile.page.revoke.{id}"),
                            &tr(if armed {
                                "session.undo.confirm_again"
                            } else {
                                "settings.revoke"
                            }),
                            if armed { 176.0 } else { 74.0 },
                            false,
                            move |s| {
                                if s.settings_confirm(crate::state::Confirm::DeviceRevoke(
                                    revoke_id.clone(),
                                )) {
                                    s.mobile_revoke(&revoke_id);
                                }
                            },
                        )
                    }),
            );
        }
    }
    let qr_el = if running {
        qr_url
            .as_deref()
            .and_then(cached_qr)
            .map(|code| {
                qr_card(
                    &code,
                    qr_url.as_deref().unwrap_or(""),
                    "mobile.page.pair_qr",
                )
            })
            .unwrap_or_else(|| {
                row()
                    .key("mobile.page.pair_qr")
                    .size(Size::Fixed(QR_SIZE), Size::Fixed(QR_SIZE))
                    .border(divider(), 1.0)
                    .center()
                    .child(fixed_label(
                        &tr("settings_a.mobile_page.no_code"),
                        FS_SMALL,
                        muted(),
                        16.0,
                    ))
            })
    } else {
        row()
            .key("mobile.page.pair_qr")
            .size(Size::Fixed(QR_SIZE), Size::Fixed(QR_SIZE))
            .border(divider(), 1.0)
            .radius(RADIUS_MD)
            .center()
            .child(fixed_label(
                &tr("settings_a.mobile_page.no_code"),
                FS_SMALL,
                muted(),
                16.0,
            ))
    };
    let content = row()
        .key("mobile.page.pair_step")
        .size(Size::Fixed(content_w), Size::Fixed(340.0))
        .align(Align::Center)
        .gap(28.0)
        .child(copy)
        .child(qr_el);
    let footer = row()
        .size(Size::Fixed(content_w), Size::Fixed(40.0))
        .align(Align::Center)
        .justify(Justify::End)
        .gap(8.0)
        .child(button(
            state,
            "mobile.page.back2",
            &tr("settings_a.mobile_page.back"),
            82.0,
            false,
            |s| s.mobile_page_set_step(1),
        ));
    let body = col()
        .key("mobile.page.step2")
        .size(Size::Fixed(width), Size::Grow(1.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .gap(12.0)
        .child(content)
        .child(footer);
    (body, 420.0)
}

pub(super) fn mobile_body(state: &State, width: f32) -> (El, f32) {
    match state.mobile_page_step() {
        0 => intro(state, width),
        1 => download_step(state, width),
        _ => pair_step(state, width),
    }
}
