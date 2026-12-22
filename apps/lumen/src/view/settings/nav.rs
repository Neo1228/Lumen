//! Settings navigation: the left sidebar (back button, search, pane list or search results) and
//! the page header with its breadcrumb.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{SettingsField, SettingsGroup, SettingsPane};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::field_key;
use crate::view::settings::glyphs;
use crate::view::settings::i18n::tr;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{ALPHA_FAINT, ALPHA_PRESSED, ALPHA_TINT};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_HOVER_STRONG, ICON_LG, ICON_MD, ICON_SM, RADIUS_SM, RADIUS_XS,
};
use crate::view::theme::{
    FS_BODY, FS_SMALL, RADIUS_MD, divider, edges, fg_text, muted, sidebar_surface, wash,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::icon_button;
use crate::view::widgets::{
    ScrollThumb, blank, fixed_label, fixed_label_medium, is_hovered, scroll_thumb, thumb_len,
};

/// Width of the settings sidebar (`w-64`).
pub(in crate::view) const SIDEBAR_W: f32 = 255.0;
/// Page header height (`h-12`).
pub(in crate::view) const HEADER_H: f32 = 48.0;
/// Panes narrower than this hide the sidebar behind the header's navigation button (the
/// reference's compact breakpoint).
pub(in crate::view) const NARROW_W: f32 = 816.0;
/// Width of the left navigation sheet shown on a narrow pane (`w-72`).
pub(in crate::view) const SHEET_W: f32 = 288.0;
const ITEM_H: f32 = 32.0;

const SMARTPHONE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/></svg>"#;
const SHIELD_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>"#;
const ZAP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/></svg>"#;
const INFO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"#;
const KEYBOARD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 8h.01"/><path d="M12 12h.01"/><path d="M14 8h.01"/><path d="M16 12h.01"/><path d="M18 8h.01"/><path d="M6 8h.01"/><path d="M7 16h10"/><path d="M8 12h.01"/><rect width="20" height="16" x="2" y="4" rx="2"/></svg>"#;
const PALETTE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z"/><circle cx="13.5" cy="6.5" r=".5" fill="currentColor"/><circle cx="17.5" cy="10.5" r=".5" fill="currentColor"/><circle cx="6.5" cy="12.5" r=".5" fill="currentColor"/><circle cx="8.5" cy="7.5" r=".5" fill="currentColor"/></svg>"#;

const MIC: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="13" rx="3"/></svg>"#;
const FLASK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2v6a2 2 0 0 0 .245.96l5.51 10.08A2 2 0 0 1 18 22H6a2 2 0 0 1-1.755-2.96l5.51-10.08A2 2 0 0 0 10 8V2"/><path d="M6.453 15h11.094"/><path d="M8.5 2h7"/></svg>"#;

/// Room the window chrome takes from the settings window: the top of the sidebar on macOS (the
/// traffic lights float there) and the right end of the page header elsewhere (the window
/// buttons float there). Zero while the in-window menu bar owns that strip.
pub(in crate::view) fn chrome_inset(state: &State) -> (f32, f32) {
    if crate::view::app_menu::menu_bar_height(state) > 0.0 {
        (0.0, 0.0)
    } else if cfg!(target_os = "macos") {
        (28.0, 0.0)
    } else {
        (0.0, 138.0)
    }
}

/// lucide glyph for each pane.
fn pane_icon(pane: SettingsPane) -> &'static str {
    match pane {
        SettingsPane::General => glyphs::HOUSE,
        SettingsPane::Appearance => PALETTE,
        SettingsPane::Agent | SettingsPane::Accounts | SettingsPane::Bots => {
            icons::svg(AppIcon::Bot)
        }
        SettingsPane::Mcp => icons::svg(AppIcon::Server),
        SettingsPane::Plugins => glyphs::BLOCKS,
        SettingsPane::Automations => icons::svg(AppIcon::History),
        SettingsPane::Editor => icons::svg(AppIcon::FileCode),
        SettingsPane::Terminal => icons::svg(AppIcon::SquareTerminal),
        SettingsPane::Git => icons::svg(AppIcon::GitBranch),
        SettingsPane::Projects => icons::svg(AppIcon::Folder),
        SettingsPane::Repository => icons::svg(AppIcon::GitFork),
        SettingsPane::Notifications => icons::svg(AppIcon::Inbox),
        SettingsPane::Shortcuts => KEYBOARD,
        SettingsPane::Mobile => SMARTPHONE,
        SettingsPane::Privacy => SHIELD_CHECK,
        SettingsPane::Advanced => icons::svg(AppIcon::Wrench),
        SettingsPane::About => INFO,
        SettingsPane::Skills => icons::svg(AppIcon::Brain),
        SettingsPane::Artifacts => icons::svg(AppIcon::Files),
        SettingsPane::Usage => icons::svg(AppIcon::History),
        SettingsPane::QuickCommands => ZAP,
        SettingsPane::Tasks => icons::svg(AppIcon::ListChecks),
        SettingsPane::Browser => icons::svg(AppIcon::Globe),
        SettingsPane::ComputerUse => icons::svg(AppIcon::Eye),
        SettingsPane::Voice => MIC,
        SettingsPane::Remote => icons::svg(AppIcon::Server),
        SettingsPane::Orchestration => icons::svg(AppIcon::Workflow),
        SettingsPane::Sharing => icons::svg(AppIcon::Share),
        SettingsPane::Experimental => FLASK,
        SettingsPane::Integrations => icons::svg(AppIcon::Plug),
    }
}

