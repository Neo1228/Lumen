//! "Open agents as": two radio tiles, Chat and Terminal, each with a miniature of the surface
//! it opens. Geometry follows the reference's `SurfaceTile` (`rounded-xl border p-2.5 pb-3.5`,
//! a 292 px preview well, an 18 px radio mark and a 15 px semibold title) and its two previews.
//!
//! The previews are illustrations, drawn at fixed pixel positions inside a window of the tile's
//! width; their copy comes from catalogue messages, the file names and code are literal.

use crate::icons::{self, AppIcon};
use crate::state::SettingsPane;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::SettingsCols;
use crate::view::text::{mono_width, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, ICON_MD, ICON_SM, ICON_XS, RADIUS_LG, RADIUS_MD};
use crate::view::theme::{ICON_2XS, RADIUS_2XL, RADIUS_CHIP, RADIUS_XL};
use crate::view::theme::{fg_text, muted, over, wash};
use crate::view::widgets::{fixed_label, fixed_label_semibold, is_hovered};
use lumen_state::AgentSurface;

/// Height of the preview well (`h-[292px]`).
const WELL_H: f32 = 292.0;
/// Padding of the well around the mini window (`p-3`).
const WELL_PAD: f32 = 12.0;
/// Tile height with a one-line description: border, `p-2.5`, well, `mt-3`, title line, `mt-0.5`,
/// description line, `pb-3.5`, border. Each further description line adds [`DESC_LINE_H`].
const TILE_H: f32 = 372.0;
const DESC_LINE_H: f32 = 18.0;
/// Gap between the tiles (`gap-3.5`).
const TILE_GAP: f32 = 14.0;
/// Card body padding above and below the tiles (`py-4`).
const BODY_PAD_Y: f32 = 16.0;
/// Container width from which the tiles sit side by side (`@2xl`), as a card content width: the
/// card adds its 2 px border and 2 x 20 px padding.
const TWO_COLUMN_MIN_CONTENT_W: f32 = 630.0;
/// The "Choose per agent" link row: its gap and a 24 px tall line, the smallest click target.
const PER_AGENT_GAP: f32 = 10.0;
const PER_AGENT_H: f32 = 24.0;
const PER_AGENT_LINE_H: f32 = 20.0;

/// Mini window frame `rounded-lg border`: its content is one layer 1 px inside the border, and
/// absolute children use that layer's coordinates (absolute offsets count from the border box,
/// so the layer is what puts the origin inside the border).
fn mini_window(w: f32, h: f32, fill: Color, parts: Vec<El>) -> El {
    let mut layer = row()
        .size(Size::Fixed(w - 2.0), Size::Fixed(h - 2.0))
        .absolute(1.0, 1.0)
        .radius(RADIUS_LG)
        .clip();
    for part in parts {
        layer = layer.child(part);
    }
    row()
        .size(Size::Fixed(w), Size::Fixed(h))
        .radius(RADIUS_LG)
        .fill(fill)
        .border(t().border, 1.0)
        .clip()
        .child(layer)
}

fn pill_color() -> Color {
    crate::view::brand::PREVIEW_PILL.get()
}

/// The 28 px tab strip: one active tab with the agent mark and a close glyph, then a plus.
fn tab_strip(inner_w: f32, title: &str, header_fill: Color) -> Vec<El> {
    let title_w = text_width_px(title, 10.5, false);
    let pill_w = 8.0 + 12.0 + 6.0 + title_w + 6.0 + 10.0 + 8.0;
    let claude = include_str!("../../../../../assets/brand-icons/claude.svg");
    vec![
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(27.0))
            .absolute(0.0, 0.0)
            .fill(header_fill),
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(1.0))
            .absolute(0.0, 27.0)
            .fill(over(t().border, header_fill)),
        row()
            .size(Size::Fixed(pill_w.ceil()), Size::Fixed(22.0))
            .absolute(5.0, 2.0)
            .radius(RADIUS_MD)
            .fill(pill_color()),
        El::icon(claude, ICON_SM, crate::view::brand::CLAUDE_ORANGE).absolute(13.0, 7.0),
        fixed_label(title, 10.5, fg_text(), 14.0).absolute(31.0, 6.0),
        El::icon(icons::svg(AppIcon::Close), ICON_XS, muted()).absolute(5.0 + pill_w - 18.0, 8.0),
        El::icon(icons::svg(AppIcon::Plus), ICON_SM, muted()).absolute(pill_w.ceil() + 13.0, 8.0),
    ]
}

