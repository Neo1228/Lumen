//! The chat composer: input field, access/mode selectors, send button and the workspace footer under it.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    COMPOSER_FOOTER_CHIP_H, COMPOSER_FOOTER_H, COMPOSER_FOOTER_MT, COMPOSER_LINE_H,
    ComposerGeometry, ComposerPaint, DictationPhase, FIELD_PAD_Y, PickerKind, composer_measure,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, accent, accent_ink, composer_border, composer_fill, dim,
    edges, fg_text, inline_code, muted, red, yellow,
};
use crate::view::widgets::{ghost_hover_fill, is_hovered, selector, spacer};
use lumen_framework::AccessInfo;

/// Height of the whole composer row for a lane `chat_w` wide in a pane `body_h` tall: the field
/// grows with its text up to the field cap, then scrolls.
pub(super) fn composer_row_height(state: &State, chat_w: f32, body_h: f32) -> f32 {
    state.composer_geometry(chat_w, body_h).row_h()
}

/// Selection highlight (the text field's default `::selection`).
pub(in crate::view) fn selection_fill() -> Color {
    Color::rgba(0x2f, 0x6f, 0xf0, 0x80)
}

/// `NativeChatComposerField`: `p-1.5` + 1px border card, 32px control row, `gap-2` selectors.
const CARD_PAD_PX: f32 = 7.0;
const CONTROL_ROW_H_PX: f32 = 32.0;
const CONTROLS_GAP_PX: f32 = 8.0;
const CONTROLS_MIN_W_PX: f32 = 60.0;
const SEND_BTN_PX: f32 = 32.0;
const MIC_BTN_PX: f32 = 32.0;
const MIC_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="12" rx="3"/></svg>"#;
/// Text inset inside a composer selector.
const SELECTOR_INSET_PX: f32 = 20.0;
/// Workspace footer: 12px icon, `gap-1.5`, `px-3`.
const FOOTER_ICON_PX: f32 = 12.0;
const FOOTER_GAP_PX: f32 = 6.0;
const FOOTER_PAD_X_PX: f32 = 12.0;