/// Sidebar foreground at `percent` over the sidebar surface.
fn side_fg(percent: f32) -> Color {
    mix(t().worktree_sidebar_foreground, sidebar_surface(), percent)
}

/// The panes the sidebar lists (Shortcuts only when the view has that pane).
fn panes_in(group: SettingsGroup, shortcuts: bool) -> Vec<SettingsPane> {
    SettingsPane::ALL
        .into_iter()
        .filter(|pane| pane.group() == group && (shortcuts || *pane != SettingsPane::Shortcuts))
        .collect()
}

fn nav_item(
    state: &State,
    key_prefix: &str,
    pane: SettingsPane,
    active: bool,
    width: f32,
) -> (El, f32) {
    let key = format!("{key_prefix}settings.nav.{}", pane.slug());
    let hovered = is_hovered(state, &key);
    let title = tr(pane.nav_title()).to_string();
    let tone = if active { fg_text() } else { side_fg(80.0) };
    let fill = if active {
        t().worktree_sidebar_accent
    } else if hovered {
        mix(t().worktree_sidebar_accent, sidebar_surface(), 70.0)
    } else {
        Color::TRANSPARENT
    };
    // `wrap-anywhere`: a long (or Korean) title wraps onto more lines and the item grows with it.
    let lines = wrap_to_width(&title, FS_BODY, width - 24.0 - 16.0 - 8.0, active);
    let height = ITEM_H.max(lines.len() as f32 * 20.0 + 12.0);
    let mut label = col()
        .size(Size::Grow(1.0), Size::Fixed(lines.len() as f32 * 20.0))
        .justify(Justify::Center);
    for line in &lines {
        label = label.child(if active {
            fixed_label_medium(line, FS_BODY, tone, 20.0)
        } else {
            fixed_label(line, FS_BODY, tone, 20.0)
        });
    }
    let item = crate::view::widgets::press::Pressable::new(key, title)
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(height))
                .radius(RADIUS_MD)
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .child(El::icon(
                    pane_icon(pane),
                    ICON_LG,
                    if active { fg_text() } else { side_fg(65.0) },
                ))
                .child(label)
                .then_if(pane == SettingsPane::Skills, |row_el| {
                    let beta = tr("platform.channel.beta");
                    row_el.child(crate::view::widgets::badge_pill(
                        &beta,
                        10.0,
                        true,
                        side_fg(75.0),
                        fg_u8(ALPHA_HOVER),
                        None,
                        5.0,
                        16.0,
                        4.0,
                        None,
                    ))
                }),
            move |s: &mut State| s.settings_select_pane(pane),
        );
    (item, height)
}

