//! First-run onboarding card and the local crash report dialog.

use crate::state::{ApprovalMode, CrashReport, FieldBox, Lang, OnboardingStep, ProviderCheck};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_BODY, FS_CAPTION, FS_SMALL, RADIUS_MD, RADIUS_SM, SCRIM_ALPHA, dim,
    fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, modal_overlay, scrim, spacer,
};

const PANEL_PAD: f32 = 24.0;
const BODY_H: f32 = 352.0;

fn pick(lang: Lang, en: &'static str, ko: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::Ko => ko,
    }
}

fn lang_of(state: &State) -> Lang {
    state.settings_ui().prefs().lang
}

fn card_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let text_w = text_width(label, FS_SMALL, true);
    let width = (text_w + 24.0).max(48.0);
    let is_hovered = state.input().hovered == Some(key);
    let (fill, color) = if primary {
        (
            if is_hovered && enabled {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            },
            t().primary_foreground,
        )
    } else if is_hovered && enabled {
        (fg_u8(ALPHA_HOVER), fg_text())
    } else {
        (Color::TRANSPARENT, muted())
    };
    let mut button = row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(30.0))
        .fill(fill)
        .radius(RADIUS_MD)
        .center()
        .child(
            El::text(label.to_owned(), FS_SMALL, color)
                .medium()
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(16.0)),
        );
    if enabled {
        button = button.on_press(press);
    }
    button
}

