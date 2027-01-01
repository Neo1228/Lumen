//! Sign-in, confirm and file prompts of a page.

use super::*;
use crate::theme_tokens::SPACE_LG;
use crate::view::theme::{
    CONTROL, FS_BODY, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, SPACE_MD, edges,
    fg_body, muted, red,
};

pub(super) fn action_button_width(label: &str) -> f32 {
    (text_width_px(label, FS_SMALL, true) + 28.0).max(72.0)
}

pub(super) fn action_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let mut spec = ButtonSpec::new(key, label)
        .height(CONTROL)
        .width(action_button_width(label))
        .font(FS_SMALL)
        .radius(RADIUS_SM);
    spec = if primary {
        spec.variant(ButtonVariant::Primary)
    } else {
        spec.variant(ButtonVariant::Ghost)
            .ink(fg_text())
            .border(over(t().border, canvas()))
    };
    Button::new(spec).on_press(on_press).build(state)
}

/// Scrim plus a card for the prompt the page is parked on.
pub(super) fn browser_prompt_layer(
    state: &State,
    prompt: &PagePrompt,
    width: f32,
    height: f32,
) -> El {
    let ui = state.browser();
    let card_w = (width - 24.0).clamp(120.0, 380.0).floor();
    let inner_w = card_w - 28.0;
    let card_fill = t().surface_side;
    let field_fill = over(t().wash, card_fill);
    let field = |key: &'static str, value: String, placeholder: String| {
        El::text_input(key, value, FS_SMALL, fg_text())
            .placeholder(placeholder)
            .fill(field_fill)
            .border(over(t().border, field_fill), 1.0)
            .radius(RADIUS_SM)
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .size(Size::Fixed(inner_w), Size::Fixed(CONTROL))
    };
    let (title, body) = prompt_text(prompt, ui.file_chooser);
    // Absolute cards do not size to their content: add the child heights up front. When the page
    // area is short (small window, logs open) the card tightens so its buttons stay visible.
    let title_lines = crate::view::text::wrap_to_width(&title, FS_BODY, inner_w, false)
        .len()
        .clamp(1, 2);
    let body_lines = crate::view::text::wrap_to_width(&body, FS_SMALL, inner_w, false)
        .len()
        .max(1);
    let measure = |gap: f32, pad: f32, body_max: usize, realm: bool| {
        let mut heights = vec![
            LINE_H_BODY * title_lines as f32,
            LINE_H_SMALL * body_lines.min(body_max).max(1) as f32,
            28.0, // buttons
        ];
        match prompt.kind {
            PagePromptKind::HttpAuth { retry } => {
                heights.extend([28.0, 28.0]);
                if retry {
                    heights.push(LINE_H_SMALL);
                }
                if realm && !prompt.message.is_empty() {
                    heights.push(LINE_H_SMALL);
                }
            }
            PagePromptKind::Prompt => heights.push(28.0),
            PagePromptKind::FileChooser { .. } if !ui.file_chooser => heights.push(28.0),
            _ => {}
        }
        2.0 * pad + heights.iter().sum::<f32>() + gap * (heights.len() as f32 - 1.0)
    };
    let avail = (height - 16.0).max(0.0);
    let tight = measure(8.0, 12.0, 8, true) > avail;
    let (gap, pad_y, body_max, show_realm) = if tight {
        (4.0, 8.0, 3, false)
    } else {
        (8.0, 12.0, 8, true)
    };
    let card_h = measure(gap, pad_y, body_max, show_realm);
    let card_top = if tight {
        8.0
    } else {
        (height * 0.14).max(12.0).round()
    };
    let mut card = col()
        .key("browser.prompt.card")
        .role("dialog")
        .label(title.clone())
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .absolute(((width - card_w) / 2.0).round(), card_top)
        .fill(card_fill)
        .border(over(t().border, card_fill), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_LG, pad_y, SPACE_LG, pad_y))
        .gap(gap)
        .child(
            El::text(title, FS_BODY, fg_text())
                .medium()
                .wrap()
                .max_lines(2)
                .size(
                    Size::Fixed(inner_w),
                    Size::Fixed(LINE_H_BODY * title_lines as f32),
                ),
        )
        .child(
            El::text(body, FS_SMALL, fg_body())
                .wrap()
                .max_lines(body_max as u16)
                .size(
                    Size::Fixed(inner_w),
                    Size::Fixed(LINE_H_SMALL * body_lines.min(body_max).max(1) as f32),
                ),
        );
    if let PagePromptKind::HttpAuth { retry: true } = prompt.kind {
        card = card.child(
            El::text(tr("terminal_browser.prompt.auth_retry"), FS_SMALL, red())
                .wrap()
                .size(Size::Fixed(inner_w), Size::Auto),
        );
    }
    if show_realm
        && matches!(prompt.kind, PagePromptKind::HttpAuth { .. })
        && !prompt.message.is_empty()
    {
        card = card.child(
            El::text(prompt.message.clone(), FS_SMALL, muted())
                .wrap()
                .max_lines(2)
                .size(Size::Fixed(inner_w), Size::Auto),
        );
    }
    match prompt.kind {
        PagePromptKind::Prompt => {
            card = card.child(
                field(
                    "browser.prompt.text",
                    ui.prompt_input.clone(),
                    String::new(),
                )
                .on_input(|s: &mut State, text: &str| s.browser_prompt_set_text(text))
                .on_submit(|s: &mut State, _: &str| s.browser_prompt_reply(true)),
            );
        }
        PagePromptKind::FileChooser { .. } if !ui.file_chooser => {
            card = card.child(
                field(
                    "browser.prompt.text",
                    ui.prompt_input.clone(),
                    tr("terminal_browser.prompt.file_placeholder"),
                )
                .on_input(|s: &mut State, text: &str| s.browser_prompt_set_text(text))
                .on_submit(|s: &mut State, _: &str| s.browser_prompt_reply(true)),
            );
        }
        PagePromptKind::HttpAuth { .. } => {
            card = card
                .child(
                    field(
                        "browser.prompt.user",
                        ui.prompt_user.clone(),
                        tr("terminal_browser.prompt.auth_username"),
                    )
                    .on_input(|s: &mut State, text: &str| s.browser_prompt_set_user(text)),
                )
                .child(
                    field(
                        "browser.prompt.pass",
                        ui.prompt_pass_shown(),
                        tr("terminal_browser.prompt.auth_password"),
                    )
                    .on_input(|s: &mut State, text: &str| s.browser_prompt_set_pass(text))
                    .on_submit(|s: &mut State, _: &str| s.browser_prompt_reply(true)),
                );
        }
        _ => {}
    }
    let buttons = prompt_buttons(state, prompt, inner_w);
    card = card.child(buttons);
    // The scrim and the card are siblings so both paint above the page content.
    col()
        .key("browser.prompt")
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(4)
        .child(
            row()
                .key("browser.prompt.scrim")
                .size(Size::Fixed(width), Size::Fixed(height))
                .absolute(0.0, 0.0)
                .fill(over(crate::view::brand::black(110), canvas())),
        )
        .child(card)
}