/// A bot's entry under the Bots item: its avatar and name, indented one step.
fn bot_nav_item(
    state: &State,
    key_prefix: &str,
    bot: &crate::state::bots::Bot,
    on_pane: bool,
    width: f32,
) -> El {
    let key = format!("{key_prefix}settings.nav.bot.{}", bot.id);
    let active = on_pane && state.bots_selected().is_some_and(|open| open.id == bot.id);
    let hovered = is_hovered(state, &key);
    let fill = if active {
        t().worktree_sidebar_accent
    } else if hovered {
        mix(t().worktree_sidebar_accent, sidebar_surface(), 70.0)
    } else {
        Color::TRANSPARENT
    };
    let name = fit_text(&bot.name, FS_BODY, width - 24.0 - 24.0 - 8.0 - 12.0, active);
    let id = bot.id.clone();
    crate::view::widgets::press::Pressable::new(key, bot.name.clone())
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(ITEM_H))
                .radius(RADIUS_MD)
                .padding(edges(28.0, 0.0, 12.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .child(crate::view::bot_avatar::avatar_for_bot(
                    state, &bot.id, &bot.name, 20.0,
                ))
                .child(if active {
                    fixed_label_medium(&name, FS_BODY, fg_text(), 20.0)
                } else {
                    fixed_label(&name, FS_BODY, side_fg(80.0), 20.0)
                }),
            move |s: &mut State| s.bots_open(Some(&id)),
        )
}

/// The pane list: group headings over their items.
fn pane_list(state: &State, key_prefix: &str, width: f32) -> (Vec<El>, f32) {
    let ui = state.settings_ui();
    let mut out = Vec::new();
    let mut height = 0.0;
    let mut first = true;
    for group in SettingsGroup::ALL {
        let panes = panes_in(group, ui.shortcuts_available());
        if panes.is_empty() {
            continue;
        }
        if !first {
            out.push(row().size(Size::Fixed(width), Size::Fixed(20.0)));
            height += 20.0;
        }
        first = false;
        if let Some(title) = group.title() {
            // `px-3 text-xs font-medium` at 65% of the sidebar foreground, then `space-y-1`.
            let label = tr(title).to_string();
            out.push(
                row()
                    .size(Size::Fixed(width), Size::Fixed(16.0))
                    .padding(Edges::xy(12.0, 0.0))
                    .child(fixed_label_medium(&label, 12.0, side_fg(65.0), 16.0)),
            );
            out.push(row().size(Size::Fixed(width), Size::Fixed(4.0)));
            height += 20.0;
        }
        for (index, pane) in panes.iter().enumerate() {
            if index > 0 {
                out.push(row().size(Size::Fixed(width), Size::Fixed(2.0)));
                height += 2.0;
            }
            let on_list = ui.pane() == *pane
                && (*pane != SettingsPane::Bots || state.bots_selected().is_none());
            let (item, item_h) = nav_item(state, key_prefix, *pane, on_list, width);
            out.push(item);
            height += item_h;
            if *pane == SettingsPane::Bots && state.bots_enabled() {
                for bot in state.bots_list() {
                    out.push(row().size(Size::Fixed(width), Size::Fixed(2.0)));
                    out.push(bot_nav_item(
                        state,
                        key_prefix,
                        bot,
                        ui.pane() == *pane,
                        width,
                    ));
                    height += 2.0 + ITEM_H;
                }
            }
        }
    }
    (out, height)
}

