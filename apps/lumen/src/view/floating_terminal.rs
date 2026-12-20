//! Floating terminal panel: a movable, resizable terminal window with a draggable title strip,
//! maximize/minimize controls and eight resize edges. Its shell lives in the state's
//! per-workspace floating session, so minimizing keeps it running.

use crate::icons::AppIcon;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::terminal::terminal_body_with;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_ROW_HOVER, ALPHA_SOFT, FS_SMALL, edges, muted, over, red};
use crate::view::widgets::{icon_button, is_hovered, overlay_root, spacer};

const HEADER_H: f32 = 36.0;
const BODY_PAD: f32 = 0.0;
/// `rounded-lg` panel corner.
const PANEL_RADIUS: f32 = 10.0;
const EDGE_REACH: f32 = 8.0;
const CORNER_REACH: f32 = 12.0;

/// The floating terminal panel over the whole window, when open.
pub(in crate::view) fn floating_terminal_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !state.floating_terminal_open() {
        return None;
    }
    let bounds = state.floating_terminal_bounds();
    let maximized = state.floating_terminal_maximized();
    let mut root = overlay_root(width, height);
    // Light: `0 4px 12px rgba(0,0,0,.16), 0 24px 64px rgba(0,0,0,.32)`; dark: `0 8px 20px
    // rgba(0,0,0,.35), 0 28px 72px rgba(0,0,0,.58)` (the reference surface's two shadow stacks).
    let shadows: [(f32, f32, f32); 2] = if t().dark {
        [(28.0, 72.0, 0.58), (8.0, 20.0, 0.35)]
    } else {
        [(24.0, 64.0, 0.32), (4.0, 12.0, 0.16)]
    };
    for (dy, blur, alpha) in shadows {
        for layer in soft_shadow(bounds, PANEL_RADIUS, dy, blur, alpha) {
            root = root.child(layer);
        }
    }
    let body_w = (bounds.width - 2.0 * BODY_PAD).max(160.0);
    let body_h = (bounds.height - HEADER_H - 2.0 * BODY_PAD).max(100.0);
    let header = floating_header(state, bounds.width);
    let body = if floating_empty(state) {
        floating_empty_state(state, body_w, body_h)
    } else {
        terminal_body_with(
            state,
            body_w,
            body_h,
            true,
            "floating.",
            (bounds.left + BODY_PAD, bounds.top + HEADER_H + BODY_PAD),
        )
    };
    let mut panel = col()
        .key("floating.panel")
        .role("dialog")
        .label(tr("terminal.floating_title"))
        .size(Size::Fixed(bounds.width), Size::Fixed(bounds.height))
        .absolute(bounds.left, bounds.top)
        // Surface is `bg-card` (header, border base) with the body on `bg-background`.
        .fill(t().background)
        .border(over(t().floating_border, t().card), 1.0)
        .radius(PANEL_RADIUS)
        .clip()
        .child(header)
        .child(
            row()
                .size(
                    Size::Fixed(bounds.width),
                    Size::Fixed(body_h + 2.0 * BODY_PAD),
                )
                .padding(Edges::all(BODY_PAD))
                .align(Align::Start)
                .child(body),
        );
    if !maximized {
        panel = panel
            .child(resize_handle(
                "floating.resize.n",
                bounds.width - 2.0 * CORNER_REACH,
                EDGE_REACH,
                CORNER_REACH,
                0.0,
            ))
            .child(resize_handle(
                "floating.resize.s",
                bounds.width - 2.0 * CORNER_REACH,
                EDGE_REACH,
                CORNER_REACH,
                bounds.height - EDGE_REACH,
            ))
            .child(resize_handle(
                "floating.resize.w",
                EDGE_REACH,
                bounds.height - 2.0 * CORNER_REACH,
                0.0,
                CORNER_REACH,
            ))
            .child(resize_handle(
                "floating.resize.e",
                EDGE_REACH,
                bounds.height - 2.0 * CORNER_REACH,
                bounds.width - EDGE_REACH,
                CORNER_REACH,
            ))
            .child(resize_handle(
                "floating.resize.nw",
                CORNER_REACH,
                CORNER_REACH,
                0.0,
                0.0,
            ))
            .child(resize_handle(
                "floating.resize.ne",
                CORNER_REACH,
                CORNER_REACH,
                bounds.width - CORNER_REACH,
                0.0,
            ))
            .child(resize_handle(
                "floating.resize.sw",
                CORNER_REACH,
                CORNER_REACH,
                0.0,
                bounds.height - CORNER_REACH,
            ))
            .child(resize_handle(
                "floating.resize.se",
                CORNER_REACH,
                CORNER_REACH,
                bounds.width - CORNER_REACH,
                bounds.height - CORNER_REACH,
            ));
    }
    Some(root.child(panel))
}

