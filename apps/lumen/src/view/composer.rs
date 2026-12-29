//! The chat composer: input field, access/mode selectors, send button and the workspace footer under it.

use crate::icons::{self, AppIcon};
use crate::state::{
    COMPOSER_FOOTER_CHIP_H, COMPOSER_FOOTER_H, COMPOSER_FOOTER_MT, COMPOSER_LINE_H,
    ComposerGeometry, ComposerPaint, DictationPhase, FIELD_PAD_Y, composer_measure,
};
use crate::theme_tokens::{SPACE_2XL, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::composer_chrome;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_text, fit_text, mono_width, text_width_px};
use crate::view::theme::{ALPHA_DIM, RADIUS_2XL, RADIUS_CARD, RADIUS_CHIP};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, accent, accent_ink, composer_border, composer_fill, dim,
    edges, fg_text, inline_code, muted, red, wash,
};
use crate::view::theme::{ICON_LG, ICON_MD, ICON_SM, ICON_XS, RADIUS_LG, RADIUS_XS};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{ghost_hover_fill, is_hovered, spacer};
use lumen_framework::AccessInfo;
use lumen_i18n::Arg;

/// Height of the whole composer row for a lane `chat_w` wide in a pane `body_h` tall: the field
/// grows with its text up to the field cap, then scrolls.
pub(super) fn composer_row_height(state: &State, chat_w: f32, body_h: f32) -> f32 {
    if composer_replaced(state) {
        return 0.0;
    }
    state.composer_geometry(chat_w, body_h).row_h()
}

/// A pending approval or question takes the composer's place until the user starts typing,
/// so the chat never shows two inputs.
pub(in crate::view) fn composer_replaced(state: &State) -> bool {
    !state.visible_approvals().is_empty()
        && state.composer().draft.is_empty()
        && state.pending_images().is_empty()
}

/// Selection highlight: the opaque primary wash with inverse foreground text (L-07/L-11).
pub(in crate::view) fn selection_fill() -> Color {
    t().primary
}

/// Foreground for text painted over [`selection_fill`].
pub(in crate::view) fn selection_ink() -> Color {
    t().primary_foreground
}

/// `NativeChatComposerField`: `p-1.5` + 1px border card, 32px control row, `gap-2` selectors.
const CARD_PAD_PX: f32 = 7.0;
/// Border 1 + `p-1.5` 6: the card edge to its controls.
const CARD_BORDER_PAD_PX: f32 = 7.0;
const CONTROL_ROW_H_PX: f32 = 32.0;
const CONTROLS_GAP_PX: f32 = SPACE_SM;
const SEND_BTN_PX: f32 = 32.0;
const MIC_BTN_PX: f32 = 32.0;
/// Workspace footer: 12px icon, `gap-1.5`, `px-3`.
const FOOTER_ICON_PX: f32 = 12.0;
const FOOTER_GAP_PX: f32 = SPACE_SM;
const FOOTER_PAD_X_PX: f32 = SPACE_XL;