/// Byte-level mask of a title: which characters matched any query term (case-insensitive).
fn match_mask(text: &str, query: &str) -> Option<Vec<bool>> {
    let lower = text.to_lowercase();
    let terms: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|term| !term.is_empty())
        .collect();
    if terms.is_empty() || lower.len() != text.len() {
        return None;
    }
    let mut marked = vec![false; text.len()];
    for term in &terms {
        for (at, _) in lower.match_indices(term.as_str()) {
            for slot in &mut marked[at..at + term.len()] {
                *slot = true;
            }
        }
    }
    marked.iter().any(|&on| on).then_some(marked)
}

/// A result title with the matched query terms highlighted.
fn highlight_title(title: &str, query: &str, max_w: f32, color: Color, h: f32, font: f32) -> El {
    let shown = fit_text(title, font, max_w, false);
    let Some(marked) = match_mask(&shown, query) else {
        return fixed_label(&shown, font, color, h);
    };
    let mut out = row()
        .size(Size::Fixed(max_w), Size::Fixed(h))
        .align(Align::Center)
        .gap(0.0);
    let mut chars = shown.char_indices().peekable();
    let mut segments: Vec<(usize, usize, bool)> = Vec::new();
    while let Some((at, _)) = chars.next() {
        let on = marked[at];
        let mut end = at + shown[at..].chars().next().map_or(0, char::len_utf8);
        while let Some(&(next_at, _)) = chars.peek() {
            if marked[next_at] != on {
                break;
            }
            chars.next();
            end = next_at + shown[next_at..].chars().next().map_or(0, char::len_utf8);
        }
        segments.push((at, end, on));
    }
    // `font-semibold text-worktree-sidebar-foreground` on the matched terms; no fill.
    for (from, to, on) in segments {
        let text = &shown[from..to];
        if on {
            let weight = lumen_framework::FontWeight::SemiBold;
            let w = lumen_framework::render::measure_text_weight(text, font, false, weight) + 1.0;
            out = out.child(
                El::text(text.to_owned(), font, fg_text())
                    .weight(weight)
                    .size(Size::Fixed(w), Size::Fixed(h)),
            );
        } else {
            let w = text_width_px(text, font, false) + 1.0;
            out = out
                .child(El::text(text.to_owned(), font, color).size(Size::Fixed(w), Size::Fixed(h)));
        }
    }
    out
}

/// The second line of a result: where a non-title match was found, with its words highlighted.
const RESULT_TITLE_FS: f32 = 13.0;