pub(super) fn composer_row(state: &State, chat_w: f32, body_h: f32) -> El {
    let paint = state.composer_paint(chat_w, body_h);
    let card_h = paint.geometry.card_h();
    let field = composer_field(state, &paint);
    let mode = state.settings().mode.label();
    let effort = state.settings().effort.label();
    let model_raw = state.model_label();
    let inner_w = (chat_w - SELECTOR_INSET_PX).max(140.0);
    // `NativeChatComposerField.tsx:381-382` `gap-2`.
    let gap = CONTROLS_GAP_PX;
    let send_w = SEND_BTN_PX;
    let dictating = state.dictation_phase() != DictationPhase::Idle;
    let controls_w = (inner_w - send_w - MIC_BTN_PX - gap * 5.0).max(CONTROLS_MIN_W_PX);
    let (mode_w, model_w, effort_w) = selector_widths(mode, &model_raw, effort, controls_w);
    let mode = fit_text(mode, FS_SMALL, (mode_w - SELECTOR_INSET_PX).max(8.0), false);
    let model = fit_text(
        &model_raw,
        FS_SMALL,
        (model_w - SELECTOR_INSET_PX).max(8.0),
        false,
    );
    let effort = fit_text(
        effort,
        FS_SMALL,
        (effort_w - SELECTOR_INSET_PX).max(8.0),
        false,
    );
    let border = if is_hovered(state, "composer") {
        t().chat_focus_ring
    } else {
        composer_border()
    };
    // `NativeChatComposerField.tsx:352-353,375`: editor `px-2 py-1 min-h-12` (48px) over a `pt-0.5`
    // 32px control row, inside a `p-1.5` + 1px border card: 7 + field + 2 + 32 + 7.
    let mut card = col()
        .key("composer")
        .role("multiline")
        .label(tr("chat.composer.aria"))
        // The field is painted here (not `El::text_input`): report its text, caret/selection and
        // placeholder to the bridge.
        .access(composer_access(&paint))
        .focusable(true)
        .size(Size::Fixed(chat_w), Size::Fixed(card_h))
        .fill(composer_fill())
        .border(border, 1.0)
        .radius(crate::theme_tokens::COMPOSER_FIELD_RADIUS)
        .padding(edges(12.0, CARD_PAD_PX, CARD_PAD_PX, CARD_PAD_PX))
        .gap(2.0)
        .on_press(|s: &mut State| {
            s.click_composer_field();
        });
    if !state.pending_images().is_empty() {
        card = card.child(composer_image_chips(state, chat_w));
    }
    let mut controls = row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_ROW_H_PX))
        .gap(gap)
        .align(Align::Center);
    if dictating {
        let bar_w = (inner_w - SEND_BTN_PX - MIC_BTN_PX - gap * 3.0).max(120.0);
        controls = controls
            .child(dictation_indicator(state, bar_w))
            .child(mic_button(state))
            .child(send_button(state));
    } else {
        controls = controls
            .child(
                selector(state, &mode, "ctrl.mode", mode_w)
                    .label(tr_args("chat.composer.mode", &[("mode", Arg::Str(&mode))]))
                    .on_press(|s: &mut State| s.set_picker(PickerKind::Modes)),
            )
            .child(
                selector(state, &model, "ctrl.model", model_w)
                    .label(tr_args(
                        "chat.composer.model",
                        &[("model", Arg::Str(&model_raw))],
                    ))
                    .on_press(|s: &mut State| s.set_picker(PickerKind::Models)),
            )
            .child(
                selector(state, &effort, "ctrl.effort", effort_w)
                    .label(tr_args(
                        "chat.composer.effort",
                        &[("effort", Arg::Str(&effort))],
                    ))
                    .on_press(|s: &mut State| s.set_picker(PickerKind::Efforts)),
            )
            .child(spacer())
            .child(mic_button(state))
            .child(send_button(state));
    }
    let card = card.child(field).child(controls);

    col()
        .size(Size::Grow(1.0), Size::Fixed(paint.geometry.row_h()))
        .padding(edges(0.0, 8.0, 0.0, 16.0))
        .align(Align::Center)
        .gap(0.0)
        .child(card)
        .child(workspace_footer(state, chat_w))
}