/// A rounded box with a label centred in it (the flow diagram's steps).
fn flow_box(label: &str, x: f32, y: f32, w: f32, fill: Color, border: Color) -> El {
    row()
        .size(Size::Fixed(w), Size::Fixed(30.0))
        .absolute(x, y)
        .radius(RADIUS_MD)
        .fill(fill)
        .border(border, 1.0)
        .center()
        .child(fixed_label(label, 10.8, t().chat_foreground_strong, 15.0))
}

/// A short arrow between two flow boxes.
fn flow_arrow(x: f32, y: f32, color: Color) -> El {
    row()
        .size(Size::Fixed(12.0), Size::Fixed(10.0))
        .absolute(x + 4.0, y)
        .align(Align::Center)
        .child(row().size(Size::Fixed(11.0), Size::Fixed(1.0)).fill(color))
        .child(El::icon(icons::svg(AppIcon::ChevronRight), ICON_2XS, color).absolute(8.0, 1.5))
}

fn half_grid(v: f32) -> f32 {
    (v * 2.0).round() / 2.0
}

fn chat_preview(w: f32, h: f32) -> El {
    let canvas = t().chat_canvas;
    let strong = t().chat_foreground_strong;
    let faint = t().chat_foreground_faint;
    let inner_w = w - 2.0;
    let (flow_fill, flow_border, flow_arrow_color) = if t().dark {
        (
            Color::rgb(40, 49, 59),  // token-ignore: illustration art
            Color::rgb(30, 73, 165), // token-ignore: illustration art
            Color::rgb(21, 75, 194), // token-ignore: illustration art
        )
    } else {
        (
            Color::rgb(237, 246, 255), // token-ignore: illustration art
            Color::rgb(118, 162, 253), // token-ignore: illustration art
            Color::rgb(80, 134, 253),  // token-ignore: illustration art
        )
    };
    let mut win = row().size(Size::Fixed(0.0), Size::Fixed(0.0));
    for part in tab_strip(inner_w, &tr("settings_a.surface.preview.tab"), t().card) {
        win = win.child(part);
    }
    // The reply wraps to the window and clamps at four lines.
    let reply = tr("settings_a.surface.preview.reply");
    let mut lines = wrap_to_width(&reply, 10.0, inner_w - 16.0, false);
    lines.truncate(4);
    let n = lines.len().max(1) as f32;
    // The stack (bubble, read row, reply, flow) is centred in the area above the composer.
    let top = 47.0 + (3.0 - n) * 7.0;
    let prompt = tr("settings_a.surface.preview.prompt");
    let bubble_w = (text_width_px(&prompt, 10.0, false) + 20.0).ceil();
    win = win
        .child(
            row()
                .size(Size::Fixed(bubble_w), Size::Fixed(22.0))
                .absolute(inner_w - 8.5 - bubble_w, top)
                .radius(RADIUS_LG)
                .fill(t().chat_user_surface)
                .border(t().chat_user_border, 1.0)
                .center()
                .child(fixed_label(&prompt, 10.0, strong, 14.0)),
        )
        .child(El::icon(icons::svg(AppIcon::Eye), ICON_SM, faint).absolute(9.0, top + 29.0 + 1.0));
    let read = tr("Read"); // i18n-ignore
    let read_w = text_width_px(&read, 10.0, false);
    win = win
        .child(fixed_label(&read, 10.0, faint, 14.0).absolute(24.5, top + 29.0))
        .child(
            fixed_label("auth.ts", 10.0, strong, 14.0) // i18n-ignore
                .absolute(24.5 + read_w + 5.0, top + 29.0),
        );
    let reply_top = top + 29.0 + 14.0 + 7.0;
    for (index, line) in lines.iter().enumerate() {
        win = win.child(
            fixed_label(line, 10.0, strong, 14.0).absolute(8.5, reply_top + 14.0 * index as f32),
        );
    }
    // `auth.ts` is a link in the reply: underlined at 40% of the text colour.
    if let Some(first) = lines.first()
        && let Some(at) = first.find("auth.ts")
    {
        let from = text_width_px(&first[..at], 10.0, false);
        let span = text_width_px("auth.ts", 10.0, false);
        win = win.child(
            row()
                .size(Size::Fixed(span), Size::Fixed(1.0))
                .absolute(8.5 + from, reply_top + 12.0)
                .fill(wash(strong, 102)),
        );
    }
    let flow_top = reply_top + 14.0 * n + 7.0;
    let password = tr("settings_a.surface.preview.password");
    let cookie = tr("settings_a.surface.preview.cookie");
    let label_y = flow_top + 4.5 - 7.0;
    let box_y = flow_top + 14.5;
    let steps = [
        (tr("Browser"), 60.0),       // i18n-ignore
        ("/login".to_owned(), 49.0), // i18n-ignore
        (tr("Session"), 59.0),       // i18n-ignore
        (tr("App"), 40.0),           // i18n-ignore
    ];
    let mut x = 9.0;
    for (index, (label, width)) in steps.iter().enumerate() {
        win = win.child(flow_box(label, x, box_y, *width, flow_fill, flow_border));
        if index + 1 < steps.len() {
            win = win.child(flow_arrow(x + width, box_y + 10.0, flow_arrow_color));
        }
        x += width + 20.0;
    }
    win = win
        .child(fixed_label(&password, 9.0, faint, 14.0).absolute(
            half_grid(9.0 + 60.0 + 10.0 - text_width_px(&password, 9.0, false) / 2.0),
            label_y,
        ))
        .child(fixed_label(&cookie, 9.0, faint, 14.0).absolute(
            half_grid(
                9.0 + 60.0 + 20.0 + 49.0 + 20.0 + 59.0 + 10.0
                    - text_width_px(&cookie, 9.0, false) / 2.0,
            ),
            label_y,
        ));
    // Composer: placeholder over a row of controls and a dimmed send button.
    let comp_w = inner_w - 18.0;
    let comp_y = 212.0;
    let approval = tr("settings_a.surface.preview.approval");
    let opus = "Opus"; // i18n-ignore
    let opus_w = text_width_px(opus, 9.0, false);
    let hand = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#, // i18n-ignore
        r#"<path d="M18 11V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2"/><path d="M14 10V4a2 2 0 0 0-2-2a2 2 0 0 0-2 2v2"/>"#, // i18n-ignore
        r#"<path d="M10 10.5V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2v8"/>"#, // i18n-ignore
        r#"<path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/></svg>"# // i18n-ignore
    );
    let mut win = win
        .child(
            row()
                .size(Size::Fixed(comp_w), Size::Fixed(45.0))
                .absolute(9.0, comp_y)
                .radius(RADIUS_LG)
                .fill(t().chat_composer_surface)
                .border(t().chat_composer_border, 1.0),
        )
        .child(
            fixed_label(
                &tr("Ask anything, @ to mention files, / for commands"), // i18n-ignore
                9.5,
                faint,
                13.0,
            )
            .absolute(16.0, comp_y + 5.5),
        )
        .child(El::icon(icons::svg(AppIcon::Plus), ICON_SM, faint).absolute(14.0, comp_y + 25.0))
        .child(El::icon(hand, ICON_XS, faint).absolute(31.0, comp_y + 26.0))
        .child(fixed_label(&approval, 9.0, faint, 12.0).absolute(43.0, comp_y + 25.0))
        .child(
            El::icon(icons::svg(AppIcon::ChevronDown), ICON_XS, faint).absolute(
                43.0 + text_width_px(&approval, 9.0, false) + 3.0,
                comp_y + 26.0,
            ),
        )
        .child(
            fixed_label(opus, 9.0, faint, 12.0)
                .absolute(inner_w - 8.0 - 41.0 - opus_w, comp_y + 25.0),
        )
        .child(
            El::icon(icons::svg(AppIcon::ChevronDown), ICON_XS, faint)
                .absolute(inner_w - 8.0 - 38.0, comp_y + 26.0),
        )
        .child(
            row()
                .size(Size::Fixed(17.0), Size::Fixed(17.0))
                .absolute(inner_w - 9.0 - 22.0, comp_y + 23.0)
                .radius(RADIUS_LG)
                .fill(over(wash(t().primary, 128), t().chat_composer_surface))
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::ArrowUp),
                    ICON_XS,
                    over(
                        wash(t().primary_foreground, 128),
                        over(wash(t().primary, 128), t().chat_composer_surface),
                    ),
                )),
        );
    mini_window(w, h, canvas, std::mem::take(&mut win.children))
}

