//! The sidebar Bots section: a header with search and new-bot actions, one live row per bot and,
//! under an expanded bot, its home chat and platform conversations.

use crate::icons::{self, AppIcon};
use crate::state::{
    BOT_CHAT_H, BOT_GAP, BOT_ROW_H, BOTS_HEAD_H, BOTS_RULE_H, BotChatRow, BotRow, SettingsField,
};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::view::i18n::tr;
use crate::view::page::scrollable_page_thumb;
use crate::view::prelude::*;
use crate::view::shell::sidebar::{SIDEBAR_INSET, inset};
use crate::view::text::{fit_text, fit_text_weight, short_time_ago, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_STRONG, CONTROL_INNER, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM,
    LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS, SPACE_3XL, TEXT_PAIR_H, edges,
    fg_text, muted, sidebar_surface,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::inline_empty;
use crate::view::widgets::{
    disclosure_chevron, fixed_label, is_hovered, section_header, working_spinner,
};

/// Side of the avatar tile.
const AVATAR: f32 = 32.0;
/// Space between the avatar and the text column.
const AVATAR_GAP: f32 = SPACE_MD;
/// Padding at the left of a row (and at the right of a nested conversation).
const ROW_PAD: f32 = SPACE_SM;
/// Full-height strip at a row's right: the fold control and the working spinner.
const STRIP: f32 = 40.0;
/// Where a nested conversation's icon starts, so its title lines up with the bot names.
const CHAT_INDENT: f32 = SPACE_3XL;
/// Side of the sleep badge.
const BADGE: f32 = 16.0;
const MOON: &str = include_str!("../../../../../assets/icons/moon.svg");
/// A house, for the home chat.
const HOUSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1Z"/></svg>"#;

/// The whole section as sidebar children, in column order; empty while there is nothing to show.
pub(in crate::view) fn bots_section(state: &State, width: f32, height: f32) -> Vec<El> {
    let all_rows = state.bots_sidebar_rows();
    let title = tr("shell.sidebar.bots");
    if all_rows.is_empty() {
        // The promo waits for a first project, so the fresh home keeps one primary action.
        if state.bots_empty_dismissed()
            || !state.bots_enabled()
            || crate::view::chat::landing::no_project(state)
        {
            return Vec::new();
        }
        let card_w = (width - 16.0).max(120.0);
        let inner_w = card_w - 24.0;
        let faces = row()
            .size(Size::Fixed(52.0), Size::Fixed(CONTROL_INNER))
            .align(Align::Center)
            .gap(-4.0)
            .child(crate::view::bot_avatar::avatar(
                "empty-a",
                &tr("settings_a.bot_sidebar.face_a"),
                20.0,
            ))
            .child(crate::view::bot_avatar::avatar(
                "empty-b",
                &tr("settings_a.bot_sidebar.face_b"),
                20.0,
            ))
            .child(crate::view::bot_avatar::avatar(
                "empty-c",
                &tr("settings_a.bot_sidebar.face_c"),
                20.0,
            ));
        let title_text = fit_text(
            &tr("settings_a.bot_sidebar.empty_title"),
            FS_BODY,
            (inner_w - 60.0).max(40.0),
            true,
        );
        let new_label = fit_text(
            &tr("shell.sidebar.new_bot"),
            FS_SMALL,
            (inner_w - 45.0).max(8.0),
            true,
        );
        let skip_label = fit_text(
            &tr("automations.editor.catchup.skip"),
            FS_SMALL,
            (inner_w - 25.0).max(8.0),
            false,
        );
        let new_w = crate::view::widgets::xs_button_width(&new_label, FS_SMALL, true);
        let skip_w = crate::view::widgets::xs_button_width(&skip_label, FS_SMALL, false);
        let new_btn = crate::view::widgets::xs_button(
            state,
            "sidebar.bots.empty.new",
            &new_label,
            crate::view::widgets::TextButtonTone::Primary,
            Some(AppIcon::Plus),
            |s: &mut State| s.bots_open_new(),
        );
        let skip_btn = crate::view::widgets::xs_button(
            state,
            "sidebar.bots.empty.skip",
            &skip_label,
            crate::view::widgets::TextButtonTone::Ghost,
            None,
            |s: &mut State| s.bots_dismiss_empty(),
        );
        let (buttons, buttons_h) = crate::view::widgets::responsive_actions(
            inner_w,
            6.0,
            24.0,
            vec![(new_w, new_btn), (skip_w, skip_btn)],
        );
        let card = col()
            .key("sidebar.bots.empty")
            .role("group")
            .label(tr("settings_a.bot_sidebar.empty_title"))
            .size(
                Size::Fixed(card_w),
                Size::Fixed(2.0 * SPACE_LG + CONTROL_INNER + SPACE_MD + buttons_h),
            )
            .padding(Edges::all(SPACE_LG))
            .gap(SPACE_MD)
            .radius(RADIUS_MD)
            .fill(t().surface_raised)
            .border(t().border, 1.0)
            .child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_INNER))
                    .align(Align::Center)
                    .gap(SPACE_MD)
                    .child(faces)
                    .child(
                        El::text(title_text, FS_BODY, fg_text())
                            .semibold()
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
                    ),
            )
            .child(buttons);
        let mut out = vec![inset(section_header(&title, ""))];
        out.push(inset(card));
        return out;
    }
    let collapsed = state.bots_collapsed();
    let mut out = vec![inset(header(state, &title, &all_rows, collapsed))];
    if state.bots_sidebar_search_open() && !collapsed {
        out.push(inset(crate::view::settings::fields::text_field(
            state,
            "",
            SettingsField::BotSidebarSearch,
            "settings_a.bot_sidebar.search_placeholder",
            (width - 2.0 * SIDEBAR_INSET).max(100.0),
        )));
    }
    if !collapsed {
        out.push(list(state, &title, width, height));
    }
    out.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(BOTS_RULE_H))
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(1.0))
                    .fill(t().border_raised),
            ),
    );
    out
}