/// A footer chip: glyph, label, copy key and value (none for the machine), monospace label.
type FooterChip = (AppIcon, String, Option<(&'static str, String)>, bool);

/// `NativeChatComposerWorkspace`: `mt-1 flex h-5.5 gap-1.5 px-3 text-2xs` under the card, faint:
/// machine, workspace folder and branch (or detached commit). The folder and branch copy on press.
fn workspace_footer(state: &State, chat_w: f32) -> El {
    let folder = state
        .cwd()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| state.cwd_display());
    let host = state.host_label();
    let branch = state.workspace_branch();
    let size = FS_TINY;
    let icon = FOOTER_ICON_PX;
    let gap = FOOTER_GAP_PX;
    let budget = (chat_w - 24.0).max(60.0);
    let queued = state.chat_queued_count();
    let indicator = if queued > 0 {
        let preview = state.chat_queued_preview().unwrap_or_default();
        Some(if queued == 1 {
            tr_args(
                "chat.composer.queued_one",
                &[("preview", Arg::Str(&preview))],
            )
        } else {
            tr_args(
                "chat.composer.queued_n",
                &[
                    ("queued", Arg::Usize(queued)),
                    ("preview", Arg::Str(&preview)),
                ],
            )
        })
    } else if state.chat_draft_pending() {
        Some(tr("chat.composer.draft"))
    } else {
        None
    };
    let indicator_w = if indicator.is_some() {
        (budget * 0.4).clamp(96.0, 200.0).floor()
    } else {
        0.0
    };
    let usage = state.context_usage();
    let usage_label = usage.label();
    let usage_kind = usage.quality();
    // Korean and other wide glyphs fall back to the proportional face: measure both, keep the wider.
    let usage_text_w = mono_width(&usage_label, size).max(text_width_px(&usage_label, size, false));
    // The usage chip yields to the rest of a narrow footer (its label ellipsises).
    let usage_w = (usage_text_w + 16.0)
        .ceil()
        .clamp(76.0, 230.0)
        .min((budget * 0.4).floor().max(76.0));
    let provider_chip = state.provider_headers_chip();
    let provider_tooltip = state.provider_headers_tooltip();
    let provider_w = provider_chip.as_ref().map_or(0.0, |label| {
        (icon + 4.0 + text_width_px(label, size, false) + 12.0)
            .ceil()
            .min(120.0)
    });
    let chips_budget = (budget
        - indicator_w
        - usage_w
        - if indicator.is_some() { gap } else { 0.0 }
        - if provider_chip.is_some() {
            provider_w + gap
        } else {
            0.0
        }
        - gap)
        .max(40.0);
    // Chips `(icon, label, key, mono)`; the machine goes first when the lane is narrow
    // (`hidden @sm:flex`), then the folder.
    let mut chips: Vec<FooterChip> = Vec::new();
    if !host.is_empty() {
        chips.push((AppIcon::Server, host, None, false));
    }
    chips.push((
        AppIcon::Folder,
        folder.clone(),
        Some(("composer.footer.folder", folder)),
        false,
    ));
    if let Some(label) = branch {
        let detached = crate::state::is_detached_head(&label);
        let shown = if detached {
            tr_args(
                "chat.composer.commit_not_branch",
                &[("label", Arg::Str(&label))],
            )
        } else {
            label.clone()
        };
        chips.push((
            if detached {
                AppIcon::GitCommit
            } else {
                AppIcon::GitBranch
            },
            shown,
            Some(("composer.footer.branch", label)),
            true,
        ));
    }
    let chip_w = |(_, label, copy, mono): &FooterChip| {
        let text = if *mono {
            mono_width(label, size)
        } else {
            text_width_px(label, size, false)
        };
        // Button `xs` with an icon: `px-1.5 gap-1`; the machine is plain text.
        (icon + 4.0 + text + if copy.is_some() { 12.0 } else { 0.0 }).ceil()
    };
    while chips.len() > 1
        && chips.iter().map(chip_w).sum::<f32>() + FOOTER_GAP_PX * (chips.len() - 1) as f32
            > chips_budget
    {
        chips.remove(0);
    }
    let mut line = row()
        .size(Size::Fixed(chat_w), Size::Fixed(COMPOSER_FOOTER_H))
        .padding(edges(
            FOOTER_PAD_X_PX,
            COMPOSER_FOOTER_MT,
            FOOTER_PAD_X_PX,
            0.0,
        ))
        .gap(gap)
        .align(Align::Center);
    if let Some(label) = indicator {
        let shown = fit_text(&label, size, (indicator_w - 8.0).max(40.0), false);
        let chip = row()
            .key("composer.queued")
            .role("status")
            .label(label)
            .size(
                Size::Fixed(indicator_w),
                Size::Fixed(COMPOSER_FOOTER_CHIP_H),
            )
            .padding(edges(6.0, 0.0, 6.0, 0.0))
            .fill(inline_code())
            .radius(RADIUS_MD)
            .align(Align::Center)
            .child(El::text(shown.clone(), size, fg_text()).size(
                Size::Fixed((text_width_px(&shown, size, false) + 1.0).ceil()),
                Size::Fixed(16.0),
            ));
        line = line.child(chip);
    }
    for chip in chips {
        let width = chip_w(&chip).min(chips_budget);
        let (glyph, label, copy, mono) = chip;
        let fitted = fit_text(&label, size, (width - icon - 4.0 + 2.0).max(24.0), false);
        let text = if mono {
            El::mono(fitted.clone(), size, dim())
        } else {
            El::text(fitted.clone(), size, dim())
        }
        .size(
            Size::Fixed(text_width_px(&fitted, size, false).max(mono_width(&fitted, size)) + 1.0),
            Size::Fixed(16.0),
        );
        let mut el = row()
            .size(Size::Fixed(width), Size::Fixed(COMPOSER_FOOTER_CHIP_H))
            .gap(4.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(glyph), icon, dim()))
            .child(text);
        if let Some((key, value)) = copy {
            let hovered = is_hovered(state, key);
            el = el
                .button(
                    key,
                    tr_args("chat.composer.copy", &[("value", Arg::Str(&value))]),
                )
                .radius(RADIUS_MD)
                .padding(edges(6.0, 0.0, 6.0, 0.0))
                .fill(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    s.copy_text(&value, "workspace");
                });
        }
        line = line.child(el);
    }
    // The chip renders mono (wide glyphs fall back to the proportional face): fit to the wider.
    let usage_room = (usage_w - 12.0).max(40.0);
    let mut usage_fit = fit_text(&usage_label, size, usage_room, true);
    if mono_width(&usage_fit, size).max(text_width_px(&usage_fit, size, false)) > usage_room {
        // Mono cells are wider than the proportional measure `fit_text` used: cut by cells.
        usage_fit = fit_mono_head(&usage_label, size, usage_room - 1.0);
    }
    let usage_color = if usage.over_budget || usage.percent >= 85 {
        yellow()
    } else {
        muted()
    };
    let usage_chip = row()
        .key("composer.context")
        .role("button")
        .label(tr_args(
            "chat.composer.context_usage",
            &[
                ("used", Arg::Usize(usage.used_tokens)),
                ("total", Arg::Usize(usage.window_tokens)),
                ("percent", Arg::Usize(usize::from(usage.percent))),
                ("kind", Arg::Str(&usage_kind)),
            ],
        ))
        .focusable(true)
        .size(Size::Fixed(usage_w), Size::Fixed(COMPOSER_FOOTER_CHIP_H))
        .padding(edges(6.0, 0.0, 6.0, 0.0))
        .radius(RADIUS_MD)
        .align(Align::Center)
        .fill(if is_hovered(state, "composer.context") {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .on_press(|s: &mut State| s.open_context_panel())
        .child(
            El::mono(usage_fit.clone(), size, usage_color).size(
                Size::Fixed(
                    (mono_width(&usage_fit, size).max(text_width_px(&usage_fit, size, false))
                        + 1.0)
                        .ceil(),
                ),
                Size::Fixed(16.0),
            ),
        );
    if let (Some(label), Some(tooltip)) = (provider_chip, provider_tooltip) {
        let fitted = fit_text(&label, size, (provider_w - icon - 8.0).max(20.0), false);
        let mut el = row()
            .key("composer.provider_headers")
            .role("status")
            .label(tooltip)
            .size(Size::Fixed(provider_w), Size::Fixed(COMPOSER_FOOTER_CHIP_H))
            .gap(4.0)
            .padding(edges(6.0, 0.0, 6.0, 0.0))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .fill(inline_code())
            .child(El::icon(icons::svg(AppIcon::Server), icon, dim()));
        el = el.child(El::text(fitted.clone(), size, dim()).size(
            Size::Fixed((text_width_px(&fitted, size, false) + 1.0).ceil()),
            Size::Fixed(16.0),
        ));
        line = line.child(el);
    }
    line = line.child(spacer()).child(usage_chip);
    line
}

/// Staged image chips above the composer field: name, size and a remove button.
fn composer_image_chips(state: &State, chat_w: f32) -> El {
    let images = state.pending_images();
    let inner_w = (chat_w - 24.0).max(80.0);
    let gap = 6.0;
    let chip_w = ((inner_w - gap * (images.len().saturating_sub(1) as f32))
        / images.len().max(1) as f32)
        .clamp(96.0, 190.0)
        .floor();
    let mut line = row()
        .key("composer.images")
        .role("list")
        .label(tr("chat.composer.attached_images"))
        .size(Size::Grow(1.0), Size::Fixed(crate::state::COMPOSER_CHIPS_H))
        .gap(gap)
        .align(Align::Center);
    for (index, image) in images.iter().enumerate() {
        let bytes = image.data.len() * 3 / 4;
        let size = if bytes >= 1024 * 1024 {
            tr_args(
                "chat.composer.image_mb",
                &[(
                    "size",
                    Arg::Str(&format!("{:.1}", bytes as f32 / (1024.0 * 1024.0))),
                )],
            )
        } else {
            let size = (bytes / 1024).max(1).to_string();
            tr_args("chat.composer.image_kb", &[("size", Arg::Str(&size))])
        };
        // Icon, name, optional size and remove button all sit inside the chip: icon 12, remove 20,
        // padding 8 and a 4px gap between neighbours; the size column drops out when tight.
        let show_size = chip_w >= 140.0;
        let fixed = 12.0 + 20.0 + 8.0 + 4.0 * 2.0 + if show_size { 36.0 + 4.0 } else { 0.0 };
        let name_w = (chip_w - fixed).max(16.0);
        let name = fit_text(&image.name, FS_TINY, name_w, false);
        let remove_key = format!("composer.image.remove.{index}");
        let hovered = is_hovered(state, &remove_key);
        let remove = row()
            .button(
                remove_key,
                tr_args(
                    "chat.composer.remove_image",
                    &[("name", Arg::Str(&image.name))],
                ),
            )
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .radius(10.0)
            .center()
            .fill(if hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| s.remove_pending_image(index))
            .child(El::text("×", FS_SMALL, dim()));
        line = line.child(
            row()
                .key(format!("composer.image.{index}"))
                .role("listitem")
                .label(tr_args(
                    "chat.composer.image_aria",
                    &[("name", Arg::Str(&image.name)), ("size", Arg::Str(&size))],
                ))
                .size(Size::Fixed(chip_w), Size::Fixed(28.0))
                .gap(4.0)
                .align(Align::Center)
                .padding(edges(6.0, 0.0, 2.0, 0.0))
                .fill(inline_code())
                .border(t().chat_inline_code_border, 1.0)
                .radius(RADIUS_MD)
                .child(El::icon(icons::svg(AppIcon::FileText), 12.0, muted()))
                .child(
                    El::text(name, FS_TINY, fg_text()).size(Size::Fixed(name_w), Size::Fixed(16.0)),
                )
                .child(if show_size {
                    El::text(size, FS_TINY, dim()).size(Size::Fixed(36.0), Size::Fixed(16.0))
                } else {
                    spacer().size(Size::Fixed(0.0), Size::Fixed(16.0))
                })
                .child(remove),
        );
    }
    line
}

/// Accessibility facts of the composer: draft value, caret/selection and placeholder.
fn composer_access(paint: &ComposerPaint) -> AccessInfo {
    let display = &paint.geometry.display;
    let caret = paint.caret.min(display.len());
    let (anchor, focus) = match &paint.selection {
        Some(selection) if selection.start < caret => (selection.start.min(display.len()), caret),
        Some(selection) => (selection.end.min(display.len()), caret),
        None => (caret, caret),
    };
    AccessInfo::default()
        .with_value(display.clone())
        .with_selection(anchor, focus)
        .with_multiline(true)
        .with_description(tr("chat.composer.placeholder"))
}

/// The text area: wrapped lines, selection, IME underline and caret, clipped to the field and
/// scrolled by `paint.scroll`. Positions come from the same `ComposerGeometry` the pointer
/// handlers hit-test with.
fn composer_field(state: &State, paint: &ComposerPaint) -> El {
    let geometry = &paint.geometry;
    let draft = state.composer().draft;
    let empty = draft.is_empty() && state.composer().preedit.is_empty();
    // `placeholder:text-chat-foreground-faint` / `text-chat-foreground-strong` (:366-367).
    let color = if empty {
        dim()
    } else {
        t().chat_foreground_strong
    };
    let x0 = 4.0_f32;
    let top = FIELD_PAD_Y;
    let mut field = row()
        .size(Size::Grow(1.0), Size::Fixed(geometry.field_h))
        .align(Align::Start)
        .clip();
    if empty {
        let placeholder = fit_text(
            &tr("chat.composer.placeholder"),
            FS_BODY,
            geometry.text_w,
            false,
        );
        field = field.child(
            El::text(placeholder, FS_BODY, color)
                .size(
                    Size::Fixed(geometry.text_w + 24.0),
                    Size::Fixed(COMPOSER_LINE_H),
                )
                .absolute(x0, top),
        );
    }
    let lines = &geometry.layout.lines;
    let first = (paint.scroll / COMPOSER_LINE_H).floor().max(0.0) as usize;
    let last = (((paint.scroll + geometry.viewport_h()) / COMPOSER_LINE_H).ceil() as usize)
        .min(lines.len());
    let measure = &composer_measure;
    let mentions = crate::state::mention_spans(&geometry.display);
    for (index, line) in lines.iter().enumerate().take(last).skip(first) {
        let y = top + index as f32 * COMPOSER_LINE_H - paint.scroll;
        if let Some(sel) = &paint.selection {
            let from = sel.start.max(line.start);
            let to = sel.end.min(line.end);
            let spans_break = sel.end > line.end && line.hard;
            if from < to || (spans_break && sel.start <= line.end) {
                let left = measure(&geometry.display[line.start..from.max(line.start)]);
                let right = measure(&geometry.display[line.start..to.max(from)])
                    + if spans_break { 6.0 } else { 0.0 };
                field = field.child(
                    row()
                        .size(
                            Size::Fixed((right - left).max(2.0)),
                            Size::Fixed(COMPOSER_LINE_H),
                        )
                        .fill(selection_fill())
                        .absolute(x0 + left, y),
                );
            }
        }
        if let Some(pre) = &paint.preedit {
            let from = pre.start.max(line.start);
            let to = pre.end.min(line.end);
            if from < to {
                let left = measure(&geometry.display[line.start..from]);
                let right = measure(&geometry.display[line.start..to]);
                field = field.child(
                    row()
                        .size(Size::Fixed(right - left), Size::Fixed(1.0))
                        .fill(color)
                        .absolute(x0 + left, y + COMPOSER_LINE_H - 3.0),
                );
            }
        }
        if !empty && line.end > line.start {
            let mut segments: Vec<(usize, usize, Option<usize>)> = Vec::new();
            let mut cursor = line.start;
            for (mention_index, &(start, end)) in mentions.iter().enumerate() {
                if end <= line.start {
                    continue;
                }
                if start >= line.end {
                    break;
                }
                let from = start.max(line.start);
                let to = end.min(line.end);
                if from > cursor {
                    segments.push((cursor, from, None));
                }
                if to > from {
                    segments.push((from, to, Some(mention_index)));
                }
                cursor = to.max(cursor);
            }
            if cursor < line.end {
                segments.push((cursor, line.end, None));
            }
            for (mention_index, &(start, end)) in mentions.iter().enumerate() {
                let from = start.max(line.start);
                let to = end.min(line.end);
                if from >= to {
                    continue;
                }
                let left = measure(&geometry.display[line.start..from]);
                let right = measure(&geometry.display[line.start..to]);
                field = field.child(
                    row()
                        .key(format!("composer.mention.{mention_index}.{index}"))
                        .role("mark")
                        .label(geometry.display[from..to].to_owned())
                        .size(
                            Size::Fixed((right - left + 4.0).max(2.0)),
                            Size::Fixed(COMPOSER_LINE_H - 2.0),
                        )
                        .fill(inline_code())
                        .border(t().chat_inline_code_border, 1.0)
                        .radius(crate::theme_tokens::RADIUS_SM)
                        .absolute(x0 + left - 2.0, y + 1.0),
                );
            }
            for (start, end, mention) in segments {
                let content = geometry.display[start..end].to_owned();
                let left = measure(&geometry.display[line.start..start]);
                let width = measure(&geometry.display[line.start..end]) - left;
                let seg_color = if mention.is_some() {
                    t().callout_note
                } else {
                    color
                };
                field = field.child(
                    El::text(content, FS_BODY, seg_color)
                        .size(
                            Size::Fixed((width + 2.0).max(2.0)),
                            Size::Fixed(COMPOSER_LINE_H),
                        )
                        .absolute(x0 + left, y),
                );
            }
        }
    }
    if paint.caret_visible {
        let line_index = geometry.layout.line_of(paint.caret);
        let line = lines[line_index];
        let caret_x =
            measure(&geometry.display[line.start..paint.caret.clamp(line.start, line.end)]);
        let y = top + line_index as f32 * COMPOSER_LINE_H - paint.scroll + 2.0;
        if y >= top - 2.0 && y + 16.0 <= top + geometry.viewport_h() + 2.0 {
            field = field.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(16.0))
                    .fill(fg_text())
                    .absolute(x0 + caret_x, y)
                    .blink(),
            );
        }
    }
    if geometry.max_scroll() > 0.0 {
        let track = geometry.viewport_h();
        let thumb = (track * track / geometry.content_h).clamp(24.0, track);
        let range = (track - thumb).max(0.0);
        let at = range * (paint.scroll / geometry.max_scroll());
        field = field.child(
            row()
                .size(Size::Fixed(5.0), Size::Fixed(thumb))
                .fill(crate::theme_tokens::fg_u8(70))
                .radius(2.5)
                .absolute((chat_w_inner(geometry) - 6.0).max(0.0), top + at),
        );
    }
    field
}

