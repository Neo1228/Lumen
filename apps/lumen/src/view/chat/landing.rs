//! The no-project landing: logo, a nudge to add a project, one primary button and the shortcut
//! sheet.
//!
//! It sits where the empty-chat intro would, so it never blocks the composer: it shows only
//! while no project exists and the chat has no messages.

use crate::icons::AppIcon;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XL, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px_weight, wrap_to_width};
use crate::view::theme::{
    ALPHA_FAINT, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_DISPLAY, FS_SMALL, ICON_LG, ICON_SM,
    LINE_H_BODY, LINE_H_DISPLAY, LINE_H_SMALL, RADIUS_MD, divider, fg_text, muted, reading_height,
    reading_line, wash, yellow,
};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::fixed_label;
use crate::view::widgets::keys::{KeyStyle, key_cap};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#, // i18n-ignore
            $body,
            "</svg>" // i18n-ignore
        )
    };
}

/// lucide `triangle-alert`.
const TRIANGLE_ALERT: &str = lucide!(
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
/// lucide `external-link`.
const EXTERNAL_LINK: &str = lucide!(
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
);

const LOGO: f32 = 80.0; // token-ignore: the logo
/// Below this window height the full landing does not fit above the composer.
const SHORT_VIEWPORT_H: f32 = 700.0;
const GAP: f32 = SPACE_XL;
const BUTTON_H: f32 = CONTROL_LARGE;
const KEYCAP_H: f32 = CONTROL_COMPACT;
const SHEET_W: f32 = 320.0;

/// True when the landing replaces the empty-chat intro: no project in the workspace list, with no
/// filter or search hiding one.
pub(in crate::view) fn wanted(state: &State) -> bool {
    if !state.input().search.trim().is_empty() {
        return false;
    }
    let view = state.workspace_list_view();
    !view.scanning && view.view == crate::state::ViewFilter::Active && no_project(state)
}

/// No project at all: none listed, asleep or archived.
pub(in crate::view) fn no_project(state: &State) -> bool {
    let view = state.workspace_list_view();
    view.groups.is_empty() && view.sleeping == 0 && view.archived == 0
}

/// The landing as a transcript item: its height and the element, `width` wide.
pub(in crate::view) fn no_project_landing(state: &State, width: f32) -> (f32, El) {
    let content_w = (width - 48.0).clamp(120.0, 512.0);
    // A short window drops the mark and the shortcut sheet, so the block fits instead of being
    // cut off under the tab strip.
    let short = state.panels().viewport.1 < SHORT_VIEWPORT_H;
    let mut items: Vec<(f32, El)> = vec![(40.0, wordmark())];
    if !short {
        items.insert(0, (LOGO, logo_tile()));
    }
    if !state.git_installed() {
        items.push(git_banner(content_w.min(384.0)));
    }
    for line in wrap_to_width(
        &tr("sidebar_home.landing.add_hint"),
        FS_BODY,
        content_w,
        false,
    ) {
        items.push((20.0, centered(&line, FS_BODY, muted(), 20.0, content_w)));
    }
    items.push(buttons_row(state, content_w));
    let chat_hint = tr("sidebar_home.landing.chat_hint");
    let hint_lines = wrap_to_width(&chat_hint, FS_SMALL, content_w, false);
    let hint_h = reading_line(FS_SMALL, hint_lines.len());
    for line in hint_lines {
        items.push((
            hint_h,
            centered(&line, FS_SMALL, muted(), hint_h, content_w),
        ));
    }
    let sheet = if short {
        None
    } else {
        shortcut_sheet(state, content_w.min(SHEET_W))
    };
    let mut total = 0.0;
    let mut column = col()
        .key("home.landing")
        .size(Size::Grow(1.0), Size::Auto)
        .align(Align::Center)
        .gap(GAP);
    for (height, el) in items {
        total += height + GAP;
        column = column.child(el);
    }
    if let Some((height, el)) = sheet {
        // 24px after the column's 16px gap.
        column = column
            .child(row().size(Size::Fixed(1.0), Size::Fixed(8.0)))
            .child(el);
        total += 8.0 + GAP + height;
    }
    let content_h = (total - GAP).max(0.0);
    // Roughly centre the block in the transcript: the window minus the header, composer and
    // status bar (about 270 px), never closer than 16 px to the top.
    let free = state.panels().viewport.1 - 270.0 - content_h;
    let top = ((free / 8.0).floor() * 4.0).clamp(16.0, 160.0);
    let height = content_h + top + 16.0;
    (
        height,
        col()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .padding(Edges {
                left: 0.0,
                top,
                right: 0.0,
                bottom: 16.0,
            })
            .align(Align::Center)
            .child(column),
    )
}

/// The wordmark: the display step, the largest of the type scale.
fn wordmark() -> El {
    let label = tr("sidebar_home.landing.wordmark");
    let width = text_width_px_weight(&label, FS_DISPLAY, FontWeight::Bold) + 1.0;
    El::text(label, FS_DISPLAY, fg_text())
        .bold()
        .key("home.landing.wordmark")
        .size(Size::Fixed(width), Size::Fixed(LINE_H_DISPLAY))
}

fn centered(text: &str, size: f32, color: Color, height: f32, width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .center()
        .child(fixed_label(
            &fit_text(text, size, (width - 2.0).max(24.0), false),
            size,
            color,
            height,
        ))
}

/// The product mark (`assets/lumen-logo.svg`), tinted for the theme.
fn logo_tile() -> El {
    const MARK: &str = include_str!("../../../../../assets/lumen-logo.svg");
    row()
        .key("home.landing.logo")
        .role("img")
        .label(tr("sidebar_home.landing.logo_label"))
        .size(Size::Fixed(LOGO), Size::Fixed(LOGO))
        .center()
        .child(El::icon(MARK, LOGO, fg_text()))
}

fn git_banner(width: f32) -> (f32, El) {
    let inner = width - 24.0 - 16.0 - 12.0;
    let title = tr("sidebar_home.landing.git_missing");
    let desc_lines = wrap_to_width(
        &tr("sidebar_home.landing.git_missing_desc"),
        FS_SMALL,
        inner,
        false,
    );
    let link = tr("sidebar_home.landing.install_git");
    let desc_h = reading_height(FS_SMALL, desc_lines.len());
    let height = 2.0 * SPACE_LG + 2.0 * (LINE_H_SMALL + SPACE_XS) + desc_h;
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(height - 24.0))
        .gap(SPACE_XS)
        .child(
            El::text(fit_text(&title, FS_SMALL, inner, true), FS_SMALL, fg_text())
                .medium()
                .size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL)),
        );
    let mut desc = col().size(Size::Fixed(inner), Size::Fixed(desc_h));
    let line_h = reading_line(FS_SMALL, desc_lines.len());
    for line in &desc_lines {
        desc = desc.child(fixed_label(line, FS_SMALL, muted(), line_h));
    }
    text = text.child(desc);
    let link_w = text_width_px_weight(&link, FS_SMALL, FontWeight::Medium);
    text = text.child(
        crate::view::widgets::press::Pressable::new("home.landing.install_git", link.clone())
            .frame(row())
            .size(
                Size::Fixed(link_w + 4.0 + 12.0 + 2.0),
                Size::Fixed(LINE_H_SMALL),
            )
            .gap(SPACE_XS)
            .align(Align::Center)
            .on_press(|s: &mut State| s.open_git_download_page())
            .child(
                El::text(link, FS_SMALL, t().accent)
                    .medium()
                    .size(Size::Fixed(link_w + 1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::icon(EXTERNAL_LINK, ICON_SM, t().accent)),
    );
    (
        height,
        row()
            .key("home.landing.git_missing")
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(fg_u8(ALPHA_FAINT))
            .border(divider(), 1.0)
            .radius(RADIUS_MD)
            .padding(Edges::all(SPACE_LG))
            .gap(SPACE_LG)
            .child(
                col()
                    .size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL))
                    .padding(Edges {
                        left: 0.0,
                        top: 2.0,
                        right: 0.0,
                        bottom: 0.0,
                    })
                    .child(El::icon(TRIANGLE_ALERT, ICON_LG, wash(yellow(), 180))),
            )
            .child(text),
    )
}