fn header(state: &State, title: &str, rows: &[BotRow], collapsed: bool) -> El {
    let hovered = is_hovered(state, "sidebar.bots.toggle");
    let mut toggle =
        crate::view::widgets::press::Pressable::new("sidebar.bots.toggle", title.to_owned()).build(
            row()
                .heading(2)
                .label(title.to_owned())
                .size(Size::Grow(1.0), Size::Fixed(BOTS_HEAD_H))
                // 2px past the row padding: the title starts where the rows' glyphs do.
                .padding(edges(ROW_PAD + 2.0, 0.0, ROW_PAD, 0.0))
                .align(Align::Center)
                .gap(SPACE_SM)
                .radius(RADIUS_MD)
                .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
                .child(fixed_label(title, FS_SMALL, muted(), LINE_H_SMALL).semibold()),
            |s: &mut State| s.bots_toggle_collapsed(),
        );
    if collapsed || hovered {
        toggle = toggle.child(disclosure_chevron(
            "sidebar.bots.toggle.chevron",
            !collapsed,
            ICON_SM,
            muted(),
        ));
    }
    if collapsed {
        for bot in rows.iter().take(3) {
            toggle = toggle.child(crate::view::bot_avatar::avatar_for_bot(
                state, &bot.id, &bot.name, 20.0,
            ));
        }
        let working = rows.iter().filter(|b| b.working).count();
        if working > 0 {
            toggle = toggle.child(
                El::text(
                    format!("{working}"),
                    FS_CAPTION,
                    crate::view::theme::green(),
                )
                .size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL)),
            );
        }
    }
    let action = |key: &str, label: String, svg: &'static str, press: fn(&mut State)| {
        let hovered = is_hovered(state, key);
        crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(key, &label, svg)
                .icon_size(ICON_MD)
                .ink(if hovered { fg_text() } else { muted() })
                .radius(RADIUS_SM),
            press,
        )
        .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(BOTS_HEAD_H))
        .align(Align::Center)
        .child(toggle)
        .child(action(
            "sidebar.bots.search",
            tr("settings_a.bot_sidebar.search_placeholder"),
            icons::svg(AppIcon::Search),
            State::bots_toggle_sidebar_search,
        ))
        .child(action(
            "sidebar.bots.new",
            tr("shell.sidebar.new_bot"),
            icons::svg(AppIcon::Plus),
            State::bots_open_new,
        ))
}