/// One CSS `box-shadow` stack: concentric rounded rects with Gaussian cumulative alphas so the
/// edge profile matches `blur` (std-dev = blur / 2, visible to 3 sigma).
fn soft_shadow(
    bounds: crate::state::FloatingBounds,
    radius: f32,
    dy: f32,
    blur: f32,
    alpha: f32,
) -> Vec<El> {
    /// Layers per shadow stack.
    const LAYERS: usize = 16;
    let sigma = (blur * 0.5).max(0.5);
    let max_spread = 3.0 * sigma;
    let tail = |spread: f32| -> f32 {
        // Gaussian upper tail Q(x) = 0.5 * erfc(x / sqrt(2)), Abramowitz & Stegun 7.1.26.
        let x = spread / sigma;
        let t = 1.0 / (1.0 + 0.327_591_1 * x);
        let poly = t
            * (0.254_829_592
                + t * (-0.284_496_736
                    + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
        alpha * 0.5 * poly * (-x * x).exp()
    };
    let mut layers = Vec::with_capacity(LAYERS + 1);
    let mut previous = 0.0_f32;
    let mut push = |spread: f32, cumulative: f32| {
        let step = (cumulative - previous) / (1.0 - previous).max(1e-6);
        previous = cumulative;
        if step <= 0.0 {
            return;
        }
        let byte = (step * 255.0).round().clamp(1.0, 255.0) as u8;
        layers.push(
            row()
                .size(
                    Size::Fixed(bounds.width + 2.0 * spread),
                    Size::Fixed(bounds.height + 2.0 * spread),
                )
                .absolute(bounds.left - spread, bounds.top + dy - spread)
                .radius(radius + spread)
                .fill(Color::rgba(0, 0, 0, byte)),
        );
    };
    for index in 0..LAYERS {
        let spread = max_spread * (LAYERS - index) as f32 / LAYERS as f32;
        push(spread, tail(spread));
    }
    push(0.0, alpha * 0.5);
    layers
}

fn resize_handle(key: &str, w: f32, h: f32, x: f32, y: f32) -> El {
    row()
        .key(key.to_owned())
        .role("separator")
        .label(tr("terminal.floating_resize"))
        .focusable(true)
        .size(Size::Fixed(w), Size::Fixed(h))
        .absolute(x, y)
        .fill(Color::TRANSPARENT)
}

/// True when no shell or restored screen fills the floating panel: the empty workspace state.
fn floating_empty(state: &State) -> bool {
    state.terminal_view().is_none() && state.terminal_screen().is_none()
}

/// Empty floating workspace: a 360px column of centred 32px action rows with shortcut chips.
fn floating_empty_state(state: &State, width: f32, height: f32) -> El {
    let column_w = 360.0_f32.min((width - 24.0).max(200.0));
    let entries: [(&str, AppIcon, &str, &str); 5] = [
        (
            "floating.empty.new_terminal",
            AppIcon::SquareTerminal,
            "terminal_browser.floating.new_terminal",
            "tab.newTerminal",
        ),
        (
            "floating.empty.new_markdown",
            AppIcon::FileText,
            "terminal_browser.floating.new_markdown",
            "tab.newMarkdown",
        ),
        (
            "floating.empty.open_markdown",
            AppIcon::FileText,
            "terminal_browser.floating.open_markdown",
            "tab.openMarkdown",
        ),
        (
            "floating.empty.new_browser",
            AppIcon::Globe,
            "terminal_browser.floating.new_browser",
            "tab.newBrowser",
        ),
        (
            "floating.empty.minimize",
            AppIcon::Minus,
            "terminal_browser.floating.minimize",
            "tab.close",
        ),
    ];
    let mut column = col()
        .size(Size::Fixed(column_w), Size::Fixed(5.0 * 32.0 + 4.0 * 6.0))
        .gap(6.0)
        .align(Align::Center);
    for (index, (key, icon, label_id, shortcut_id)) in entries.into_iter().enumerate() {
        let label = tr(label_id);
        let keys = shortcut_keys(&state.shortcut_label(shortcut_id));
        let keys_w: f32 = keys.iter().map(|key| keycap_width(key)).sum::<f32>()
            + 4.0 * keys.len().saturating_sub(1) as f32;
        let label_w = (column_w - 24.0 - 20.0 - 16.0 - keys_w).max(60.0);
        let shown = fit_text(&label, 14.0, label_w, false);
        let hovered = is_hovered(state, key);
        let fill = if hovered {
            over(
                Color::rgba(t().secondary.r, t().secondary.g, t().secondary.b, 102),
                t().background,
            )
        } else {
            Color::TRANSPARENT
        };
        let mut chips = row()
            .gap(4.0)
            .align(Align::Center)
            .size(Size::Fixed(keys_w), Size::Fixed(22.0));
        for part in &keys {
            chips = chips.child(shortcut_keycap(part));
        }
        let mut action = row()
            .button(key.to_owned(), label.clone())
            .size(Size::Fixed(column_w), Size::Fixed(32.0))
            .radius(6.0)
            .padding(Edges::xy(12.0, 0.0))
            .gap(10.0)
            .align(Align::Center)
            .fill(fill);
        action = match index {
            0 => action.on_press(|s: &mut State| {
                s.focus_terminal();
                s.terminal_new_tab();
            }),
            1 => action.on_press(|s: &mut State| {
                s.close_floating_terminal();
                s.new_note();
            }),
            2 => action.on_press(|s: &mut State| {
                s.close_floating_terminal();
                s.show_notes();
            }),
            3 => action.on_press(|s: &mut State| {
                s.close_floating_terminal();
                s.browser_show_panel();
            }),
            _ => action.on_press(|s: &mut State| s.close_floating_terminal()),
        };
        column = column.child(
            action
                .child(El::icon(
                    crate::icons::svg(icon),
                    14.0,
                    over(
                        Color::rgba(t().foreground.r, t().foreground.g, t().foreground.b, 230),
                        t().background,
                    ),
                ))
                .child(
                    El::text(shown, 14.0, t().foreground).size(Size::Grow(1.0), Size::Fixed(20.0)),
                )
                .child(chips),
        );
    }
    col()
        .key("floating.empty")
        .size(Size::Fixed(width), Size::Fixed(height))
        .align(Align::Center)
        .justify(Justify::Center)
        .child(column)
}

/// Split a keymap label (`⌘⇧M` on macOS, `Ctrl+K` elsewhere) into keycap faces.
fn shortcut_keys(label: &str) -> Vec<String> {
    if label.is_empty() {
        return Vec::new();
    }
    if label.contains('+') {
        return label.split('+').map(str::to_owned).collect();
    }
    label.chars().map(|ch| ch.to_string()).collect()
}

fn keycap_width(text: &str) -> f32 {
    let width = text_width_px(text, 12.0, false).max(text_width_px(text, 12.0, true));
    (width + 14.0).max(24.0)
}

/// `min-w-6 rounded border border-border/80 bg-secondary/70 px-1.5 py-0.5 text-xs font-medium`.
fn shortcut_keycap(text: &str) -> El {
    let width = keycap_width(text);
    let fill = over(
        Color::rgba(t().secondary.r, t().secondary.g, t().secondary.b, 178),
        t().background,
    );
    let border = over(
        Color::rgba(
            t().border.r,
            t().border.g,
            t().border.b,
            (f32::from(t().border.a) * 0.8).round() as u8,
        ),
        fill,
    );
    row()
        .size(Size::Fixed(width), Size::Fixed(22.0))
        .radius(4.0)
        .fill(fill)
        .border(border, 1.0)
        .center()
        .child(
            El::text(text.to_owned(), 12.0, t().muted_foreground)
                .medium()
                .size(Size::Fixed((width - 12.0).max(8.0)), Size::Fixed(18.0)),
        )
}

/// The draggable top strip: the terminal tabs and the new-tab button on the left, maximize and
/// minimize on the right.
fn floating_header(state: &State, width: f32) -> El {
    let drag_key = "floating.drag";
    let tabs = if floating_empty(state) {
        Vec::new()
    } else {
        state.terminal_tab_info()
    };
    let maximized = state.floating_terminal_maximized();
    let maximize_label = if maximized {
        tr("terminal.floating_restore")
    } else {
        tr("terminal.floating_maximize")
    };
    // Window controls take 2 x 24 + padding; the rest is for the tabs and the plus button.
    let tab_budget = (width - 16.0 - 24.0 - 2.0 * 24.0 - 12.0).max(40.0);
    let gap = 4.0;
    let natural: Vec<f32> = tabs
        .iter()
        .map(|tab| (text_width_px(&tab.title, FS_SMALL, false) + 36.0).clamp(72.0, 180.0))
        .collect();
    let total: f32 = natural.iter().sum::<f32>() + gap * tabs.len().saturating_sub(1) as f32;
    let scale = if total > tab_budget {
        ((tab_budget - gap * tabs.len().saturating_sub(1) as f32)
            / natural.iter().sum::<f32>().max(1.0))
        .clamp(0.4, 1.0)
    } else {
        1.0
    };
    let mut strip = row()
        .key(drag_key.to_owned())
        .role("toolbar")
        .label(tr("terminal.floating_drag_aria"))
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
        .fill(t().card)
        .padding(edges(8.0, 0.0, 13.0, 0.0))
        .gap(gap)
        .align(Align::Center)
        .on_press(|_: &mut State| {});
    for (index, tab) in tabs.iter().enumerate() {
        let w = (natural[index] * scale).floor().max(32.0);
        let key = format!("floating.tab.{index}");
        let hovered = is_hovered(state, &key);
        let label = fit_text(&tab.title, FS_SMALL, (w - 20.0).max(12.0), false);
        let mut cell = row()
            .button(key, tab.title.clone())
            .size(Size::Fixed(w), Size::Fixed(28.0))
            .padding(Edges::xy(8.0, 0.0))
            .gap(6.0)
            .radius(6.0)
            .align(Align::Center)
            .fill(if tab.active {
                fg_u8(ALPHA_SOFT)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| {
                s.focus_terminal();
                s.terminal_select_tab(index);
            });
        if tab.exited {
            cell = cell.child(
                row()
                    .size(Size::Fixed(6.0), Size::Fixed(6.0))
                    .radius(3.0)
                    .fill(red()),
            );
        }
        cell = cell.child(El::text(
            label,
            FS_SMALL,
            if tab.active { t().foreground } else { muted() },
        ));
        strip = strip.child(cell);
    }
    strip = strip.child(
        icon_button(
            state,
            AppIcon::Plus,
            "floating.new_tab",
            &tr("terminal.new_tab"),
            14.0,
            muted(),
        )
        .on_press(|s: &mut State| {
            s.focus_terminal();
            s.terminal_new_tab();
        }),
    );
    let maximize_icon = if maximized {
        MINIMIZE_2_SVG
    } else {
        MAXIMIZE_2_SVG
    };
    strip
        .child(spacer())
        .child(window_control(
            state,
            "floating.maximize",
            &maximize_label,
            maximize_icon,
            |s: &mut State| s.toggle_floating_terminal_maximized(),
        ))
        .child(window_control(
            state,
            "floating.minimize",
            &tr("terminal.floating_minimize"),
            MINUS_SVG,
            |s: &mut State| s.close_floating_terminal(),
        ))
}

/// lucide `maximize-2` (the reference's Maximize2 glyph for an unmaximized panel).
const MAXIMIZE_2_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" x2="14" y1="3" y2="10"/><line x1="3" x2="10" y1="21" y2="14"/></svg>"#;
/// lucide `minimize-2` (the reference's Minimize2 glyph for a maximized panel).
const MINIMIZE_2_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 14 10 14 10 20"/><polyline points="20 10 14 10 14 4"/><line x1="14" x2="21" y1="10" y2="3"/><line x1="3" x2="10" y1="21" y2="14"/></svg>"#;
/// lucide `minus`.
const MINUS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"#;

/// `icon-xs` outline button: `rounded-md border bg-secondary text-secondary-foreground
/// shadow-xs hover:bg-accent hover:text-accent-foreground`.
fn window_control(
    state: &State,
    key: &str,
    label: &str,
    svg: &'static str,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    let fill = if hovered { t().accent } else { t().secondary };
    row()
        .button(key.to_owned(), label.to_owned())
        .on_press(press)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .radius(8.0)
        .fill(fill)
        .border(over(t().border, fill), 1.0)
        .center()
        .child(El::icon(
            svg,
            14.0,
            if hovered {
                t().accent_foreground
            } else {
                t().secondary_foreground
            },
        ))
}
