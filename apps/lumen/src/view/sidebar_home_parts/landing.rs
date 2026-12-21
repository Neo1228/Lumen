//! The no-project landing: logo, a nudge to add a project, two buttons and the shortcut sheet.
//!
//! It sits where the empty-chat intro would, so it never blocks the composer: it shows only
//! while no project exists and the chat has no messages.

use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px_weight, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, RADIUS_MD, divider, fg_text, muted, yellow,
};
use crate::view::widgets::{fixed_label, is_hovered};

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#, // i18n-ignore
            $body,
            "</svg>" // i18n-ignore
        )
    };
}

/// lucide `folder-plus`.
const FOLDER_PLUS: &str = lucide!(
    r#"<path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);
/// lucide `git-branch-plus`.
const GIT_BRANCH_PLUS: &str = lucide!(
    r#"<path d="M6 3v12"/><path d="M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6z"/><path d="M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6z"/><path d="M15 6a9 9 0 0 0-9 9"/><path d="M18 15v6"/><path d="M21 18h-6"/>"#
);
/// lucide `triangle-alert`.
const TRIANGLE_ALERT: &str = lucide!(
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
/// lucide `external-link`.
const EXTERNAL_LINK: &str = lucide!(
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
);

const LOGO: f32 = 80.0;
const GAP: f32 = 16.0;
const BUTTON_H: f32 = 38.0;
const KEYCAP_H: f32 = 22.0;
const SHEET_W: f32 = 320.0;

/// True when the landing replaces the empty-chat intro: no project in the workspace list, with no
/// filter or search hiding one.
pub(in crate::view) fn wanted(state: &State) -> bool {
    if !state.input().search.trim().is_empty() {
        return false;
    }
    let view = state.workspace_list_view();
    !view.scanning
        && view.view == crate::state::ViewFilter::Active
        && view.groups.is_empty()
        && view.sleeping == 0
        && view.archived == 0
}

/// The landing as a transcript item: its height and the element, `width` wide.
pub(in crate::view) fn no_project_landing(state: &State, width: f32) -> (f32, El) {
    let content_w = (width - 48.0).clamp(120.0, 512.0);
    let mut items: Vec<(f32, El)> = vec![(LOGO, logo_tile()), (40.0, wordmark())];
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
    for line in wrap_to_width(&chat_hint, FS_CAPTION, content_w, false) {
        items.push((16.0, centered(&line, FS_CAPTION, muted(), 16.0, content_w)));
    }
    let sheet = shortcut_sheet(state, content_w.min(SHEET_W));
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
        // `mt-6` after the 16px flex gap.
        column = column
            .child(row().size(Size::Fixed(1.0), Size::Fixed(8.0)))
            .child(el);
        total += 8.0 + GAP + height;
    }
    let content_h = (total - GAP).max(0.0);
    // Roughly centre the block in the transcript: the window minus the header, composer and
    // status bar (about 270 px), never closer than 16 px to the top.
    let free = state.panels().viewport.1 - 270.0 - content_h;
    let top = (free / 2.0).clamp(16.0, 160.0);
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

/// The wordmark: bold 28 px (the largest type-scale step below the reference's 36 px, which the
/// fit audit does not allow) on a 40 px line.
fn wordmark() -> El {
    let label = tr("sidebar_home.landing.wordmark");
    let width = text_width_px_weight(&label, 28.0, lumen_framework::FontWeight::Bold) + 1.0;
    El::text(label, 28.0, fg_text())
        .bold()
        .key("home.landing.wordmark")
        .size(Size::Fixed(width), Size::Fixed(40.0))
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

/// The product mark on its rounded tile (the `assets/lumen-mark.svg` shapes at 80 px).
fn logo_tile() -> El {
    let tile = Color::rgb(0x16, 0x10, 0x30);
    let beam_v = Color::rgb(0xf4, 0xfc, 0xff);
    let beam_h = Color::rgb(0x8a, 0xe4, 0xff);
    let spark = Color::rgb(0x46, 0xcf, 0xff);
    // The 64-unit mark scaled by 1.25 and snapped to whole pixels.
    let bar = |x: f32, y: f32, w: f32, h: f32, radius: f32, fill: Color| {
        row()
            .size(Size::Fixed(w), Size::Fixed(h))
            .radius(radius)
            .fill(fill)
            .absolute(x, y)
    };
    row()
        .key("home.landing.logo")
        .role("img")
        .label(tr("sidebar_home.landing.logo_label"))
        .size(Size::Fixed(LOGO), Size::Fixed(LOGO))
        .radius(16.0)
        .fill(tile)
        .border(divider(), 1.0)
        .child(bar(16.0, 21.0, 12.0, 38.0, 6.0, beam_v))
        .child(bar(16.0, 48.0, 33.0, 12.0, 6.0, beam_h))
        .child(bar(55.0, 50.0, 8.0, 8.0, 2.0, spark))
}

fn git_banner(width: f32) -> (f32, El) {
    let inner = width - 24.0 - 16.0 - 12.0;
    let title = tr("sidebar_home.landing.git_missing");
    let desc_lines = wrap_to_width(
        &tr("sidebar_home.landing.git_missing_desc"),
        FS_CAPTION + 0.0,
        inner,
        false,
    );
    let link = tr("sidebar_home.landing.install_git");
    let height = 24.0 + 18.0 + 2.0 + (16.0 + 2.0) * desc_lines.len() as f32 + 2.0 + 16.0 + 2.0;
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(height - 24.0))
        .gap(2.0)
        .child(
            El::text(fit_text(&title, FS_SMALL, inner, true), FS_SMALL, fg_text())
                .medium()
                .size(Size::Fixed(inner), Size::Fixed(18.0)),
        );
    for line in &desc_lines {
        text = text.child(fixed_label(line, FS_CAPTION, muted(), 16.0));
    }
    let link_w = text_width_px_weight(&link, FS_CAPTION, lumen_framework::FontWeight::Medium);
    text = text
        .child(row().size(Size::Fixed(1.0), Size::Fixed(2.0)))
        .child(
            row()
                .button("home.landing.install_git", link.clone())
                .size(Size::Fixed(link_w + 4.0 + 12.0 + 2.0), Size::Fixed(16.0))
                .gap(4.0)
                .align(Align::Center)
                .on_press(|s: &mut State| s.open_git_download_page())
                .child(
                    El::text(link, FS_CAPTION, t().primary)
                        .medium()
                        .size(Size::Fixed(link_w + 1.0), Size::Fixed(16.0)),
                )
                .child(El::icon(EXTERNAL_LINK, 12.0, t().primary)),
        );
    (
        height,
        row()
            .key("home.landing.git_missing")
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(fg_u8(10))
            .border(divider(), 1.0)
            .radius(8.0)
            .padding(Edges::all(12.0))
            .gap(12.0)
            .child(
                col()
                    .size(Size::Fixed(16.0), Size::Fixed(18.0))
                    .padding(Edges {
                        left: 0.0,
                        top: 2.0,
                        right: 0.0,
                        bottom: 0.0,
                    })
                    .child(El::icon(
                        TRIANGLE_ALERT,
                        16.0,
                        Color::rgba(yellow().r, yellow().g, yellow().b, 180),
                    )),
            )
            .child(text),
    )
}

fn landing_button(state: &State, key: &str, label: &str, icon: &'static str, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let label_w = text_width_px_weight(label, FS_BODY, lumen_framework::FontWeight::Medium);
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .fill(if hovered {
            t().accent
        } else {
            Color::rgba(t().secondary.r, t().secondary.g, t().secondary.b, 178)
        })
        .border(
            Color::rgba(t().border.r, t().border.g, t().border.b, 204),
            1.0,
        )
        .radius(RADIUS_MD)
        .gap(6.0)
        .center()
        .child(El::icon(icon, 14.0, fg_text()))
        .child(
            El::text(label.to_owned(), FS_BODY, fg_text())
                .medium()
                .size(Size::Fixed(label_w + 1.0), Size::Fixed(20.0)),
        )
}

fn buttons_row(state: &State, width: f32) -> (f32, El) {
    let add = tr("sidebar_home.landing.add_project");
    let create = tr("sidebar_home.landing.create_workspace");
    let button_w = |label: &str| {
        let w = (text_width_px_weight(label, FS_BODY, lumen_framework::FontWeight::Medium)
            + 32.0
            + 14.0
            + 6.0
            + 2.0)
            .ceil();
        if (w as i32) % 2 == 1 { w + 1.0 } else { w }
    };
    let add = fit_text(&add, FS_BODY, (width - 58.0).max(24.0), true);
    let create = fit_text(&create, FS_BODY, (width - 58.0).max(24.0), true);
    let (add_w, create_w) = (button_w(&add), button_w(&create));
    let add_btn = landing_button(state, "home.landing.add_project", &add, FOLDER_PLUS, add_w)
        .on_press(|s: &mut State| s.open_add_repo());
    let create_btn = landing_button(
        state,
        "home.landing.create_workspace",
        &create,
        GIT_BRANCH_PLUS,
        create_w,
    )
    .on_press(|s: &mut State| s.open_new_workspace());
    if add_w + 10.0 + create_w <= width {
        (
            BUTTON_H,
            row()
                .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
                .gap(10.0)
                .justify(Justify::Center)
                .child(add_btn)
                .child(create_btn),
        )
    } else {
        let height = 2.0 * BUTTON_H + 10.0;
        (
            height,
            col()
                .size(Size::Fixed(width), Size::Fixed(height))
                .gap(10.0)
                .align(Align::Center)
                .child(add_btn)
                .child(create_btn),
        )
    }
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

/// A keycap and its width: `min-w-6 px-1.5 py-0.5` with a 1px border.
fn keycap(label: &str) -> (f32, El) {
    let text_w = text_width_px_weight(label, FS_CAPTION, lumen_framework::FontWeight::Medium);
    let width = (text_w.ceil() + 12.0 + 2.0).max(24.0);
    let cap = row()
        .size(Size::Fixed(width), Size::Fixed(KEYCAP_H))
        .fill(Color::rgba(
            t().secondary.r,
            t().secondary.g,
            t().secondary.b,
            178,
        ))
        .border(
            Color::rgba(t().border.r, t().border.g, t().border.b, 204),
            1.0,
        )
        .radius(4.0)
        .center()
        .child(
            El::text(label.to_owned(), FS_CAPTION, muted())
                .medium()
                .size(Size::Fixed(text_w.ceil() + 1.0), Size::Fixed(16.0)),
        );
    (width, cap)
}

fn shortcut_sheet(state: &State, width: f32) -> Option<(f32, El)> {
    let entries = [
        ("workspace.create", "sidebar_home.landing.create_workspace"),
        ("session.new", "sidebar_home.landing.new_session"),
        ("palette.commands", "sidebar_home.landing.palette"),
        ("worktree.navigateUp", "sidebar_home.landing.move_up"), // i18n-ignore
        ("worktree.navigateDown", "sidebar_home.landing.move_down"), // i18n-ignore
    ];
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
        let built: Vec<(f32, El)> = keys.iter().map(|key| keycap(key)).collect();
        let caps_w = built.iter().map(|(w, _)| w).sum::<f32>() + 4.0 * (built.len() as f32 - 1.0);
        let mut caps = row()
            .size(Size::Fixed(caps_w), Size::Fixed(KEYCAP_H))
            .gap(4.0)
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
                    .gap(4.0)
                    .align(Align::Start)
                    .child(fixed_label(&label, FS_BODY, muted(), 20.0))
                    .child(caps),
            );
        } else {
            rows.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(row_h))
                    .gap(12.0)
                    .align(Align::Center)
                    .child(fixed_label(&label, FS_BODY, muted(), 20.0))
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
        .gap(8.0);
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