/// One match in the results list.
fn result_row(state: &State, key_prefix: &str, index: usize, width: f32) -> Option<(El, f32)> {
    let ui = state.settings_ui();
    let hits = ui.results();
    let hit = hits.get(index)?;
    let selected = index == ui.result_index();
    let key = format!("{key_prefix}settings.result.{index}");
    let hovered = is_hovered(state, &key);
    let title = tr(hit.entry.title).to_string();
    let context = tr(hit.entry.pane.title()).to_string();
    let keycap_w = if selected { 26.0 } else { 0.0 };
    let text_w = width - 24.0 - 16.0 - 8.0 - keycap_w - if selected { 8.0 } else { 0.0 };
    let fill = if selected {
        t().worktree_sidebar_accent
    } else if hovered {
        mix(t().worktree_sidebar_accent, sidebar_surface(), 60.0)
    } else {
        Color::TRANSPARENT
    };
    // Title wraps at the text column; a snippet line (one line, cut) follows when the match was
    // outside the title. The row grows with them.
    // The reference lists results flat: a `13px/18px` title (`py-1.5`) and, when the page
    // differs from the title, a `text-xs` line naming the page.
    let title_lines = wrap_to_width(&title, RESULT_TITLE_FS, text_w, false);
    let snippet = (context != title).then(|| context.clone());
    let text_h = title_lines.len() as f32 * 18.0 + if snippet.is_some() { 16.0 } else { 0.0 };
    let height = (text_h + 12.0).max(30.0);
    let mut text_col = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .justify(Justify::Start);
    for line in &title_lines {
        text_col = text_col.child(highlight_title(
            line,
            ui.query(),
            text_w,
            if selected { fg_text() } else { side_fg(85.0) },
            18.0,
            RESULT_TITLE_FS,
        ));
    }
    if let Some(snippet) = snippet {
        text_col = text_col.child(fixed_label(&snippet, FS_SMALL, side_fg(65.0), 16.0));
    }
    Some((
        crate::view::widgets::press::Pressable::new(
            key,
            tr_args(
                "settings.title_context",
                &[("title", Arg::Str(&title)), ("context", Arg::Str(&context))],
            ),
        )
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(height))
                .radius(RADIUS_MD)
                .padding(Edges::xy(12.0, 6.0))
                .align(Align::Start)
                .gap(8.0)
                .child(
                    col()
                        .size(Size::Fixed(16.0), Size::Fixed(18.0))
                        .padding(edges(0.0, 2.0, 0.0, 0.0))
                        .child(El::icon(
                            pane_icon(hit.entry.pane),
                            ICON_LG,
                            if selected { fg_text() } else { side_fg(80.0) },
                        )),
                )
                .child(text_col)
                .then_if(selected, |el| {
                    el.border(side_fg(if t().dark { 15.0 } else { 20.0 }), 1.0)
                        .child(
                            col()
                                .size(Size::Fixed(keycap_w), Size::Fixed(height - 12.0))
                                .justify(Justify::Center)
                                .child(
                                    row()
                                        .size(Size::Fixed(keycap_w), Size::Fixed(20.0))
                                        .fill(fg_u8(ALPHA_HOVER_STRONG))
                                        .radius(RADIUS_XS)
                                        .center()
                                        .child(fixed_label("↵", FS_SMALL, muted(), 16.0)),
                                ),
                        )
                }),
            move |s: &mut State| s.settings_activate_result(index),
        ),
        height,
    ))
}

/// The results of the current query, or the empty-state with its clear button.
fn results_list(state: &State, key_prefix: &str, width: f32) -> (Vec<El>, f32) {
    let ui = state.settings_ui();
    let hits = ui.results();
    let mut out = Vec::new();
    let mut height = 0.0;
    if hits.is_empty() {
        let message = tr_args(
            "settings.no_settings_match_query",
            &[("query", Arg::Str(ui.query().trim()))],
        );
        let lines = wrap_to_width(&message, FS_BODY, width - 24.0, false);
        let message_h = lines.len() as f32 * 20.0 + 24.0;
        let mut text = col().size(Size::Grow(1.0), Size::Fixed(lines.len() as f32 * 20.0));
        for line in &lines {
            text = text.child(fixed_label(line, FS_BODY, side_fg(75.0), 20.0));
        }
        out.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(message_h))
                .padding(Edges::xy(12.0, 12.0))
                .child(text),
        );
        out.push(
            crate::view::widgets::press::Pressable::new(
                format!("{key_prefix}settings.search.reset"),
                tr("settings.clear_search").to_string(),
            )
            .build(
                row()
                    .size(Size::Fixed(width), Size::Fixed(ITEM_H))
                    .center()
                    .radius(RADIUS_MD)
                    .child(fixed_label_medium(
                        &tr("settings.clear_search"),
                        FS_SMALL,
                        muted(),
                        16.0,
                    )),
                |s: &mut State| s.settings_clear_query(),
            ),
        );
        return (out, message_h + ITEM_H);
    }
    for index in 0..hits.len() {
        if index > 0 {
            // `space-y-0.5` between results.
            out.push(row().size(Size::Fixed(width), Size::Fixed(2.0)));
            height += 2.0;
        }
        if let Some((item, item_h)) = result_row(state, key_prefix, index, width) {
            out.push(item);
            height += item_h;
        }
    }
    let hidden = ui.hidden_results();
    if hidden > 0 {
        let text = tr_args(
            "settings.hidden_more_keep_typing_to_narrow",
            &[("hidden", Arg::Usize(hidden))],
        );
        let lines = wrap_to_width(&text, FS_SMALL, width - 24.0, false);
        let note_h = lines.len() as f32 * 16.0 + 12.0;
        let mut note = col().size(Size::Grow(1.0), Size::Fixed(lines.len() as f32 * 16.0));
        for line in &lines {
            note = note.child(fixed_label(line, FS_SMALL, side_fg(65.0), 16.0));
        }
        out.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(note_h))
                .padding(edges(12.0, 8.0, 12.0, 4.0))
                .child(note),
        );
        height += note_h;
    }
    (out, height)
}