/// The onboarding card overlay, when the first-run flow is open.
pub(in crate::view) fn onboarding_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !state.onboarding_visible() {
        return None;
    }
    let lang = lang_of(state);
    let step = state.onboarding().step();
    let panel_w = (width - 48.0).clamp(320.0, 580.0);
    let panel_h = BODY_H.min((height - 48.0).max(280.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let title = pick(lang, "Welcome to Lumen", "Lumen에 오신 것을 환영합니다");
    let panel = dialog_surface("onboarding.dialog")
        .role("dialog")
        .label(title.to_owned())
        .padding(Edges::all(PANEL_PAD))
        .gap(12.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(progress_row(lang, step, inner_w))
        .child(title_block(lang, step, inner_w))
        .child(step_body(state, lang, step, inner_w))
        .child(spacer())
        .child(footer_row(state, lang, step));
    if step == OnboardingStep::Folder {
        // Panel border 1 + padding, then progress (18+12), title (50+12), body to the field.
        let field_y = top + 1.0 + PANEL_PAD + 18.0 + 12.0 + 50.0 + 12.0 + 16.0 + 6.0 + 9.0;
        state.report_field_box(
            "onboarding.folder",
            FieldBox {
                x: left + 1.0 + PANEL_PAD + 1.0 + 10.0,
                y: field_y,
                w: (inner_w - 24.0).max(40.0),
                h: 18.0,
                font: FS_BODY,
            },
        );
    }
    let scrim_el = scrim(
        "onboarding.scrim",
        "Close dialog",
        width,
        height,
        SCRIM_ALPHA,
        |_s: &mut State| {},
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}

fn progress_row(lang: Lang, step: OnboardingStep, width: f32) -> El {
    let mut dots = row().gap(5.0).align(Align::Center);
    for candidate in OnboardingStep::ALL {
        let active = candidate == step;
        let done = candidate.index() < step.index();
        let fill = if active {
            t().primary
        } else if done {
            t().ring
        } else {
            fg_u8(60)
        };
        dots = dots.child(
            row()
                .size(
                    Size::Fixed(if active { 16.0 } else { 6.0 }),
                    Size::Fixed(6.0),
                )
                .radius(3.0)
                .fill(fill),
        );
    }
    let label = match lang {
        Lang::En => format!("Step {} of {}", step.index() + 1, OnboardingStep::ALL.len()),
        Lang::Ko => format!("{} / {} 단계", step.index() + 1, OnboardingStep::ALL.len()),
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(10.0)
        .align(Align::Center)
        .child(dots)
        .child(spacer())
        .child(fixed_label(
            &fit_text(&label, FS_CAPTION, (width - 60.0).max(40.0), false),
            FS_CAPTION,
            muted(),
            16.0,
        ))
}

fn title_block(lang: Lang, step: OnboardingStep, width: f32) -> El {
    let (title, subtitle) = match step {
        OnboardingStep::Welcome => (
            pick(lang, "Welcome to Lumen", "Lumen에 오신 것을 환영합니다"),
            pick(
                lang,
                "Chat with an agent, edit files, and keep notes beside your code.",
                "로컬 코딩 워크스페이스입니다. 에이전트와 대화하고 파일을 편집하며 코드 옆에 노트를 남기세요.",
            ),
        ),
        OnboardingStep::Provider => (
            pick(lang, "Connect a provider", "제공자 연결"),
            pick(
                lang,
                "Check that your model provider has what it needs before you start.",
                "Lumen은 선택한 모델 제공자를 사용합니다. 시작하기 전에 필요한 설정이 갖춰졌는지 확인하세요.",
            ),
        ),
        OnboardingStep::Approval => (
            pick(lang, "Choose approval mode", "승인 모드 선택"),
            pick(
                lang,
                "Choose how tool calls are handled. Change it later in Settings.",
                "에이전트의 도구 호출을 처리할 방식을 정하세요. 나중에 설정에서 바꿀 수 있습니다.",
            ),
        ),
        OnboardingStep::Folder => (
            pick(lang, "Open a folder", "폴더 열기"),
            pick(
                lang,
                "Pick the workspace folder. Notes save in its .lumen/notes folder.",
                "Lumen이 작업할 폴더를 선택하세요. 노트는 그 폴더의 .lumen/notes에 저장됩니다.",
            ),
        ),
    };
    col()
        .size(Size::Grow(1.0), Size::Fixed(50.0))
        .gap(4.0)
        .child(
            El::text(fit_text(title, 18.0, width, true), 18.0, fg_text())
                .semibold()
                .size(Size::Fixed(width), Size::Fixed(22.0)),
        )
        .child(
            El::text(fit_text(subtitle, FS_BODY, width, false), FS_BODY, muted())
                .size(Size::Fixed(width), Size::Fixed(18.0)),
        )
}

fn bullet_line(lang: Lang, en: &'static str, ko: &'static str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(5.0), Size::Fixed(5.0))
                .radius(2.5)
                .fill(t().ring),
        )
        .child(fixed_label(
            &fit_text(
                pick(lang, en, ko),
                FS_SMALL,
                (width - 14.0).max(40.0),
                false,
            ),
            FS_SMALL,
            fg_body(),
            16.0,
        ))
}

fn check_row(label: &str, value: &str, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(22.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label_medium(label, FS_SMALL, muted(), 16.0))
        .child(fixed_label(
            &fit_text(value, FS_SMALL, (width - 90.0).max(60.0), false),
            FS_SMALL,
            fg_text(),
            16.0,
        ))
}

fn step_body(state: &State, lang: Lang, step: OnboardingStep, width: f32) -> El {
    let mut body = col().size(Size::Grow(1.0), Size::Fixed(180.0)).gap(6.0);
    match step {
        OnboardingStep::Welcome => {
            body = body
                .child(bullet_line(
                    lang,
                    "Chat with your coding agent in the center pane",
                    "가운데 창에서 코딩 에이전트와 대화합니다",
                    width,
                ))
                .child(bullet_line(
                    lang,
                    "Edit files and preview Markdown notes in the inspector",
                    "인스펙터에서 파일을 편집하고 마크다운 노트를 미리 봅니다",
                    width,
                ))
                .child(bullet_line(
                    lang,
                    "Telemetry stays off; only the provider you choose is contacted",
                    "텔레메트리는 사용하지 않으며 선택한 제공자와만 통신합니다",
                    width,
                ));
        }
        OnboardingStep::Provider => {
            let check: ProviderCheck = state.onboarding_provider_check();
            let (status_text, status_color) = if check.ready {
                (
                    pick(lang, "Provider is ready", "제공자를 사용할 수 있습니다"),
                    green(),
                )
            } else {
                (
                    pick(lang, "API key needed", "API 키가 필요합니다"),
                    yellow(),
                )
            };
            let provider_label = pick(lang, "Provider", "제공자");
            let model_label = pick(lang, "Model", "모델");
            let hint = match check.env_key {
                Some(name) => format!("{}: {name}", pick(lang, "Environment", "환경 변수")),
                None => pick(
                    lang,
                    "Set OPENGATEWAY_API_KEY in your environment or ~/.omp/agent/.env",
                    "환경 변수 또는 ~/.omp/agent/.env 에 OPENGATEWAY_API_KEY를 설정하세요",
                )
                .to_owned(),
            };
            body = body
                .child(check_row(provider_label, &check.provider, width))
                .child(check_row(model_label, &check.model, width))
                .child(
                    row()
                        .size(Size::Fixed(width), Size::Fixed(22.0))
                        .gap(6.0)
                        .align(Align::Center)
                        .child(
                            row()
                                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                                .radius(3.0)
                                .fill(status_color),
                        )
                        .child(fixed_label_medium(
                            status_text,
                            FS_SMALL,
                            status_color,
                            16.0,
                        ))
                        .child(fixed_label(
                            &fit_text(&check.detail, FS_CAPTION, (width - 180.0).max(60.0), false),
                            FS_CAPTION,
                            muted(),
                            16.0,
                        )),
                )
                .child(fixed_label(
                    &fit_text(&hint, FS_CAPTION, width, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                ))
                .child(card_button(
                    state,
                    "onboarding.provider_settings",
                    pick(lang, "Open provider settings", "제공자 설정 열기"),
                    false,
                    true,
                    |s: &mut State| s.onboarding_open_settings(),
                ));
        }
        OnboardingStep::Approval => {
            let current = state.settings().approval_mode;
            let modes = [
                (
                    ApprovalMode::Ask,
                    "onboarding.approval.ask",
                    pick(lang, "Ask before tools run", "도구 실행 전에 묻기"),
                    pick(lang, "Approve each tool call", "각 도구 호출을 승인합니다"),
                ),
                (
                    ApprovalMode::Auto,
                    "onboarding.approval.auto",
                    pick(lang, "Run tools automatically", "도구 자동 실행"),
                    pick(
                        lang,
                        "The agent runs tools without asking",
                        "에이전트가 묻지 않고 도구를 실행합니다",
                    ),
                ),
                (
                    ApprovalMode::Deny,
                    "onboarding.approval.deny",
                    pick(lang, "Block tool calls", "도구 호출 차단"),
                    pick(
                        lang,
                        "The agent may only reply with text",
                        "에이전트는 텍스트만 응답합니다",
                    ),
                ),
            ];
            for (mode, key, label, desc) in modes {
                let selected = current == mode;
                let hovered = state.input().hovered == Some(key);
                let fill = if selected {
                    fg_u8(ALPHA_SOFT)
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                };
                body = body.child(
                    row()
                        .button(key, label.to_owned())
                        .checked(selected)
                        .size(Size::Fixed(width), Size::Fixed(44.0))
                        .fill(fill)
                        .border(
                            if selected {
                                t().ring
                            } else {
                                Color::TRANSPARENT
                            },
                            1.0,
                        )
                        .radius(RADIUS_SM)
                        .padding(Edges::xy(10.0, 4.0))
                        .gap(8.0)
                        .align(Align::Center)
                        .on_press(move |s: &mut State| s.onboarding_set_approval(mode))
                        .child(
                            col()
                                .size(Size::Grow(1.0), Size::Fixed(32.0))
                                .justify(Justify::Center)
                                .gap(2.0)
                                .child(
                                    El::text(label, FS_SMALL, fg_text())
                                        .medium()
                                        .fit_content()
                                        .height(Size::Fixed(16.0)),
                                )
                                .child(fixed_label(desc, FS_CAPTION, muted(), 14.0)),
                        )
                        .child(
                            row()
                                .size(Size::Fixed(12.0), Size::Fixed(12.0))
                                .radius(6.0)
                                .border(if selected { t().primary } else { fg_u8(70) }, 1.5)
                                .center()
                                .then_if(selected, |dot| {
                                    dot.child(
                                        row()
                                            .size(Size::Fixed(5.0), Size::Fixed(5.0))
                                            .radius(2.5)
                                            .fill(t().primary),
                                    )
                                }),
                        ),
                );
            }
        }
        OnboardingStep::Folder => {
            let field_label = pick(lang, "Folder path", "폴더 경로");
            let budget = (width - 24.0).max(60.0);
            let body_el = state
                .field_by_key("onboarding.folder")
                .map(|field| {
                    single_line_body(
                        state,
                        "onboarding.folder",
                        field,
                        true,
                        pick(lang, "Path to a folder", "폴더 경로를 입력하세요"),
                        budget,
                        FieldLook {
                            font: FS_BODY,
                            color: fg_text(),
                            placeholder_color: dim(),
                            height: 18.0,
                        },
                        None,
                    )
                })
                .unwrap_or_else(|| row().size(Size::Fixed(budget), Size::Fixed(18.0)));
            let field = row()
                .button("onboarding.folder", field_label.to_owned())
                .role("text")
                .size(Size::Fixed(width), Size::Fixed(36.0))
                .fill(t().background)
                .border(t().ring, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(10.0, 0.0))
                .gap(2.0)
                .align(Align::Center)
                .on_press(|_s: &mut State| {})
                .child(body_el);
            let current = format!(
                "{}: {}",
                pick(lang, "Current folder", "현재 폴더"),
                state.cwd_display()
            );
            body = body
                .child(fixed_label_medium(field_label, FS_SMALL, fg_body(), 16.0))
                .child(field)
                .child(fixed_label(
                    &fit_text(&current, FS_CAPTION, width, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                ));
            if let Some(error) = state.onboarding().folder_error() {
                body = body.child(fixed_label(
                    &fit_text(error, FS_SMALL, width, false),
                    FS_SMALL,
                    red(),
                    16.0,
                ));
            }
        }
    }
    body
}

fn footer_row(state: &State, lang: Lang, step: OnboardingStep) -> El {
    let mut row_el = row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(8.0)
        .align(Align::Center)
        .child(card_button(
            state,
            "onboarding.skip",
            pick(lang, "Skip", "건너뛰기"),
            false,
            true,
            |s: &mut State| s.onboarding_skip(),
        ))
        .child(spacer());
    if step.previous().is_some() {
        row_el = row_el.child(card_button(
            state,
            "onboarding.back",
            pick(lang, "Back", "이전"),
            false,
            true,
            |s: &mut State| s.onboarding_back(),
        ));
    }
    if step == OnboardingStep::Folder {
        row_el = row_el
            .child(card_button(
                state,
                "onboarding.open_folder",
                pick(lang, "Open folder", "폴더 열기"),
                true,
                true,
                |s: &mut State| s.onboarding_open_folder(),
            ))
            .child(card_button(
                state,
                "onboarding.next",
                pick(lang, "Finish", "완료"),
                false,
                true,
                |s: &mut State| s.onboarding_next(),
            ));
    } else {
        row_el = row_el.child(card_button(
            state,
            "onboarding.next",
            pick(lang, "Next", "다음"),
            true,
            true,
            |s: &mut State| s.onboarding_next(),
        ));
    }
    row_el
}

/// The dialog shown on the first start after a crash: the local record and two actions.
pub(in crate::view) fn crash_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let report: &CrashReport = state.crash_report()?;
    let lang = lang_of(state);
    let panel_w = (width - 48.0).clamp(320.0, 540.0);
    let panel_h = 330.0_f32.min((height - 48.0).max(260.0));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let title = pick(
        lang,
        "Lumen closed unexpectedly",
        "Lumen이 예기치 않게 종료되었습니다",
    );
    let subtitle = pick(
        lang,
        "A local crash record was saved. Nothing was sent over the network.",
        "로컬 충돌 기록을 데이터 폴더에 저장했습니다. 네트워크로 전송된 내용은 없습니다.",
    );
    let message = if report.message.is_empty() {
        pick(lang, "No error message", "오류 메시지 없음")
    } else {
        report.message.as_str()
    };
    let location = if report.location.is_empty() {
        pick(lang, "Unknown location", "위치 정보 없음")
    } else {
        report.location.as_str()
    };
    let version = if report.version.is_empty() {
        "-"
    } else {
        report.version.as_str()
    };
    let info = |label: &str, value: &str| {
        col()
            .size(Size::Fixed(inner_w), Size::Fixed(34.0))
            .gap(2.0)
            .child(fixed_label_medium(label, FS_CAPTION, muted(), 14.0))
            .child(fixed_label(
                &fit_text(value, FS_SMALL, inner_w, false),
                FS_SMALL,
                fg_text(),
                16.0,
            ))
    };
    let panel = dialog_surface("crash.dialog")
        .role("dialog")
        .label(title.to_owned())
        .padding(Edges::all(PANEL_PAD))
        .gap(10.0)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(
            El::text(title, 18.0, fg_text())
                .semibold()
                .size(Size::Fixed(inner_w), Size::Fixed(22.0)),
        )
        .child(
            El::text(
                fit_text(subtitle, FS_BODY, inner_w, false),
                FS_BODY,
                muted(),
            )
            .size(Size::Fixed(inner_w), Size::Fixed(36.0)),
        )
        .child(info(pick(lang, "Message", "메시지"), message))
        .child(info(pick(lang, "Location", "위치"), location))
        .child(info(
            pick(lang, "Version", "버전"),
            &format!("{version} · {}", state.data_dir().display()),
        ))
        .child(spacer())
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(32.0))
                .gap(8.0)
                .align(Align::Center)
                .child(spacer())
                .child(card_button(
                    state,
                    "crash.dismiss",
                    pick(lang, "Dismiss", "닫기"),
                    false,
                    true,
                    |s: &mut State| s.dismiss_crash_report(),
                ))
                .child(card_button(
                    state,
                    "crash.open_folder",
                    pick(lang, "Open folder", "폴더 열기"),
                    true,
                    true,
                    |s: &mut State| s.open_crash_folder(),
                )),
        );
    let scrim_el = scrim(
        "crash.scrim",
        "Close dialog",
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.dismiss_crash_report(),
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}