/// Inner width of the field row (card width minus its 12 + 7 padding).
fn chat_w_inner(geometry: &ComposerGeometry) -> f32 {
    geometry.text_w + 8.0
}

/// Widths of the mode, model and effort selectors: natural width, squeezed into `controls_w`
/// (model first, then effort, mode, and finally the model once more).
fn selector_widths(mode: &str, model: &str, effort: &str, controls_w: f32) -> (f32, f32, f32) {
    let mode_nat = (text_width_px(mode, FS_SMALL, false) + 28.0)
        .max(54.0)
        .ceil();
    let effort_nat = (text_width_px(effort, FS_SMALL, false) + 28.0)
        .max(50.0)
        .ceil();
    let model_nat = (text_width_px(model, FS_SMALL, false) + 28.0)
        .clamp(86.0, 240.0)
        .ceil();
    let mut mode_w = mode_nat;
    let mut effort_w = effort_nat;
    let mut model_w = model_nat;
    let mut overflow = (mode_w + model_w + effort_w - controls_w).ceil();
    if overflow > 0.0 {
        let take = overflow.min((model_w - 56.0).max(0.0));
        model_w -= take;
        overflow -= take;
    }
    if overflow > 0.0 {
        let take = overflow.min((effort_w - 44.0).max(0.0));
        effort_w -= take;
        overflow -= take;
    }
    if overflow > 0.0 {
        let take = overflow.min((mode_w - 44.0).max(0.0));
        mode_w -= take;
        overflow -= take;
    }
    if overflow > 0.0 {
        let take = overflow.min((model_w - 40.0).max(0.0));
        model_w -= take;
    }
    (mode_w, model_w, effort_w)
}