/// One landing button from the shared kit, and its width.
fn landing_action(
    state: &State,
    (key, label, icon): (&str, &str, AppIcon),
    variant: ButtonVariant,
    max_w: f32,
    press: fn(&mut State),
) -> (f32, El) {
    // Padding and an icon slot around the label.
    let label = fit_text(
        label,
        ButtonSize::Md32.font(),
        (max_w - 44.0).max(24.0),
        true,
    );
    let width = (text_width_px_weight(&label, ButtonSize::Md32.font(), FontWeight::Medium) + 43.0)
        .ceil()
        .min(max_w);
    let spec = ButtonSpec::new(key, &label)
        .variant(variant)
        .size(ButtonSize::Md32)
        .icon(icon)
        .width(width);
    (width, Button::new(spec).on_press(press).build(state))
}

/// The actions of the fresh home, one of them primary: open the launch folder when it can be a
/// project, else add one.
fn buttons_row(state: &State, width: f32) -> (f32, El) {
    let mut buttons = Vec::new();
    if let Some(name) = state.launch_folder_name() {
        let name = fit_text(
            &name,
            ButtonSize::Md32.font(),
            (width * 0.4).max(40.0),
            false,
        );
        let open = tr_args(
            "sidebar_home.landing.open_folder",
            &[("name", Arg::Str(&name))],
        );
        buttons.push(landing_action(
            state,
            ("home.landing.open_folder", &open, AppIcon::FolderOpen),
            ButtonVariant::Primary,
            width,
            State::open_launch_folder,
        ));
    }
    let add_variant = if buttons.is_empty() {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };
    buttons.push(landing_action(
        state,
        (
            "home.landing.add_project",
            &tr("sidebar_home.landing.add_project"),
            AppIcon::Plus,
        ),
        add_variant,
        width,
        State::open_add_repo,
    ));
    let count = buttons.len() as f32;
    let row_w = buttons.iter().map(|(w, _)| w).sum::<f32>() + SPACE_MD * (count - 1.0);
    let buttons = buttons.into_iter().map(|(_, button)| button);
    if row_w <= width {
        return (
            BUTTON_H,
            row()
                .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
                .gap(SPACE_MD)
                .justify(Justify::Center)
                .children(buttons),
        );
    }
    let height = count * BUTTON_H + SPACE_MD * (count - 1.0);
    (
        height,
        col()
            .size(Size::Fixed(width), Size::Fixed(height))
            .gap(SPACE_MD)
            .align(Align::Center)
            .children(buttons),
    )
}