/// The scrolled list of bot rows.
fn list(state: &State, title: &str, width: f32, height: f32) -> El {
    let (_, view_h) = state.bots_list_geometry(height);
    let inner = (width - 2.0 * SIDEBAR_INSET).max(40.0);
    let now = state.display_now_secs();
    let mut page = col()
        .size(Size::Fixed(width), Size::Fixed(view_h))
        .padding(Edges::xy(SIDEBAR_INSET, 0.0))
        .gap(BOT_GAP);
    let rows = state.bots_sidebar_visible_rows();
    for bot in &rows {
        page = page.child(bot_row(state, bot, inner, now));
        if state.bots_chats_open(&bot.id) {
            for chat in &bot.chats {
                page = page.child(chat_row(state, bot, chat, inner, now));
            }
            // With the list gap this leaves 8px between a chat group and the next bot.
            page = page.child(row().size(Size::Grow(1.0), Size::Fixed(0.0)));
        }
    }
    if rows.is_empty() {
        page = page.child(
            row()
                .key("sidebar.bots.nomatch")
                .size(Size::Grow(1.0), Size::Fixed(48.0))
                .align(Align::Center)
                .child(inline_empty(
                    &tr("settings_a.bot_sidebar.no_match"),
                    "",
                    inner,
                )),
        );
    }
    let hovered = state
        .input()
        .hovered
        .is_some_and(|key| key.starts_with("sidebar.bot"));
    col()
        .key("sidebar.bots")
        .role("list")
        .label(title.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(view_h))
        .child(scrollable_page_thumb(
            state,
            None,
            page,
            state.bots_sidebar_scroll(),
            width,
            view_h,
            width,
            hovered,
        ))
}

/// "5m" at the right edge of a line, with the width it takes.
fn time_label(at: u64, now: u64) -> (El, f32) {
    let text = if at > 0 {
        short_time_ago(at, now)
    } else {
        String::new()
    };
    let w = (text_width_px(&text, FS_CAPTION, false) + 1.0).ceil();
    (
        El::text(text, FS_CAPTION, muted()).size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
        w,
    )
}

fn avatar_tile(state: &State, bot: &BotRow) -> El {
    let mut tile = col().size(Size::Fixed(AVATAR), Size::Fixed(AVATAR)).child(
        crate::view::bot_avatar::avatar_for_bot(state, &bot.id, &bot.name, AVATAR),
    );
    if bot.sleeping {
        tile = tile.child(
            row()
                .key(format!("sidebar.bot.asleep.{}", bot.id))
                .role("img")
                .label(tr("settings_a.bot_sidebar.asleep"))
                .size(Size::Fixed(BADGE), Size::Fixed(BADGE))
                .radius(RADIUS_XS)
                .fill(sidebar_surface())
                .center()
                .absolute(AVATAR - 3.0 - BADGE / 2.0, AVATAR - 3.0 - BADGE / 2.0)
                .child(El::icon(MOON, ICON_SM, muted())),
        );
    }
    tile
}