/// Claude Code's pixel mascot: nine columns by five rows of one-pixel cells scaled three times.
const MASCOT: [&str; 5] = [
    ".XXXXXXX.", // i18n-ignore
    ".X.XXX.X.", // i18n-ignore
    "XXXXXXXXX", // i18n-ignore
    ".XXXXXXX.", // i18n-ignore
    ".X.X.X.X.", // i18n-ignore
];

fn mascot(x: f32, y: f32) -> Vec<El> {
    let orange = crate::view::brand::CLAUDE_ORANGE;
    let mut cells = Vec::new();
    for (cy, line) in MASCOT.iter().enumerate() {
        let mut start: Option<usize> = None;
        for (cx, cell) in line.chars().chain(std::iter::once('.')).enumerate() {
            match (cell == 'X', start) {
                (true, None) => start = Some(cx),
                (false, Some(from)) => {
                    cells.push(
                        row()
                            .size(Size::Fixed(3.0 * (cx - from) as f32), Size::Fixed(3.0))
                            .absolute(x + 3.0 * from as f32, y + 3.0 * cy as f32)
                            .fill(orange),
                    );
                    start = None;
                }
                _ => {}
            }
        }
    }
    cells
}

fn terminal_preview(state: &State, w: f32, h: f32) -> El {
    let colors = state.terminal_colors();
    let rgb = |(r, g, b): (u8, u8, u8)| Color::rgb(r, g, b);
    let bg = rgb(colors.background);
    let fg = rgb(colors.foreground);
    let green = rgb(colors.ansi[2]);
    // Halfway from the text to the ground: the scheme's bright black can vanish into it.
    let dim = crate::theme_tokens::mix(fg, bg, 55.0);
    let inner_w = w - 2.0;
    let mut win = row().size(Size::Fixed(0.0), Size::Fixed(0.0));
    for part in tab_strip(inner_w, "Claude", t().card) {
        // i18n-ignore
        // i18n-ignore (the agent's name)
        win = win.child(part);
    }
    let mono = |text: &str, color: Color, bold: bool, x: f32, y: f32| {
        let el = El::mono(text.to_owned(), 10.0, color)
            .size(
                Size::Fixed(mono_width(text, 10.0).ceil() + 1.0),
                Size::Fixed(15.0),
            )
            .absolute(x, y + 2.0);
        if bold { el.bold() } else { el }
    };
    for cell in mascot(11.0, 44.0) {
        win = win.child(cell);
    }
    win = win
        .child(mono("Claude Code", fg, true, 48.0, 37.0)) // i18n-ignore
        .child(mono("Opus · ~/projects/acme-web", dim, false, 48.0, 52.0)) // i18n-ignore
        .child(mono(
            &format!("> {}", tr("settings_a.surface.preview.prompt")),
            dim,
            false,
            11.0,
            77.0,
        ))
        .child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .absolute(10.0, 98.0)
                .radius(RADIUS_CHIP)
                .fill(green),
        )
        .child(mono("Read", fg, true, 23.0, 92.0)) // i18n-ignore
        .child(mono(
            "(src/auth.ts)", // i18n-ignore
            fg,
            false,
            23.0 + mono_width("Read", 10.0), // i18n-ignore
            92.0,
        )) // i18n-ignore
        .child(mono(
            &format!("\u{2514} {}", tr("settings_a.surface.preview.read_lines")),
            dim,
            false,
            23.0,
            107.0,
        ));
    // The reply: a white dot, then three clamped lines wrapped by their rendered width (wide
    // glyphs such as Hangul are wider than a Latin cell).
    let reply = tr("settings_a.surface.preview.reply");
    let max_w = (inner_w - 23.0 - 12.0).max(48.0);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in reply.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}") // i18n-ignore
        };
        if mono_width(&candidate, 10.0) <= max_w {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        for ch in word.chars() {
            if !current.is_empty() && mono_width(&format!("{current}{ch}"), 10.0) > max_w {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > 3 {
        lines.truncate(3);
        if let Some(last) = lines.last_mut() {
            let mut trimmed = last.clone();
            while !trimmed.is_empty() && mono_width(&format!("{trimmed}\u{2026}"), 10.0) > max_w {
                // i18n-ignore
                trimmed.pop();
            }
            *last = trimmed;
            last.push('\u{2026}');
        }
    }
    win = win.child(
        row()
            .size(Size::Fixed(6.0), Size::Fixed(6.0))
            .absolute(10.0, 122.0 + 7.5 * lines.len() as f32 - 1.0)
            .radius(RADIUS_CHIP)
            .fill(fg),
    );
    for (index, line) in lines.iter().enumerate() {
        win = win.child(mono(line, fg, false, 23.0, 122.0 + 15.0 * index as f32));
    }
    // The prompt bar: a rule above and below a chevron and a block cursor.
    let rule = over(wash(fg, 77), bg);
    let bar_w = inner_w - 22.0;
    let mut win = win.child(
        col()
            .size(Size::Fixed(bar_w), Size::Fixed(22.0))
            .absolute(11.0, 231.0)
            .child(row().size(Size::Fixed(bar_w), Size::Fixed(1.0)).fill(rule))
            .child(
                row()
                    .size(Size::Fixed(bar_w), Size::Fixed(20.0))
                    .align(Align::Center)
                    .gap(6.0)
                    .child(El::mono("\u{276f}", 10.0, fg).size(Size::Fixed(6.0), Size::Fixed(15.0)))
                    .child(row().size(Size::Fixed(6.0), Size::Fixed(12.0)).fill(fg)),
            )
            .child(row().size(Size::Fixed(bar_w), Size::Fixed(1.0)).fill(rule)),
    );
    mini_window(w, h, bg, std::mem::take(&mut win.children))
}

/// One tile: the well with its preview, then the radio mark, title and description.
#[allow(
    clippy::too_many_arguments,
    reason = "one argument per visible part of the tile"
)]
fn tile(
    state: &State,
    key: &str,
    tile_w: f32,
    title: &str,
    description: &str,
    selected: bool,
    preview: El,
    tile_h: f32,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let fg = t().foreground;
    let border = if selected {
        fg
    } else if hovered {
        over(wash(fg, 102), t().card)
    } else {
        over(wash(fg, 38), t().card)
    };
    let fill = if selected || hovered {
        t().card
    } else {
        over(wash(t().card, 153), t().background)
    };
    let well_w = tile_w - 22.0;
    let muted_fill = wash(t().secondary, 179);
    let well = row()
        .size(Size::Fixed(well_w), Size::Fixed(WELL_H))
        .radius(RADIUS_LG)
        .fill(over(muted_fill, fill))
        .padding(Edges::all(WELL_PAD))
        .child(preview);
    // `border-foreground` plus a 1 px `box-shadow` ring of the same colour on the chosen tile.
    let radio = {
        let mark = row()
            .size(Size::Fixed(18.0), Size::Fixed(18.0))
            .radius(RADIUS_LG)
            .center();
        if selected {
            mark.fill(fg).child(El::icon(
                icons::svg(AppIcon::Check),
                ICON_SM,
                t().background,
            ))
        } else {
            mark.border(over(wash(fg, 77), fill), 1.0)
        }
    };
    let title_row = row()
        .size(Size::Grow(1.0), Size::Fixed(22.0))
        .align(Align::Center)
        .gap(8.0)
        .padding(Edges::xy(4.0, 0.0))
        .child(radio)
        .child(fixed_label_semibold(title, 15.0, fg_text(), 22.0));
    let desc_lines = description_lines(description, tile_w);
    let mut desc = col().size(
        Size::Fixed(tile_w - 22.0),
        Size::Fixed(18.0 * desc_lines.len().max(1) as f32),
    );
    for line in &desc_lines {
        desc = desc.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(18.0))
                .padding(Edges {
                    left: 34.0,
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                })
                .child(fixed_label(line, 12.5, muted(), 18.0)),
        );
    }
    let body = col()
        .key(key)
        .role("radio")
        .label(title.to_owned())
        .checked(selected)
        .focusable(true)
        .size(Size::Fixed(tile_w), Size::Fixed(tile_h))
        .radius(RADIUS_XL)
        .fill(fill)
        .border(border, 1.0)
        .padding(Edges {
            left: 11.0,
            top: 11.0,
            right: 11.0,
            bottom: 14.0,
        })
        .gap(0.0)
        .on_press(action)
        .child(well)
        .child(blank_h(12.0))
        .child(title_row)
        .child(blank_h(2.0))
        .child(desc);
    let mut wrapper = col().size(Size::Fixed(tile_w), Size::Fixed(tile_h));
    if selected {
        wrapper = wrapper.child(
            row()
                .size(Size::Fixed(tile_w + 2.0), Size::Fixed(tile_h + 2.0))
                .absolute(-1.0, -1.0)
                .radius(RADIUS_2XL)
                .fill(fg),
        );
    }
    wrapper.child(body.absolute(0.0, 0.0))
}