/// The search box: magnifier, typed text with its caret, clear button.
fn search_field(state: &State, key_prefix: &str, width: f32) -> El {
    let field = SettingsField::Search;
    let focused = state.settings_ui().focus() == Some(field);
    let key = field_key(key_prefix, field);
    let placeholder = tr("settings.search_settings").to_string();
    let inner = state.settings_ui().field(field);
    let has_text = inner.is_some_and(|f| !f.is_empty());
    let clear_w = if has_text { 28.0 } else { 0.0 };
    let budget = (width - 2.0 - 22.0 - 16.0 - 8.0 - clear_w - 4.0).max(24.0);
    let hovered = is_hovered(state, &key);
    let committed = state.settings_ui().query().to_owned();
    let caret = inner.map_or(0, |f| f.caret().min(committed.len()));
    let body = match inner {
        Some(inner) => single_line_body(
            state,
            &key,
            inner,
            focused,
            &placeholder,
            budget,
            FieldLook {
                font: FS_BODY,
                color: if has_text { fg_text() } else { side_fg(60.0) },
                placeholder_color: side_fg(60.0),
                height: 18.0,
            },
            None,
        ),
        None => row().size(Size::Fixed(budget), Size::Fixed(18.0)),
    };
    let fill = if t().dark {
        if hovered && !focused {
            fg_u8(ALPHA_HOVER)
        } else {
            fg_u8(ALPHA_FAINT)
        }
    } else {
        let bg = t().background;
        wash(bg, if hovered && !focused { 179 } else { 153 })
    };
    let field = row()
        .key(key)
        .role("text")
        .label(placeholder)
        .focusable(true)
        .access(
            lumen_framework::AccessInfo::default()
                .with_value(committed)
                .with_selection(caret, caret),
        )
        .size(Size::Fixed(width), Size::Fixed(ITEM_H))
        .fill(fill)
        .border(
            if focused {
                t().ring
            } else {
                fg_u8(ALPHA_PRESSED)
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .shadow(lumen_framework::Shadow::xs())
        .padding(Edges::xy(11.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(|s: &mut State| s.settings_focus_field(SettingsField::Search))
        .child(El::icon(
            icons::svg(AppIcon::Search),
            ICON_LG,
            side_fg(65.0),
        ))
        .child(body);
    let mut field = field;
    field = field.then_if(has_text, |el| {
        let key = format!("{key_prefix}settings.search.clear");
        let hovered = is_hovered(state, &key);
        el.child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
            .child(crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    &key,
                    &tr("settings.clear_search").to_string(),
                    icons::svg(AppIcon::Close),
                )
                .icon_size(ICON_SM)
                .ink(if hovered { fg_text() } else { muted() })
                .fill(if hovered {
                    fg_u8(ALPHA_TINT)
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM),
                |s: &mut State| s.settings_clear_query(),
            ))
    });
    if focused {
        crate::view::widgets::input_frame(field, width, ITEM_H, RADIUS_MD)
    } else {
        field
    }
}

/// The whole sidebar, `width` x `height`.
pub(in crate::view) fn settings_sidebar(
    state: &State,
    key_prefix: &str,
    width: f32,
    height: f32,
) -> El {
    let inner_w = width - 24.0;
    let top_inset = chrome_inset(state).0;
    let back_key = format!("{key_prefix}settings.back");
    let back_hover = is_hovered(state, &back_key);
    let back = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_H))
        .padding(Edges::xy(12.0, 8.0))
        .child(
            crate::view::widgets::press::Pressable::new(
                back_key,
                tr("settings.back_to_app").to_string(),
            )
            .rest(if back_hover {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(ITEM_H))
                    .radius(RADIUS_MD)
                    .padding(Edges::xy(12.0, 0.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(El::icon(
                        icons::svg(AppIcon::ArrowLeft),
                        ICON_LG,
                        if back_hover { fg_text() } else { side_fg(65.0) },
                    ))
                    .child(fixed_label_medium(
                        &fit_text(&tr("settings.back_to_app"), 14.0, inner_w - 40.0, true),
                        14.0,
                        if back_hover { fg_text() } else { side_fg(65.0) },
                        20.0,
                    )),
                |s: &mut State| s.settings_back(),
            ),
        );
    // `px-3 pt-1 pb-3` around the search box.
    let search = row()
        .size(Size::Fixed(width), Size::Fixed(ITEM_H + 16.0))
        .padding(edges(12.0, 4.0, 12.0, 12.0))
        .child(search_field(state, key_prefix, inner_w));
    let searching = !state.settings_ui().query().trim().is_empty();
    let (items, content_h) = if searching {
        results_list(state, key_prefix, inner_w)
    } else {
        pane_list(state, key_prefix, inner_w)
    };
    // `pt-3 pb-4` around the list; it scrolls under the search box.
    let view_h = (height - top_inset - HEADER_H - ITEM_H - 16.0).max(40.0);
    let total_h = content_h + 12.0 + 16.0;
    state.settings_ui().report_nav_extent(total_h, view_h);
    let offset = state
        .settings_ui()
        .nav_scroll()
        .clamp(0.0, (total_h - view_h).max(0.0));
    let list = col()
        .key(format!("{key_prefix}settings.sidebar"))
        .size(Size::Fixed(inner_w), Size::Fixed(total_h))
        .padding(edges(0.0, 12.0, 0.0, 16.0))
        .children(items)
        .absolute(12.0, -offset);
    let mut viewport = col()
        .size(Size::Fixed(width), Size::Fixed(view_h))
        .clip()
        .child(list);
    // The reference scrollbar stays hidden at rest: it shows while the pointer is over the list.
    let over_nav = state.input().hovered.is_some_and(|key| {
        key.starts_with(&format!("{key_prefix}settings.nav."))
            || key == format!("{key_prefix}settings.sidebar")
    });
    if total_h > view_h && over_nav {
        let thumb_h = thumb_len(view_h, view_h, total_h);
        let thumb_y = (view_h - thumb_h) * (offset / (total_h - view_h));
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            width - 12.0,
            0.0,
            view_h,
            thumb_h,
            thumb_y,
        ));
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().worktree_sidebar)
        .child(blank(top_inset))
        .child(back)
        .child(search)
        .child(viewport)
}

/// The page header: optional navigation button, `Settings > Pane` breadcrumb, close button.
pub(in crate::view) fn settings_header(
    state: &State,
    key_prefix: &str,
    width: f32,
    narrow: bool,
    scrolled: bool,
) -> El {
    let pane = state.settings_ui().pane();
    let title = tr(pane.nav_title()).to_string();
    let root = tr("settings.settings").to_string();
    let mut bar = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_H - 1.0))
        .padding(edges(
            if narrow { 12.0 } else { 16.0 },
            0.0,
            (if narrow { 12.0 } else { 16.0 }) + chrome_inset(state).1,
            0.0,
        ))
        .align(Align::Center)
        .gap(8.0);
    if narrow {
        bar = bar.child(
            icon_button(
                state,
                AppIcon::SidebarToggle,
                &format!("{key_prefix}settings.nav.toggle"),
                &tr("settings.show_settings_navigation"),
                16.0,
                muted(),
            )
            .on_press(|s: &mut State| s.settings_toggle_nav()),
        );
    }
    let sub_title = state
        .settings_ui()
        .sub()
        .filter(|_| pane == SettingsPane::General)
        .map(|sub| tr(sub.title()).to_string());
    let crumb_budget = (width - 32.0 - 24.0 - 40.0 - if narrow { 36.0 } else { 0.0 }).max(60.0);
    let root_w = text_width_px(&root, FS_BODY, false);
    let sep_w = 22.0;
    let current = sub_title.clone().unwrap_or_else(|| title.clone());
    let parent_w = if sub_title.is_some() {
        text_width_px(&title, FS_BODY, false) + 12.0 + sep_w
    } else {
        0.0
    };
    // The root crumb gives way first when the trail would not fit (`@max-2xl/header:hidden`).
    let show_root =
        root_w + sep_w + parent_w + text_width_px(&current, FS_BODY, true) <= crumb_budget;
    if show_root {
        bar = bar
            .child(fixed_label(&root, FS_BODY, muted(), 20.0))
            .child(El::icon(
                icons::svg(AppIcon::ChevronRight),
                ICON_MD,
                muted(),
            ));
    }
    if sub_title.is_some() {
        let key = format!("{key_prefix}settings.crumb.parent");
        let hovered = is_hovered(state, &key);
        let parent_budget = (crumb_budget - if show_root { root_w + sep_w } else { 0.0 }) * 0.5;
        bar = bar
            .child(
                crate::view::widgets::press::Pressable::new(key, title.clone())
                    .rest(if hovered {
                        crate::view::widgets::ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(
                                Size::Fixed(
                                    text_width_px(
                                        &fit_text(&title, FS_BODY, parent_budget.max(40.0), false),
                                        FS_BODY,
                                        false,
                                    ) + 13.0,
                                ),
                                Size::Fixed(24.0),
                            )
                            .radius(RADIUS_SM)
                            .center()
                            .child(fixed_label(
                                &fit_text(&title, FS_BODY, parent_budget.max(40.0), false),
                                FS_BODY,
                                if hovered { fg_text() } else { muted() },
                                20.0,
                            )),
                        |s: &mut State| s.settings_close_sub(),
                    ),
            )
            .child(El::icon(
                icons::svg(AppIcon::ChevronRight),
                ICON_MD,
                muted(),
            ));
    }
    let used = if show_root { root_w + sep_w } else { 0.0 } + parent_w;
    bar = bar
        .child(
            El::text(
                fit_text(&current, FS_BODY, (crumb_budget - used).max(40.0), false),
                FS_BODY,
                fg_text(),
            )
            .medium()
            .size(Size::Grow(1.0), Size::Fixed(20.0)),
        )
        .child({
            let key = format!("{key_prefix}settings.close");
            let hovered = is_hovered(state, &key);
            crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    &key,
                    &tr("settings.close_settings"),
                    icons::svg(AppIcon::Close),
                )
                .size(32.0)
                .icon_size(ICON_LG)
                .ink(if hovered {
                    t().accent_foreground
                } else {
                    muted()
                })
                .fill(if hovered {
                    crate::view::widgets::ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_MD),
                |s: &mut State| s.settings_back(),
            )
        });
    let line = row()
        .size(Size::Fixed(width), Size::Fixed(1.0))
        .fill(if scrolled {
            divider()
        } else {
            Color::TRANSPARENT
        });
    col()
        .size(Size::Fixed(width), Size::Fixed(HEADER_H))
        .child(bar)
        .child(line)
}

#[cfg(test)]
mod tests {
    use super::match_mask;

    #[test]
    fn query_terms_mark_every_case_insensitive_hit() {
        let mask = match_mask("Editor font size", "font size").expect("matches");
        let marked: String = "Editor font size"
            .char_indices()
            .filter(|&(at, _)| mask[at])
            .map(|(_, ch)| ch)
            .collect();
        assert_eq!(marked, "fontsize");
        assert_eq!(match_mask("Editor font size", "zzz"), None);
        assert_eq!(match_mask("Editor font size", ""), None);
    }
}