fn bot_row(state: &State, bot: &BotRow, inner: f32, now: u64) -> El {
    let key = format!("sidebar.bot.{}", bot.id);
    let fold_key = format!("sidebar.bot.fold.{}", bot.id);
    let fold_hovered = is_hovered(state, &fold_key);
    let hovered = fold_hovered || is_hovered(state, &key);
    let text_w = (inner - ROW_PAD - AVATAR - AVATAR_GAP - STRIP).max(24.0);
    let (time, time_w) = time_label(bot.last_at, now);
    let weight = if bot.unread {
        lumen_framework::FontWeight::Bold
    } else {
        lumen_framework::FontWeight::Regular
    };
    let name = fit_text_weight(&bot.name, FS_BODY, (text_w - time_w - 8.0).max(8.0), weight);
    let ink = if bot.unread {
        fg_text()
    } else {
        fg_u8(ALPHA_STRONG)
    };
    let mut name_el = El::text(name, FS_BODY, if bot.paused { muted() } else { ink })
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY));
    if bot.unread {
        name_el = name_el.bold();
    }
    let preview = if !bot.preview.is_empty() {
        bot.preview.clone()
    } else if bot.paused {
        tr("automations.group.paused")
    } else if bot.running {
        tr("bots.listening")
    } else {
        tr("cleanup.filter.idle")
    };
    let preview = fit_text(&preview, FS_SMALL, (text_w - 2.0).max(8.0), false);
    let id = bot.id.clone();
    let main = crate::view::widgets::press::Pressable::new(key, bot.name.clone()).build(
        row()
            .role("listitem")
            .size(Size::Fixed(inner), Size::Fixed(BOT_ROW_H))
            .align(Align::Center)
            .gap(AVATAR_GAP)
            .padding(edges(ROW_PAD, 0.0, 0.0, 0.0))
            .radius(RADIUS_MD)
            .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
            .child(avatar_tile(state, bot))
            .child(
                col()
                    .size(Size::Fixed(text_w), Size::Fixed(TEXT_PAIR_H))
                    .child(
                        row()
                            .size(Size::Fixed(text_w), Size::Fixed(CONTROL_INNER))
                            .align(Align::Center)
                            .gap(SPACE_MD)
                            .child(name_el)
                            .child(time),
                    )
                    .child(
                        El::text(
                            preview,
                            FS_SMALL,
                            if bot.unread { fg_text() } else { muted() },
                        )
                        .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
            ),
        move |s: &mut State| s.bots_open(Some(&id)),
    );
    let open = state.bots_chats_open(&bot.id);
    let id = bot.id.clone();
    let mut strip = row()
        .size(Size::Fixed(STRIP), Size::Fixed(BOT_ROW_H))
        .radius(RADIUS_SM)
        .center()
        .absolute(inner - STRIP, 0.0)
        .then_if(fold_hovered, |el| el.fill(fg_u8(ALPHA_HOVER)));
    if hovered {
        strip = strip.child(disclosure_chevron(
            format!("{fold_key}.chevron"),
            open,
            ICON_MD,
            muted(),
        ));
    } else if bot.working {
        strip = strip.child(
            row()
                .key(format!("sidebar.bot.working.{}", bot.id))
                .role("img")
                .label(tr("settings_a.bot_sidebar.working"))
                .size(Size::Fixed(14.0), Size::Fixed(14.0))
                .center()
                .child(working_spinner(ICON_SM, t().warning)),
        );
    }
    let fold = crate::view::widgets::press::Pressable::new(
        fold_key,
        tr("settings_a.bot_sidebar.hover_open"),
    )
    .access(lumen_framework::AccessInfo::default().with_expanded(open))
    .build(strip, move |s: &mut State| s.bots_toggle_chats(&id));
    col()
        .size(Size::Grow(1.0), Size::Fixed(BOT_ROW_H))
        .child(main)
        .child(fold)
}

fn chat_row(state: &State, bot: &BotRow, chat: &BotChatRow, inner: f32, now: u64) -> El {
    let key = format!("sidebar.bot.chat.{}.{}", bot.id, chat.key);
    let hovered = is_hovered(state, &key);
    let title = if chat.title.is_empty() {
        tr("settings_a.bot_new.home_chat")
    } else {
        chat.title.clone()
    };
    let icon = match chat.platform {
        None => HOUSE,
        Some(_) => icons::svg(AppIcon::MessageSquare),
    };
    let mark = chat
        .platform
        .and_then(|kind| crate::view::brand_marks::mark_el(kind.slug(), ICON_SM, muted()))
        .unwrap_or_else(|| El::icon(icon, ICON_SM, muted()));
    let (mut trailing, mut trailing_w) = time_label(chat.last_at, now);
    if chat.working {
        trailing = working_spinner(ICON_SM, t().warning);
        trailing_w = 12.0;
    }
    let text_w = (inner - CHAT_INDENT - ICON_SM - 6.0 - ROW_PAD - trailing_w - 8.0).max(16.0);
    let shown = fit_text(&title, FS_SMALL, text_w, false);
    let bot_id = bot.id.clone();
    let home = chat.platform.is_none() && chat.key == "home";
    crate::view::widgets::press::Pressable::new(key, title).build(
        row()
            .role("listitem")
            .size(Size::Grow(1.0), Size::Fixed(BOT_CHAT_H))
            .padding(edges(CHAT_INDENT, 0.0, ROW_PAD, 0.0))
            .align(Align::Center)
            .gap(SPACE_SM)
            .radius(RADIUS_SM)
            .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER)))
            .child(mark)
            .child(
                El::text(shown, FS_SMALL, fg_text())
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(trailing),
        move |s: &mut State| {
            if home {
                s.bots_open_home_chat(&bot_id);
            } else {
                s.bots_open(Some(&bot_id));
            }
        },
    )
}