pub(super) fn composer_row(state: &State, chat_w: f32, body_h: f32) -> El {
    let paint = state.composer_paint(chat_w, body_h);
    let card_h = paint.geometry.card_h();
    let banner_h = paint.geometry.banner_h;
    let field = composer_field(state, &paint);
    // A remote chat's label carries the effort chosen for its host's model.
    let effort = if state.active_remote_chat().is_some() {
        String::new()
    } else {
        lumen_i18n::tr_source(state.settings().effort.label())
    };
    let model_raw = state.model_label();
    // Border 1 + `p-1.5` 6 on each side.
    let inner_w = chat_w - 2.0 * CARD_BORDER_PAD_PX;
    let dictating = state.dictation_phase() != DictationPhase::Idle;
    let border = if is_hovered(state, "composer") {
        t().chat_focus_ring
    } else {
        composer_border()
    };
    // `NativeChatComposerField.tsx:352-353,375`: editor `px-2 py-1 min-h-12` (48px) over a `pt-0.5`
    // 32px control row, inside a `p-1.5` + 1px border card: 7 + field + 2 + 32 + 7. A usage-limit
    // banner joins the card's top edge inside the border.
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
        .padding(Edges::all(1.0))
        .gap(0.0)
        .on_press(|s: &mut State| {
            s.click_composer_field();
        });
    if let Some(banner) = composer_chrome::usage_banner(state, chat_w - 2.0) {
        card = card.child(banner);
    }
    if let Some(banner) = composer_chrome::goal_banner(state, chat_w) {
        card = card.child(banner);
    }
    let mut body = col()
        .size(
            Size::Fixed(chat_w - 2.0),
            Size::Fixed(card_h - 2.0 - banner_h),
        )
        .padding(Edges::all(CARD_PAD_PX - 1.0))
        .gap(SPACE_2XS);
    if !state.pending_images().is_empty() {
        // One px inside the body keeps the chip row on the even 8 px step from the card edge.
        body = body.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(crate::state::COMPOSER_CHIPS_H))
                .padding(edges(1.0, 0.0, 1.0, 0.0))
                .child(composer_image_chips(state, chat_w)),
        );
    }
    let mut controls = row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_ROW_H_PX))
        .gap(CONTROLS_GAP_PX)
        .align(Align::Center);
    if dictating {
        let bar_w = (inner_w - SEND_BTN_PX - MIC_BTN_PX - CONTROLS_GAP_PX * 3.0).max(120.0);
        controls = controls
            .child(dictation_indicator(state, bar_w))
            .child(mic_button(state))
            .child(send_button(state));
    } else {
        // Left: attach, the permission chip and the Plan / Goal chips (`gap-0.5`). Right: model
        // pill, context ring, mic and the draft mark (`gap-1.5`), then Send with its own `pl-1.5`.
        let right_fixed = composer_chrome::RING_BTN_PX
            + MIC_BTN_PX
            + SEND_BTN_PX
            + CONTROLS_GAP_PX * 3.0
            + CONTROLS_GAP_PX
            + composer_chrome::draft_mark_width(state);
        let base_left = composer_chrome::ICON_BTN_PX + 2.0 + composer_chrome::MODE_CHIP_PX;
        let chips_w = composer_chrome::chips_width(state);
        // Chips give way first when the pill would be squeezed (they are `priority 4`).
        let show_chips =
            chips_w > 0.0 && inner_w - base_left - chips_w - right_fixed - CONTROLS_GAP_PX >= 150.0;
        let left_w = base_left + if show_chips { chips_w } else { 0.0 };
        let pill_room = (inner_w - left_w - right_fixed - CONTROLS_GAP_PX).max(60.0);
        let mut left = row()
            .size(Size::Fixed(left_w), Size::Fixed(CONTROL_ROW_H_PX))
            .gap(SPACE_2XS)
            .align(Align::Center)
            .child(composer_chrome::attach_button(state))
            .child(composer_chrome::mode_chip(state));
        if show_chips {
            if let Some(chip) = composer_chrome::plan_chip(state) {
                left = left.child(chip);
            }
            if let Some(chip) = composer_chrome::goal_chip(state) {
                left = left.child(chip);
            }
        }
        controls = controls
            .child(left)
            .child(spacer())
            // A remote chat names the model of its host and chooses among them.
            .child(
                if state.active_remote_chat().is_some() || state.has_connection() {
                    composer_chrome::model_pill(state, &model_raw, &effort, pill_room)
                } else {
                    composer_chrome::connect_pill(state, pill_room)
                },
            )
            .child(composer_chrome::context_ring(state))
            .child(mic_button(state));
        if let Some(mark) = composer_chrome::draft_mark(state) {
            controls = controls.child(mark);
        }
        controls = controls.child(
            row()
                .size(
                    Size::Fixed(SEND_BTN_PX + CONTROLS_GAP_PX),
                    Size::Fixed(CONTROL_ROW_H_PX),
                )
                .padding(edges(CONTROLS_GAP_PX, 0.0, 0.0, 0.0))
                .align(Align::Center)
                .child(send_button(state)),
        );
    }
    let mut card = card.child(body.child(field).child(controls));
    if let Some(serial) = state.composer_glow() {
        card = card.child(composer_glow_overlay(
            serial,
            chat_w,
            card_h,
            crate::theme_tokens::COMPOSER_FIELD_RADIUS,
        ));
    }

    col()
        .size(Size::Grow(1.0), Size::Fixed(paint.geometry.row_h()))
        .padding(edges(0.0, SPACE_MD, 0.0, SPACE_2XL))
        .align(Align::Center)
        .gap(0.0)
        .child(card)
        .child(workspace_footer(state, chat_w))
}