/// The description wrapped to the room beside the radio mark.
fn description_lines(description: &str, tile_w: f32) -> Vec<String> {
    wrap_to_width(description, 12.5, tile_w - 2.0 - 20.0 - 34.0 - 4.0, false)
}

fn blank_h(h: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(h))
}

/// Whether the tiles sit side by side at a card content width of `content_w`.
fn side_by_side(content_w: f32) -> bool {
    content_w >= TWO_COLUMN_MIN_CONTENT_W
}

/// The card row: both tiles, side by side from the `@2xl` width or stacked below it.
pub(in crate::view) fn surface_tiles_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let selected = state.pane_prefs().agent_default_surface;
    let two = side_by_side(cols.content_w);
    let tile_w = if two {
        ((cols.content_w - TILE_GAP) / 2.0).floor()
    } else {
        cols.content_w
    };
    let window_w = tile_w - 22.0 - 2.0 * WELL_PAD;
    let window_h = WELL_H - 2.0 * WELL_PAD;
    // Both tiles take the height of the longer description, so the pair stays level.
    let lines = [
        "settings_a.surface.chat_desc",
        "settings_a.surface.terminal_desc",
    ]
    .iter()
    .map(|id| description_lines(&tr(id), tile_w).len())
    .max()
    .unwrap_or(1)
    .max(1);
    let tile_h = TILE_H + DESC_LINE_H * (lines - 1) as f32;
    let chat = tile(
        state,
        &format!("{kp}settings.agents.surface.chat"),
        tile_w,
        &tr("Chat"), // i18n-ignore
        &tr("settings_a.surface.chat_desc"),
        selected == AgentSurface::Chat,
        chat_preview(window_w, window_h),
        tile_h,
        |s: &mut State| s.set_agent_default_surface(AgentSurface::Chat),
    );
    let terminal = tile(
        state,
        &format!("{kp}settings.agents.surface.terminal"),
        tile_w,
        &tr("Terminal"), // i18n-ignore
        &tr("settings_a.surface.terminal_desc"),
        selected == AgentSurface::Terminal,
        terminal_preview(state, window_w, window_h),
        tile_h,
        |s: &mut State| s.set_agent_default_surface(AgentSurface::Terminal),
    );
    // The card hides the first pixel of its first row (`-mt-px`): the tiles start 15 px down, and
    // the row is one pixel taller than the 16 px of padding below them need.
    let tiles_h = if two { tile_h } else { 2.0 * tile_h + TILE_GAP };
    let height = tiles_h + 2.0 * BODY_PAD_Y + 1.0 + PER_AGENT_GAP + PER_AGENT_H;
    let tiles = if two {
        row()
            .size(Size::Grow(1.0), Size::Fixed(tiles_h))
            .gap(TILE_GAP)
            .child(chat)
            .child(terminal)
    } else {
        col()
            .size(Size::Grow(1.0), Size::Fixed(tiles_h))
            .gap(TILE_GAP)
            .child(chat)
            .child(terminal)
    };
    let per_agent = tr("settings_a.surface.per_agent");
    let link = crate::view::widgets::press::Pressable::new(
        format!("{kp}settings.agents.surface.per_agent"),
        per_agent.clone(),
    )
    .frame(
        row()
            .size(Size::Grow(1.0), Size::Fixed(PER_AGENT_H))
            .justify(Justify::End)
            .align(Align::Center)
            .gap(2.0)
            .child(El::text(&per_agent, FS_BODY, fg_text()).medium().size(
                Size::Fixed(text_width_px(&per_agent, 13.0, true) + 1.0),
                Size::Fixed(PER_AGENT_LINE_H),
            ))
            .child(El::icon(
                icons::svg(AppIcon::ChevronRight),
                ICON_MD,
                fg_text(),
            )),
    )
    .on_press(|s: &mut State| s.show_settings_anchor(SettingsPane::Agent, "agents-cli"));
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .child(blank_h(BODY_PAD_Y - 1.0))
        .child(tiles)
        .child(blank_h(PER_AGENT_GAP))
        .child(link)
        .role("radiogroup")
        .label(tr("Open agents as")) // i18n-ignore
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_sit_side_by_side_only_from_the_two_column_width() {
        assert!(side_by_side(630.0));
        assert!(!side_by_side(629.0));
        // 678 px of card content -> two 332 px tiles around a 14 px gap.
        assert_eq!(((678.0_f32 - TILE_GAP) / 2.0).floor(), 332.0);
    }

    #[test]
    fn mascot_cells_cover_the_pixel_art() {
        let cells = mascot(0.0, 0.0);
        let area: f32 = cells
            .iter()
            .map(|cell| match (cell.style.width, cell.style.height) {
                (Size::Fixed(w), Size::Fixed(h)) => w * h,
                _ => 0.0,
            })
            .sum();
        let filled = MASCOT
            .iter()
            .map(|line| line.chars().filter(|&c| c == 'X').count())
            .sum::<usize>() as f32;
        assert_eq!(area, filled * 9.0);
    }
}