/// Microphone button: starts dictation when idle, finishes recording while recording and cancels
/// while transcribing.
fn mic_button(state: &State) -> El {
    let phase = state.dictation_phase();
    let active = phase != DictationPhase::Idle;
    let key = "ctrl.mic";
    let hovered = is_hovered(state, key);
    let tint = red();
    let fill = if active {
        Color::rgba(tint.r, tint.g, tint.b, if hovered { 48 } else { 32 })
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
        DictationPhase::Idle => tr("chat.composer.dictate"),
        DictationPhase::Recording => tr("chat.composer.dictation_stop"),
        DictationPhase::Transcribing => tr("chat.composer.dictation_cancel"),
    };
    let icon = if phase == DictationPhase::Recording {
        El::icon(icons::svg(AppIcon::Stop), 14.0, color)
    } else {
        El::icon(MIC_SVG, 16.0, color)
    };
    row()
        .key(key)
        .focusable(true)
        .size(Size::Fixed(MIC_BTN_PX), Size::Fixed(MIC_BTN_PX))
        .fill(fill)
        .border(if active { tint } else { Color::TRANSPARENT }, 1.0)
        .radius(16.0)
        .center()
        .on_press(|s: &mut State| s.toggle_dictation())
        .role("button")
        .label(label)
        .child(icon)
}