/// The chat composer glow (`native-chat-composer-glow`): a 1px ring and a 16px halo for 2 s
/// ease-out, holding full through the first half and fading to nothing. The overlay's children
/// fade together on the flash clock.
fn composer_glow_overlay(serial: u64, width: f32, height: f32, radius: f32) -> El {
    let ring = t().ring;
    let halo = {
        let fg = t().chat_foreground;
        wash(fg, 89)
    };
    let layer = |inset: f32, border: f32, color: Color| {
        row()
            .size(
                Size::Fixed(width + 2.0 * inset),
                Size::Fixed(height + 2.0 * inset),
            )
            .absolute(-inset - 1.0, -inset - 1.0)
            .border(color, border)
            .radius(radius + inset)
    };
    col()
        .key(format!("composer.glow.{serial}"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(-1.0, -1.0)
        .flash(lumen_framework::Flash::composer_glow())
        .child(layer(0.0, 1.0, ring))
        .child(layer(3.0, 3.0, halo.alpha(22)))
        .child(layer(6.0, 4.0, halo.alpha(14)))
        .child(layer(10.0, 5.0, halo.alpha(8)))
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
    let branch = state.workspace_branch();
    let size = FS_TINY;
    let icon = FOOTER_ICON_PX;
    let gap = FOOTER_GAP_PX;
    let budget = (chat_w - 24.0).max(60.0);
    // Queued prompts are listed in the tray above the composer; the footer only marks a draft.
    let indicator = state
        .chat_draft_pending()
        .then(|| tr("chat.composer.draft"));
    let indicator_w = if indicator.is_some() {
        (budget * 0.4).clamp(96.0, 200.0).floor()
    } else {
        0.0
    };
    let provider_chip = state.provider_headers_chip();
    let provider_tooltip = state.provider_headers_tooltip();
    let provider_w = provider_chip.as_ref().map_or(0.0, |label| {
        (icon + 4.0 + text_width_px(label, size, false) + 12.0)
            .ceil()
            .min(120.0)
    });
    let chips_budget = (budget
        - indicator_w
        - if indicator.is_some() { gap } else { 0.0 }
        - if provider_chip.is_some() {
            provider_w + gap
        } else {
            0.0
        }
        - gap)
        .max(40.0);
    // Chips `(icon, label, key, mono)`; folder, then branch (host chip only for remote hosts).
    let mut chips: Vec<FooterChip> = Vec::new();
    // A remote chat shows the host and its folder there; the local ones do not apply.
    let remote = state.active_remote_chat();
    let (folder, folder_value) = match remote {
        Some(chat) => (
            chat.workspace
                .rsplit(['/', '\\'])
                .find(|part| !part.is_empty())
                .unwrap_or(&chat.workspace)
                .to_owned(),
            chat.workspace.clone(),
        ),
        None => (folder.clone(), folder),
    };
    if let Some(chat) = remote {
        chips.push((
            AppIcon::Server,
            tr_args(
                "terminal_browser.remote.footer",
                &[("host", Arg::Str(&chat.label))],
            ),
            Some(("composer.footer.host", chat.host.host.clone())),
            false,
        ));
    }
    chips.push((
        AppIcon::Folder,
        folder,
        Some(("composer.footer.folder", folder_value)),
        false,
    ));
    if let Some(label) = branch.filter(|_| remote.is_none()) {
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
            .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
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
        let fitted = if mono {
            fit_mono_text(&label, size, (width - icon - 4.0 + 2.0).max(24.0))
        } else {
            fit_text(&label, size, (width - icon - 4.0 + 2.0).max(24.0), false)
        };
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
            .gap(SPACE_XS)
            .align(Align::Center)
            // A chip that copies says so under the pointer: it is not a picker.
            .child(El::icon(
                icons::svg(
                    if copy.as_ref().is_some_and(|(key, _)| is_hovered(state, key)) {
                        AppIcon::Copy
                    } else {
                        glyph
                    },
                ),
                icon,
                dim(),
            ))
            .child(text);
        if let Some((key, value)) = copy {
            let hovered = is_hovered(state, key);
            el = crate::view::widgets::press::Pressable::new(
                key,
                tr_args("chat.composer.copy", &[("value", Arg::Str(&value))]),
            )
            .frame(el)
            .radius(RADIUS_MD)
            .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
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
    if let (Some(label), Some(tooltip)) = (provider_chip, provider_tooltip) {
        let fitted = fit_text(&label, size, (provider_w - icon - 8.0).max(20.0), false);
        let mut el = row()
            .key("composer.provider_headers")
            .role("status")
            .label(tooltip)
            .size(Size::Fixed(provider_w), Size::Fixed(COMPOSER_FOOTER_CHIP_H))
            .gap(SPACE_XS)
            .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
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
    line
}

/// Staged image chips above the composer field: name, size and a remove button.
fn composer_image_chips(state: &State, chat_w: f32) -> El {
    let images = state.pending_images();
    let inner_w = (chat_w - 16.0).max(80.0);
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
        let size_w = if show_size {
            text_width_px(&size, FS_TINY, false) + 1.0
        } else {
            0.0
        };
        let fixed = 12.0 + 24.0 + 8.0 + 4.0 * 2.0 + if show_size { size_w + 4.0 } else { 0.0 };
        let name_w = (chip_w - fixed).max(16.0);
        let name = fit_text(&image.name, FS_TINY, name_w, false);
        // The chip hugs its content; `chip_w` is only the most it may take.
        let name_w = (text_width_px(&name, FS_TINY, false) + 1.0).min(name_w);
        let chip_w = fixed + name_w;
        let remove_key = format!("composer.image.remove.{index}");
        let remove = crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &remove_key,
                &tr_args(
                    "chat.composer.remove_image",
                    &[("name", Arg::Str(&image.name))],
                ),
                icons::svg(AppIcon::Close),
            )
            .icon_size(ICON_XS)
            .ink(dim())
            .radius(RADIUS_LG),
            move |s: &mut State| s.remove_pending_image(index),
        );
        line = line.child(
            row()
                .key(format!("composer.image.{index}"))
                .role("listitem")
                .focusable(true)
                .label(tr_args(
                    "chat.composer.image_aria",
                    &[("name", Arg::Str(&image.name)), ("size", Arg::Str(&size))],
                ))
                .size(Size::Fixed(chip_w), Size::Fixed(28.0))
                .gap(SPACE_XS)
                .align(Align::Center)
                .padding(edges(SPACE_SM, 0.0, SPACE_2XS, 0.0))
                .fill(inline_code())
                .border(t().chat_inline_code_border, 1.0)
                .radius(RADIUS_MD)
                .on_press(move |s: &mut State| s.open_pending_image(index))
                .hover_wash(state)
                .child(El::icon(icons::svg(AppIcon::FileText), ICON_SM, muted()))
                .child(
                    El::text(name, FS_TINY, fg_text()).size(Size::Fixed(name_w), Size::Fixed(16.0)),
                )
                .child(if show_size {
                    El::text(size, FS_TINY, dim()).size(Size::Fixed(size_w), Size::Fixed(16.0))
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
    // Editor `px-2` inside the card's 7 px edge.
    let x0 = 8.0_f32;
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
                let seg_color = if mention.is_some() {
                    t().callout_note
                } else {
                    color
                };
                let mut parts: Vec<(usize, usize, Color)> = Vec::new();
                if let Some(sel) = paint.selection.as_ref()
                    && sel.start < end
                    && sel.end > start
                {
                    let from = sel.start.clamp(start, end);
                    let to = sel.end.clamp(start, end);
                    if from > start {
                        parts.push((start, from, seg_color));
                    }
                    if to > from {
                        parts.push((from, to, selection_ink()));
                    }
                    if end > to {
                        parts.push((to, end, seg_color));
                    }
                } else {
                    parts.push((start, end, seg_color));
                }
                for (part_start, part_end, color) in parts {
                    let content = geometry.display[part_start..part_end].to_owned();
                    let left = measure(&geometry.display[line.start..part_start]);
                    let width = measure(&geometry.display[line.start..part_end]) - left;
                    field = field.child(
                        El::text(content, FS_BODY, color)
                            .size(
                                Size::Fixed((width + 2.0).max(2.0)),
                                Size::Fixed(COMPOSER_LINE_H),
                            )
                            .absolute(x0 + left, y),
                    );
                }
            }
        }
    }
    if paint.caret_visible {
        let line_index = geometry.layout.line_of(paint.caret);
        let line = lines[line_index];
        let caret_x =
            measure(&geometry.display[line.start..paint.caret.clamp(line.start, line.end)]);
        let y = top + line_index as f32 * COMPOSER_LINE_H - paint.scroll + 2.0;
        // At the start of a line the caret stands left of the first glyph, not on its ink.
        let lead = if paint.caret == line.start { 1.5 } else { 0.0 };
        if y >= top - 2.0 && y + 16.0 <= top + geometry.viewport_h() + 2.0 {
            field = field.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(16.0))
                    .fill(fg_text())
                    .absolute(((x0 + caret_x - lead) * 2.0).round() / 2.0, y)
                    .blink(),
            );
        }
    }
    if geometry.max_scroll() > 0.0 {
        let track = geometry.viewport_h();
        let thumb = (track * track / geometry.content_h)
            .clamp(24.0, track)
            .round();
        let range = (track - thumb).max(0.0);
        let at = (range * (paint.scroll / geometry.max_scroll())).round();
        field = field.child(
            row()
                .size(Size::Fixed(5.0), Size::Fixed(thumb))
                .fill(crate::theme_tokens::fg_u8(ALPHA_DIM))
                .radius(RADIUS_CHIP)
                .absolute((chat_w_inner(geometry) - 6.0).max(0.0), top + at),
        );
    }
    field
}

/// Inner width of the field row (card width minus its 7 + 7 edge).
fn chat_w_inner(geometry: &ComposerGeometry) -> f32 {
    geometry.text_w + 16.0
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
        wash(tint, if hovered { 48 } else { 32 })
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
        El::icon(icons::svg(AppIcon::Stop), ICON_MD, color)
    } else {
        El::icon(composer_chrome::MIC, ICON_LG, color)
    };
    row()
        .key(key)
        .focusable(true)
        .size(Size::Fixed(MIC_BTN_PX), Size::Fixed(MIC_BTN_PX))
        .fill(fill)
        .border(if active { tint } else { Color::TRANSPARENT }, 1.0)
        .radius(RADIUS_2XL)
        .center()
        .on_press(|s: &mut State| s.toggle_composer_dictation())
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
    let partial = state
        .dictation_partial()
        .map(partial_tail)
        .filter(|text| !text.is_empty());
    let caption = partial.clone().unwrap_or_else(|| status.clone());
    let aria = match &partial {
        Some(text) => format!("{status} · {text}"), // i18n-ignore
        None => status.clone(),
    };
    let shown = fit_text(&caption, FS_SMALL, text_w, false);
    let dot = row()
        .size(Size::Fixed(8.0), Size::Fixed(8.0))
        .fill(red())
        .radius(RADIUS_XS);
    let mut bar = row()
        .key("ctrl.dictation")
        .role("status")
        .label(aria)
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_ROW_H_PX))
        .gap(SPACE_MD)
        .padding(edges(SPACE_LG, 0.0, SPACE_XS, 0.0))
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
            .label(status)
            .access(AccessInfo::default().with_numeric(f64::from(level), 0.0, 1.0, 0.01))
            .size(Size::Fixed(meter_w), Size::Fixed(6.0))
            .fill(t().chat_inline_code_border)
            .radius(RADIUS_CHIP)
            .align(Align::Start)
            .child(
                row()
                    .size(Size::Fixed(fill_w), Size::Fixed(6.0))
                    .fill(red())
                    .radius(RADIUS_CHIP),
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
        .radius(RADIUS_CARD)
        .center()
        .fill(if cancel_hover {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .on_press(|s: &mut State| s.cancel_dictation())
        .child(El::icon(icons::svg(AppIcon::Close), ICON_SM, muted()));
    bar.child(spacer()).child(cancel)
}

/// The newest words of a live partial transcript: one line, at most 64 characters.
fn partial_tail(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= 64 {
        return flat;
    }
    let tail: String = flat
        .chars()
        .rev()
        .take(64)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    match tail.split_once(' ') {
        Some((_, rest)) if !rest.is_empty() => format!("…{rest}"), // i18n-ignore
        _ => format!("…{tail}"),                                   // i18n-ignore
    }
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
    // Stop belongs to the chat whose turn it is: elsewhere the button queues.
    let stops = state.turn_is_here() && empty;
    let send_disabled = empty && !stops;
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
    let label = if send_disabled {
        tr("chat_agents.send.blocked")
    } else if stops {
        tr("chat.composer.stop_agent")
    } else if state.enter_queues() {
        tr("chat.composer.queue")
    } else {
        tr("chat.composer.send")
    };
    let mut button = row()
        .key("ctrl.send")
        .focusable(!send_disabled)
        .access(AccessInfo::default().with_disabled(send_disabled))
        .size(Size::Fixed(32.0), Size::Fixed(32.0))
        .fill(send_bg)
        .radius(RADIUS_2XL)
        .center()
        .role("button")
        .label(label);
    if !send_disabled {
        button = button.on_press(|s: &mut State| {
            // `stops = isWorking && !hasDraft`: a typed draft sends while the agent works.
            if s.turn_is_here() && s.composer().draft.trim().is_empty() {
                s.stop();
            } else {
                s.submit_from_composer();
            }
        });
    }
    button.child(if stops {
        El::icon(icons::svg(AppIcon::Stop), ICON_MD, send_color)
    } else if state.enter_queues() {
        // A draft typed while a turn runs queues behind it (Cmd+Enter steers).
        El::icon(composer_chrome::LIST_END, ICON_LG, send_color)
    } else {
        El::icon(icons::svg(AppIcon::ArrowUp), ICON_LG, send_color)
    })
}