/// Keycap labels of a chord: one cap per glyph on macOS (`⌘⇧↑`), one per `+` part elsewhere.
pub(in crate::view) fn chord_keys(label: &str) -> Vec<String> {
    if label.contains('+') && label.chars().any(|c| c.is_ascii_alphanumeric()) {
        label
            .split('+')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        label
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_string())
            .collect()
    }
}

fn shortcut_sheet(state: &State, width: f32) -> Option<(f32, El)> {
    // Workspace chords mean nothing on the landing, there being no project yet; nor does "new
    // session" on an empty one.
    let entries = [("palette.commands", "sidebar_home.landing.palette")];
    let stacked = width < 220.0;
    let row_h = if stacked {
        KEYCAP_H * 2.0 + 4.0
    } else {
        KEYCAP_H
    };
    let mut rows: Vec<El> = Vec::new();
    for (action, label_id) in entries {
        let chord = state.shortcut_label(action);
        if chord.is_empty() {
            continue;
        }
        let keys = chord_keys(&chord);
        let built: Vec<(f32, El)> = keys
            .iter()
            .map(|key| {
                (
                    KeyStyle::landing().width(key),
                    key_cap(key, KeyStyle::landing()),
                )
            })
            .collect();
        let caps_w = built.iter().map(|(w, _)| w).sum::<f32>() + 4.0 * (built.len() as f32 - 1.0);
        let mut caps = row()
            .size(Size::Fixed(caps_w), Size::Fixed(KEYCAP_H))
            .gap(SPACE_XS)
            .align(Align::Center);
        for (_, cap) in built {
            caps = caps.child(cap);
        }
        let label = fit_text(
            &tr(label_id),
            FS_BODY,
            if stacked {
                (width - 2.0).max(24.0)
            } else {
                (width - caps_w - 12.0).max(40.0)
            },
            false,
        );
        if stacked {
            rows.push(
                col()
                    .size(Size::Fixed(width), Size::Fixed(row_h))
                    .gap(SPACE_XS)
                    .align(Align::Start)
                    .child(fixed_label(&label, FS_BODY, muted(), LINE_H_BODY))
                    .child(caps),
            );
        } else {
            rows.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(row_h))
                    .gap(SPACE_LG)
                    .align(Align::Center)
                    .child(fixed_label(&label, FS_BODY, muted(), LINE_H_BODY))
                    .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
                    .child(caps),
            );
        }
    }
    if rows.is_empty() {
        return None;
    }
    let height = rows.len() as f32 * row_h + (rows.len() as f32 - 1.0) * 8.0;
    let mut sheet = col()
        .key("home.landing.shortcuts")
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(SPACE_MD);
    for row_el in rows {
        sheet = sheet.child(row_el);
    }
    Some((height, sheet))
}

#[cfg(test)]
mod tests {
    use super::chord_keys;

    #[test]
    fn chords_split_into_keycaps() {
        for (label, keys) in [
            ("⌘⇧↑", vec!["⌘", "⇧", "↑"]),
            ("⌘K", vec!["⌘", "K"]),
            ("Ctrl+Shift+Up", vec!["Ctrl", "Shift", "Up"]),
            ("Ctrl+K", vec!["Ctrl", "K"]),
            ("", vec![]),
        ] {
            assert_eq!(chord_keys(label), keys, "{label}");
        }
    }
}