/// Recording and transcription status strip inside the composer control row: red dot, elapsed
/// clock, live input meter while recording, and a cancel button.
fn dictation_indicator(state: &State, bar_w: f32) -> El {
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
    let shown = fit_text(&status, FS_SMALL, text_w, false);
    let dot = row()
        .size(Size::Fixed(8.0), Size::Fixed(8.0))
        .fill(red())
        .radius(4.0);
    let mut bar = row()
        .key("ctrl.dictation")
        .role("status")
        .label(status.clone())
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_ROW_H_PX))
        .gap(8.0)
        .padding(edges(10.0, 0.0, 4.0, 0.0))
        .align(Align::Center)
        .fill(inline_code())
        .border(t().chat_inline_code_border, 1.0)
        .radius(RADIUS_MD)
        .child(dot)
        .child(El::text(shown.clone(), FS_SMALL, fg_text()).size(
            Size::Fixed(text_width_px(&shown, FS_SMALL, false).min(text_w) + 2.0),
            Size::Fixed(16.0),
        ));
    if recording {
        let level = state.dictation_level().clamp(0.0, 1.0);
        let meter_w = 54.0;
        let fill_w = (meter_w * level).round().max(2.0);
        let meter = row()
            .key("ctrl.dictation.meter")
            .role("progressbar")
            .label(status.clone())
            .size(Size::Fixed(meter_w), Size::Fixed(6.0))
            .fill(t().chat_inline_code_border)
            .radius(3.0)
            .align(Align::Start)
            .child(
                row()
                    .size(Size::Fixed(fill_w), Size::Fixed(6.0))
                    .fill(red())
                    .radius(3.0),
            );
        bar = bar.child(meter);
    }
    let cancel_hover = is_hovered(state, "ctrl.dictation.cancel");
    let cancel = row()
        .key("ctrl.dictation.cancel")
        .focusable(true)
        .role("button")
        .label(tr("chat.composer.dictation_cancel"))
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .radius(12.0)
        .center()
        .fill(if cancel_hover {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .on_press(|s: &mut State| s.cancel_dictation())
        .child(El::icon(icons::svg(AppIcon::Close), 12.0, muted()));
    bar.child(spacer()).child(cancel)
}

/// The round send button, which turns into Stop while a turn runs.
///
/// Composer action buttons: `size-8 rounded-full`;
/// Send is `composer-primary` (`bg-primary text-primary-foreground hover:bg-primary/90`), Stop is
/// `composer-secondary` (`bg-secondary text-secondary-foreground hover:bg-secondary/80`) with a
/// `size-3.5 fill-current` square, and a disabled button is `bg-foreground/12 text-muted-foreground`
/// with no border (measured flat `#373737` on the `#1e1e1e` card).
fn send_button(state: &State) -> El {
    let send_hovered = is_hovered(state, "ctrl.send");
    let surface = composer_fill();
    let empty = state.composer().draft.trim().is_empty() && state.pending_images().is_empty();
    let stops = state.busy() && empty;
    let (send_bg, send_color) = if stops {
        (
            if send_hovered {
                crate::theme_tokens::mix(t().secondary, surface, 80.0)
            } else {
                t().secondary
            },
            t().secondary_foreground,
        )
    } else if empty {
        (crate::theme_tokens::mix(fg_text(), surface, 12.0), muted())
    } else {
        (
            if send_hovered {
                crate::theme_tokens::mix(accent(), surface, 90.0)
            } else {
                accent()
            },
            accent_ink(),
        )
    };
    row()
        .key("ctrl.send")
        .focusable(true)
        .size(Size::Fixed(32.0), Size::Fixed(32.0))
        .fill(send_bg)
        .radius(16.0)
        .center()
        .on_press(|s: &mut State| {
            // `stops = isWorking && !hasDraft`: a typed draft sends while the agent works.
            if s.busy() && s.composer().draft.trim().is_empty() {
                s.stop();
            } else {
                s.submit_from_composer();
            }
        })
        .role("button")
        .label(if stops {
            tr("chat.composer.stop_agent")
        } else {
            tr("chat.composer.send")
        })
        .child(El::icon(
            icons::svg(if stops {
                AppIcon::Stop
            } else {
                AppIcon::ArrowUp
            }),
            if stops { 14.0 } else { 16.0 },
            send_color,
        ))
}