/// The heading and the message of one kind of dialog.
fn prompt_text(prompt: &PagePrompt, file_chooser: bool) -> (String, String) {
    match prompt.kind {
        PagePromptKind::Alert | PagePromptKind::Confirm | PagePromptKind::Prompt => (
            if prompt.origin.is_empty() {
                tr("terminal_browser.prompt.says_anonymous")
            } else {
                tr_args(
                    "terminal_browser.prompt.says",
                    &[("origin", Arg::Str(&prompt.origin))],
                )
            },
            prompt.message.clone(),
        ),
        PagePromptKind::BeforeUnload => (
            tr("terminal_browser.prompt.leave_title"),
            tr("terminal_browser.prompt.leave_body"),
        ),
        PagePromptKind::HttpAuth { .. } => (
            tr("terminal_browser.prompt.auth_sign_in"),
            tr_args(
                "terminal_browser.prompt.auth_description",
                &[("origin", Arg::Str(&prompt.origin))],
            ),
        ),
        PagePromptKind::FileChooser { multiple } => (
            tr(if multiple {
                "terminal_browser.prompt.file_title_many"
            } else {
                "terminal_browser.prompt.file_title_one"
            }),
            tr(match (file_chooser, multiple) {
                (true, true) => "upload.hint_many",
                (true, false) => "upload.hint_one",
                (false, true) => "terminal_browser.prompt.file_hint_many",
                (false, false) => "terminal_browser.prompt.file_hint_one",
            }),
        ),
    }
}

/// Cancel and the confirming button, named for the dialog.
fn prompt_buttons(state: &State, prompt: &PagePrompt, inner_w: f32) -> El {
    let ui = state.browser();
    let (cancel, confirm) = match prompt.kind {
        PagePromptKind::Alert => (None, tr("terminal_browser.prompt.ok")),
        PagePromptKind::Confirm | PagePromptKind::Prompt => (
            Some(tr("terminal_browser.prompt.cancel")),
            tr("terminal_browser.prompt.ok"),
        ),
        PagePromptKind::BeforeUnload => (
            Some(tr("terminal_browser.prompt.stay")),
            tr("terminal_browser.prompt.leave"),
        ),
        PagePromptKind::HttpAuth { .. } => (
            Some(tr("terminal_browser.prompt.cancel")),
            tr("terminal_browser.prompt.auth_sign_in"),
        ),
        PagePromptKind::FileChooser { multiple } => (
            Some(tr("terminal_browser.prompt.cancel")),
            tr(match (ui.file_chooser, multiple) {
                (true, true) => "upload.choose_many",
                (true, false) => "upload.choose_one",
                (false, _) => "terminal_browser.prompt.file_attach",
            }),
        ),
    };
    let choose = ui.file_chooser && matches!(prompt.kind, PagePromptKind::FileChooser { .. });
    let mut buttons = row()
        .gap(SPACE_MD)
        .justify(Justify::End)
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL));
    if let Some(cancel) = cancel {
        buttons = buttons.child(action_button(
            state,
            "browser.prompt.cancel",
            &cancel,
            false,
            |s: &mut State| s.browser_prompt_reply(false),
        ));
    }
    buttons = buttons.child(action_button(
        state,
        "browser.prompt.confirm",
        &confirm,
        true,
        move |s: &mut State| {
            if choose {
                s.browser_prompt_choose_files();
            } else {
                s.browser_prompt_reply(true);
            }
        },
    ));
    buttons
}
