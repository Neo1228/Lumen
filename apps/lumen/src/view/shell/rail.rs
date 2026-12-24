//! App rail, sidebar header and search row, and the session rows of the sidebar.

use crate::icons::{self, AppIcon};
use crate::state::FeatureFlag;
use crate::state::i18n::Arg;
use crate::state::{PageKind, Session, SettingsPane};
use crate::theme_tokens::{compact_density, dense, fg_u8};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::metrics::SEARCH_CARET_RESERVE_PX;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, tail_chars, text_width_px};
use crate::view::theme::{ALPHA_EDGE, ALPHA_TINT, RADIUS_CHIP, RADIUS_PILL, RADIUS_XXS};
use crate::view::theme::{ALPHA_SOFT, ICON_LG, ICON_SM, ICON_XS};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, LINE_H_MICRO, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XS, edges,
    fg_body, fg_text, frame_divider, muted, sidebar_surface, wash,
};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, keycap, sized_label, spacer,
};
use lumen_framework::FontWeight;

/// Titlebar over the sidebar column: the traffic-light
/// gutter, the app name, then the sidebar toggle right after it. The `titlebar-app-name` chip is
/// `ml-2px mr-4px px-6px` around a 12px semibold name (margins folded into padding: there is no
/// margin in the layout model).
pub(in crate::view) fn left_header(state: &State, width: f32) -> El {
    let sidebar_visible = state.panels().sidebar_width > 0.0
        && state.panels().sidebar_open
        && !state.page_fullscreen();
    // Traffic-light gutter (80) + the app-name chip's 2px margin and 6px padding. When the app
    // menu bar is shown, the traffic lights sit in that row, so the header row starts flush.
    let menu_bar_shown = crate::view::app_menu::menu_bar_height(state) > 0.0;
    let pad_left = if cfg!(target_os = "macos") && !menu_bar_shown {
        if state.page_fullscreen() {
            10.0
        } else if width >= 88.0 + 32.0 + 48.0 {
            88.0
        } else {
            80.0
        }
    } else {
        10.0
    };
    // Toggle and history pair keep their hit size: the gaps, then the right padding, give way
    // first when the column is at its narrowest.
    let spare = width - pad_left - 32.0 - 48.0;
    let (gap, pad_right) = if sidebar_visible {
        let gap = ((spare - 12.0) / 2.0).clamp(0.0, 10.0);
        (gap, (spare - 2.0 * gap).clamp(0.0, 12.0))
    } else {
        (10.0, 12.0)
    };
    let mut header = row()
        .key("titlebar.drag")
        .size(
            Size::Fixed(width),
            Size::Fixed(crate::theme_tokens::APP_HEADER_H),
        )
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .padding(edges(pad_left, 0.0, pad_right, 0.0))
        .gap(gap)
        .align(Align::Center)
        .clip();
    if sidebar_visible {
        // The name gives way when it would squeeze the toggle below its hit size: the gutter,
        // name, toggle, history pair and the 10px gaps all have to fit.
        let name_w = text_width_px("Lumen", FS_SMALL, true).ceil() + 1.0; // i18n-ignore
        let fits = width >= pad_left + name_w + 32.0 + 48.0 + 12.0 + 3.0 * 10.0 + 24.0;
        header = header
            .children(
                (state.pane_prefs().show_titlebar_app_name && fits).then(|| {
                    fixed_label_semibold(
                        "Lumen", // i18n-ignore
                        FS_SMALL,
                        t().worktree_sidebar_foreground,
                        16.0,
                    )
                }),
            )
            .child(sidebar_toggle_button(state))
            .child(spacer())
            .child(
                // The pair sits flush: two 24px buttons, as the back and forward arrows are.
                row()
                    .size(Size::Fixed(48.0), Size::Fixed(HISTORY_BUTTON_H))
                    .align(Align::Center)
                    .child(history_button(state, HistoryDir::Back))
                    .child(history_button(state, HistoryDir::Forward)),
            );
    } else if width > 48.0 {
        header = header.child(sidebar_toggle_button(state));
    }
    header
}

/// Width and height of a back or forward button: 22x20, a 12px arrow with `4px 5px` padding.
const HISTORY_BUTTON_W: f32 = 24.0;
const HISTORY_BUTTON_H: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::view) enum HistoryDir {
    Back,
    Forward,
}

/// Sidebar toggle button: 12px arrow, `4px 5px` padding, foreground colour
/// while enabled, muted at 45% when there is nowhere to go (the button then does nothing).
pub(in crate::view) fn history_button(state: &State, dir: HistoryDir) -> El {
    let (key, label, icon, enabled) = match dir {
        HistoryDir::Back => (
            "nav.history.back",
            tr("shell.rail.go_back"),
            AppIcon::ArrowLeft,
            state.can_go_back(),
        ),
        HistoryDir::Forward => (
            "nav.history.forward",
            tr("shell.rail.go_forward"),
            AppIcon::ArrowRight,
            state.can_go_forward(),
        ),
    };
    let hovered = enabled && is_hovered(state, key);
    let tint = if hovered {
        fg_text()
    } else if enabled {
        t().worktree_sidebar_foreground
    } else {
        crate::theme_tokens::mix(muted(), sidebar_surface(), 45.0)
    };
    let mut button = crate::view::widgets::press::Pressable::new(key, &label)
        .frame(row())
        .size(Size::Fixed(HISTORY_BUTTON_W), Size::Fixed(HISTORY_BUTTON_H))
        .radius(RADIUS_XS)
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .center()
        .child(El::icon(icons::svg(icon), ICON_SM, tint));
    button = match dir {
        _ if !enabled => button.focusable(false),
        HistoryDir::Back => button.on_press(|s: &mut State| s.go_back()),
        HistoryDir::Forward => button.on_press(|s: &mut State| s.go_forward()),
    };
    button
}

pub(in crate::view) fn sidebar_toggle_button(state: &State) -> El {
    let hovered = is_hovered(state, "nav.sidebar_toggle");
    crate::view::widgets::press::Pressable::new(
        "nav.sidebar_toggle",
        tr("shell.rail.toggle_sidebar"),
    )
    .frame(row())
    .size(Size::Fixed(32.0), Size::Fixed(24.0))
    // main.css:2793 `.sidebar-toggle`: padding 4px 8px around a 16px glyph, radius 4px,
    // muted at rest and foreground + --accent fill on hover.
    .radius(RADIUS_XS)
    .fill(if hovered {
        t().accent
    } else {
        Color::TRANSPARENT
    })
    .center()
    .on_press(|s: &mut State| s.toggle_sidebar())
    .child(sidebar_icon(if hovered { fg_text() } else { muted() }))
}

pub(in crate::view) fn sidebar_icon(color: Color) -> El {
    El::icon(icons::svg(AppIcon::SidebarToggle), ICON_LG, color)
}

pub(in crate::view) fn rail(state: &State, height: f32) -> El {
    let mut rail = col()
        .role("toolbar")
        .label(tr("sidebar_home.rail.navigation"))
        .size(
            Size::Fixed(crate::theme_tokens::RAIL_W),
            Size::Fixed(height),
        )
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .padding(Edges {
            left: 0.0,
            top: 8.0,
            right: 0.0,
            bottom: 4.0,
        })
        .gap(14.0)
        .align(Align::Center);
    // AppRailFrame `after:right-0`: a 1px divider on the rail's right edge (x=39), inset 10px
    // from the top and bottom, in the worktree-sidebar border color.
    rail = rail.child(
        col()
            .size(Size::Fixed(1.0), Size::Fixed((height - 20.0).max(0.0)))
            .fill(frame_divider())
            .absolute(crate::theme_tokens::RAIL_W - 1.0, 2.0), // 10px inset less the rail's 8px top padding
    );
    let shown = state.rail_shown(height);
    let activity = state.feature_enabled(FeatureFlag::ActivityCenter);
    let current = current_rail_key(state, shown);
    let rail_hovered = state
        .input()
        .hovered
        .is_some_and(|key| key.starts_with("rail."));
    let handle_y = auto_hide_handle_y(state, shown, height);
    rail = rail
        .child(rail_button(
            state,
            "rail.workspaces",
            nav_icons::LAYERS,
            current == "rail.workspaces",
            &tr("settings_a.rail.workspaces"),
            |s: &mut State| {
                // From a page this returns to the chat; on the chat it toggles the sidebar.
                if s.page().is_some() {
                    s.close_open_page();
                } else {
                    s.toggle_sidebar();
                }
            },
        ))
        .children(activity.then(|| {
            rail_button(
                state,
                "rail.inbox",
                icons::svg(AppIcon::Inbox),
                current == "rail.inbox",
                &tr("shell.rail.inbox"),
                |s: &mut State| s.toggle_inbox(),
            )
        }))
        .children(shown[0].then(|| {
            rail_button(
                state,
                "rail.tasks",
                nav_icons::LIST,
                current == "rail.tasks",
                &tr("shell.rail.tasks"),
                |s: &mut State| s.open_tasks(),
            )
        }))
        .children(shown[1].then(|| {
            rail_button(
                state,
                "rail.automations",
                nav_icons::CALENDAR_CLOCK,
                current == "rail.automations",
                &tr("shell.rail.automations"),
                |s: &mut State| s.open_automations_page(),
            )
        }))
        .children(
            (shown[2] && state.pane_prefs().show_artifacts_button).then(|| {
                rail_button(
                    state,
                    "rail.artifacts",
                    icons::svg(AppIcon::Files),
                    current == "rail.artifacts",
                    &tr("artifacts.title"),
                    |s: &mut State| s.open_artifacts_page(),
                )
            }),
        )
        .children(
            (shown[3] && state.pane_prefs().show_skills_button).then(|| {
                rail_button(
                    state,
                    "rail.skills",
                    icons::svg(AppIcon::Brain),
                    current == "rail.skills",
                    &tr("settings_a.skills.page_title"),
                    |s: &mut State| s.open_skills_page(),
                )
            }),
        )
        .children(
            (shown[4] && state.pane_prefs().show_plugins_button).then(|| {
                rail_button(
                    state,
                    "rail.plugins",
                    icons::svg(AppIcon::Plug),
                    current == "rail.plugins",
                    &tr("settings.plugins"),
                    |s: &mut State| s.show_settings_pane(SettingsPane::Plugins),
                )
            }),
        )
        .children(
            (shown[5] && state.pane_prefs().show_mobile_button).then(|| {
                rail_button(
                    state,
                    "rail.mobile",
                    icons::svg(AppIcon::Globe),
                    current == "rail.mobile",
                    &tr("settings_a.mobile_page.page_title"),
                    |s: &mut State| s.open_mobile_page(),
                )
            }),
        )
        .child(rail_button(
            state,
            "rail.more",
            nav_icons::ELLIPSIS,
            current == "rail.more",
            &tr("shell.rail.more"),
            |s: &mut State| {
                // Beside the button: the rail starts under the title bar, pads 8px and spaces its
                // 28px buttons 14px apart; More follows the buttons above it.
                let shown = s.rail_shown(s.sidebar_height());
                let prefs = s.pane_prefs();
                let above = 1
                    + usize::from(s.feature_enabled(FeatureFlag::ActivityCenter))
                    + usize::from(shown[0] && prefs.show_tasks_button)
                    + usize::from(shown[1] && prefs.show_automations_button)
                    + usize::from(shown[2] && prefs.show_artifacts_button)
                    + usize::from(shown[3] && prefs.show_skills_button)
                    + usize::from(shown[4] && prefs.show_plugins_button)
                    + usize::from(shown[5] && prefs.show_mobile_button);
                let body_top =
                    s.panels().viewport.1 - lumen_core::layout::STATUS_H - s.sidebar_height();
                let y = (body_top + 8.0 + above as f32 * 42.0).max(8.0);
                s.handle_context(
                    crate::theme_tokens::RAIL_W + 4.0,
                    y,
                    Some("rail.more".into()),
                );
            },
        ))
        .child(spacer())
        .children(shown[6].then(|| {
            rail_button(
                state,
                "rail.reveal",
                nav_icons::CROSSHAIR,
                false,
                &tr("shell.rail.reveal"),
                |s: &mut State| s.reveal_active_workspace(),
            )
        }))
        .child(account_avatar(state))
        .child(rail_button(
            state,
            "rail.account",
            icons::svg(AppIcon::Settings),
            current == "rail.account",
            &tr("shell.rail.settings"),
            |s: &mut State| {
                let body_top =
                    s.panels().viewport.1 - lumen_core::layout::STATUS_H - s.sidebar_height();
                let y = (body_top + s.sidebar_height() - 36.0).max(8.0);
                s.handle_context(
                    crate::theme_tokens::RAIL_W + 4.0,
                    y,
                    Some("rail.account".into()),
                );
            },
        ))
        .child(
            crate::view::widgets::press::Pressable::new(
                "rail.auto_hide",
                tr("shell.rail.auto_hide"),
            )
            .rest(Color::TRANSPARENT)
            .access(
                lumen_framework::AccessInfo::default()
                    .with_pressed(state.pane_prefs().rail_auto_hide),
            )
            .build(
                row()
                    .size(Size::Fixed(24.0), Size::Fixed(40.0))
                    .center()
                    .absolute(crate::theme_tokens::RAIL_W - 20.0, handle_y)
                    .child(
                        row()
                            .size(Size::Fixed(18.0), Size::Fixed(24.0))
                            .radius(RADIUS_LG)
                            .fill(if is_hovered(state, "rail.auto_hide") {
                                fg_u8(ALPHA_EDGE)
                            } else if rail_hovered {
                                fg_u8(ALPHA_SOFT)
                            } else {
                                Color::TRANSPARENT
                            })
                            .center()
                            .children(rail_hovered.then(|| {
                                El::icon(
                                    icons::svg(if state.pane_prefs().rail_auto_hide {
                                        AppIcon::Pin
                                    } else {
                                        AppIcon::ChevronLeft
                                    }),
                                    ICON_XS,
                                    muted(),
                                )
                            })),
                    ),
                |s: &mut State| s.toggle_rail_auto_hide(),
            ),
        );
    rail
}

/// The active account as a lettered circle; pressing it opens the account switcher.
fn account_avatar(state: &State) -> El {
    let name = state.account_active_name();
    let letter = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    let label = tr_args("shell.status.accounts", &[("name", Arg::Str(&name))]);
    let hovered = is_hovered(state, "rail.profile");
    // Wide letters ('W', 'M') outgrow the automatic estimate.
    let letter_w = text_width_px(&letter, FS_SMALL, true).ceil() + 1.0;
    crate::view::widgets::press::Pressable::new("rail.profile", label)
        .rest(Color::TRANSPARENT)
        .build(
            row()
                .size(Size::Fixed(28.0), Size::Fixed(28.0))
                .center()
                .child(
                    row()
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
                        .radius(RADIUS_PILL)
                        .fill(fg_u8(if hovered { ALPHA_EDGE } else { ALPHA_SOFT }))
                        .center()
                        .child(
                            El::text(letter, FS_SMALL, fg_text())
                                .semibold()
                                .size(Size::Fixed(letter_w), Size::Fixed(16.0)),
                        ),
                ),
            |s: &mut State| s.toggle_accounts_panel(),
        )
}

/// Top of the auto-hide handle in the rail's content box: centred, but moved into the gap
/// between the top and bottom button stacks (28px buttons, 14px apart) when centre is taken.
fn auto_hide_handle_y(state: &State, shown: [bool; 7], height: f32) -> f32 {
    let prefs = state.pane_prefs();
    let top = 2
        + usize::from(state.feature_enabled(FeatureFlag::ActivityCenter))
        + [
            shown[0],
            shown[1],
            shown[2] && prefs.show_artifacts_button,
            shown[3] && prefs.show_skills_button,
            shown[4] && prefs.show_plugins_button,
            shown[5] && prefs.show_mobile_button,
        ]
        .into_iter()
        .filter(|visible| *visible)
        .count();
    let bottom = 2 + usize::from(shown[6]);
    let below_top = top as f32 * 42.0 - 10.0;
    // 12px of rail padding, the bottom stack, 4px of air and the 40px handle.
    let above_bottom = height - 12.0 - (bottom as f32 * 42.0 - 14.0) - 44.0;
    (height / 2.0 - 20.0)
        .max(below_top)
        .min(above_bottom)
        .max(8.0)
}

/// The rail button that stands for the route, so exactly one is active. A destination without a
/// button of its own (Stats, History, Dashboard, a hidden button) belongs to More.
fn current_rail_key(state: &State, shown: [bool; 7]) -> &'static str {
    let Some(page) = state.page() else {
        return "rail.workspaces";
    };
    match page {
        PageKind::Inbox => "rail.inbox",
        PageKind::Tasks if shown[0] => "rail.tasks",
        PageKind::Automations if shown[1] => "rail.automations",
        PageKind::Artifacts if shown[2] => "rail.artifacts",
        PageKind::Skills if shown[3] => "rail.skills",
        PageKind::Mobile if shown[5] => "rail.mobile",
        PageKind::Settings if shown[4] && state.settings_ui().pane() == SettingsPane::Plugins => {
            "rail.plugins"
        }
        PageKind::Settings => "rail.account",
        _ => "rail.more",
    }
}

/// The unread dot's blue: the sidebar's `bg-unread` token.
fn unread_blue() -> Color {
    crate::view::brand::UNREAD_DOT.get()
}

pub(in crate::view) fn rail_button(
    state: &State,
    key: &str,
    icon: &'static str,
    active: bool,
    label: &str,
    action: fn(&mut State),
) -> El {
    let hovered = is_hovered(state, key);
    // App rail: inactive icons are muted-foreground at 80% opacity, active icon is foreground.
    let color = if active {
        fg_text()
    } else {
        crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0)
    };
    let unread = key == "rail.inbox" && state.inbox_attention();
    let label_text = if unread && state.unread_count() > 0 {
        tr_args(
            "shell.rail.inbox_unread",
            &[("n", Arg::Usize(state.unread_count()))],
        )
    } else {
        label.to_owned()
    };
    // A popup opener and a one-shot action are plain buttons; the page buttons mark the current
    // page, which is not a toggle state.
    let access = match key {
        "rail.more" | "rail.account" => lumen_framework::AccessInfo::default()
            .with_menu_popup()
            .with_current(active),
        _ => lumen_framework::AccessInfo::default().with_current(active),
    };
    let mut button = crate::view::widgets::press::Pressable::new(key, label_text)
        .access(access)
        .build(
            row()
                .size(Size::Fixed(28.0), Size::Fixed(28.0))
                .radius(RADIUS_MD)
                .center()
                .child(El::icon(icons::stroke_width(icon, 1.75), ICON_LG, color))
                .then_if(unread, |button| {
                    // A 7px blue dot 5px from the button's top and right edges, ringed 2px in the
                    // sidebar colour so it reads over the glyph.
                    button.child(
                        row()
                            .size(Size::Fixed(11.0), Size::Fixed(11.0))
                            .absolute(14.0, 3.0)
                            .fill(sidebar_surface())
                            .radius(RADIUS_SM)
                            .center()
                            .child(
                                row()
                                    .size(Size::Fixed(7.0), Size::Fixed(7.0))
                                    .fill(unread_blue())
                                    .radius(RADIUS_XS),
                            ),
                    )
                }),
            action,
        );
    if active {
        button = button.fill(fg_u8(ALPHA_TINT));
    } else if hovered {
        button = button.fill(fg_u8(ALPHA_SOFT));
    }
    row()
        .size(Size::Fixed(crate::theme_tokens::RAIL_W), Size::Fixed(28.0))
        .center()
        .child(button)
}

pub(in crate::view) fn sidebar_search_row(state: &State, width: f32) -> El {
    let query = state.input().search;
    let preedit = state.input().search_preedit;
    let raw_label = if state.input().searching {
        if query.is_empty() && preedit.is_empty() {
            tr("shell.rail.search_placeholder")
        } else {
            let mut shown = String::with_capacity(query.len() + preedit.len());
            shown.push_str(query);
            shown.push_str(preedit);
            tail_chars(&shown, 28)
        }
    } else {
        tr("shell.rail.search")
    };
    let searching = state.input().searching;
    let hovered = is_hovered(state, "nav.search");
    // The search shortcut appears on hover, as a keycap after the label.
    let shortcut = (!searching && state.input().search.is_empty() && hovered)
        .then(|| state.shortcut_label("sidebar.search.toggle"))
        .filter(|label| !label.is_empty());
    let shortcut_w = shortcut
        .as_deref()
        .map_or(0.0, |label| text_width_px(label, 10.0, false) + 16.0 + 8.0);
    let cursor_w = if searching {
        SEARCH_CARET_RESERVE_PX
    } else {
        0.0
    };
    let has_clear = !state.input().search.is_empty();
    let clear_w = if has_clear { 24.0 } else { 0.0 };
    let children: f32 = 2.0
        + if searching { 1.0 } else { 0.0 }
        + if has_clear { 2.0 } else { 0.0 }
        + if shortcut.is_some() { 2.0 } else { 0.0 };
    let content_w = (width - 16.0).max(24.0);
    let gaps = (children - 1.0).max(0.0) * 8.0;
    let label_budget = (content_w - 16.0 - cursor_w - clear_w - shortcut_w - gaps - 2.0).max(0.0);
    let text_label = if label_budget > 4.0 {
        fit_text(&raw_label, FS_BODY, label_budget, false)
    } else {
        String::new()
    };
    // Sidebar nav rows: `px-2 gap-2 text-[13px] font-medium` in the sidebar
    // foreground at 60%, 16px icon; the typed query reads at full foreground.
    let fg = t().worktree_sidebar_foreground;
    let tone = if searching { fg_text() } else { wash(fg, 153) };
    // The magnifier is the sidebar foreground at 30% over the field (blended here: the icon
    // renderer composites alpha in linear light).
    let icon_tone = if searching {
        fg_text()
    } else {
        let field =
            crate::theme_tokens::mix(fg, sidebar_surface(), if hovered { 8.6 } else { 5.1 });
        crate::theme_tokens::mix(fg, field, 30.0)
    };
    crate::view::widgets::press::Pressable::new("nav.search", tr("shell.rail.search"))
        .rest(if hovered {
            fg_u8(ALPHA_TINT)
        } else {
            fg_u8(ALPHA_SOFT)
        })
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(dense(32.0, 28.0)))
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .child(El::icon(icons::svg(AppIcon::Search), ICON_LG, icon_tone))
                .then_if(!text_label.is_empty(), |row_el| {
                    row_el.child(fixed_label_medium(&text_label, FS_BODY, tone, 18.0))
                })
                .then_if(shortcut.is_some(), |row_el| {
                    row_el
                        .child(spacer())
                        .child(keycap(shortcut.as_deref().unwrap_or_default()))
                })
                .then_if(searching, |row_el| {
                    row_el.child(
                        row()
                            .size(Size::Fixed(1.5), Size::Fixed(LINE_H_MICRO))
                            .fill(fg_text())
                            .radius(RADIUS_XXS),
                    )
                })
                .then_if(!state.input().search.is_empty(), |row_el| {
                    let clear_hovered = is_hovered(state, "nav.search.clear");
                    row_el
                        .child(spacer())
                        .child(crate::view::widgets::controls::icon_button(
                            state,
                            IconButtonSpec::new(
                                "nav.search.clear",
                                &tr("shell.rail.clear_search"),
                                icons::svg(AppIcon::Close),
                            )
                            .icon_size(ICON_SM)
                            .ink(if clear_hovered { fg_text() } else { muted() })
                            .fill(if clear_hovered {
                                fg_u8(ALPHA_TINT)
                            } else {
                                Color::TRANSPARENT
                            })
                            .radius(RADIUS_SM),
                            |s: &mut State| s.clear_search(),
                        ))
                }),
            |s: &mut State| s.focus_search(),
        )
}

/// The compact text button that clears an empty-state sidebar search.
pub(in crate::view) fn clear_search_button(state: &State, key: &str) -> El {
    let hovered = is_hovered(state, key);
    let label = tr("shell.rail.clear_search");
    if state.layout_widths().sidebar < 180.0 {
        // A narrow sidebar folds the label to a 24px close target; the accessible name stays.
        return crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(key, &label, icons::svg(AppIcon::Close))
                .icon_size(ICON_SM)
                .ink(if hovered { fg_text() } else { muted() })
                .fill(if hovered {
                    fg_u8(ALPHA_TINT)
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM),
            |s: &mut State| s.clear_search(),
        );
    }
    let label_w = (text_width_px(&label, FS_TINY, false) + 1.0).ceil();
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .rest(if hovered {
            fg_u8(ALPHA_TINT)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(label_w + 12.0), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .center()
                .child(fixed_label_medium(
                    &label,
                    FS_TINY,
                    if hovered { fg_text() } else { muted() },
                    15.0,
                )),
            |s: &mut State| s.clear_search(),
        )
}

pub(in crate::view) fn session_row(
    state: &State,
    index: usize,
    session: &Session,
    width: f32,
) -> El {
    let selected = state.active_index() == index;
    let unread = session.unread && !selected;
    let status = state.session_state(index);
    let dot = status.and_then(crate::view::shell::workspaces::mark_dot);
    let age = crate::view::shell::workspaces::elapsed_label(
        (session.updated > 0).then_some(session.updated),
    );
    let age_w = text_width_px(&age, FS_TINY, false) + 4.0;
    let marks = [unread, dot.is_some()].iter().filter(|on| **on).count();
    let title_budget = (width - 40.0 - age_w - 14.0 * marks as f32).max(60.0);
    let shown = State::display_session_title(&session.title);
    let title = fit_text(&shown, FS_BODY, title_budget, selected);
    let row_key = format!("session.{index}");
    let hovered = is_hovered(state, &row_key);
    let mut row_el = crate::view::widgets::press::Pressable::new(row_key, shown).build(
        row()
            .role("listitem")
            .checked(selected)
            .size(
                Size::Grow(1.0),
                Size::Fixed(if compact_density() { 32.0 } else { 38.0 }),
            )
            .radius(RADIUS_LG)
            .padding(Edges::xy(8.0, 0.0))
            .gap(8.0)
            .align(Align::Center),
        move |s: &mut State| s.select_session(index),
    );
    // main.css:3272-3296 v2 card: active = worktree-sidebar-foreground 9% (dark) / 7.5% (light)
    // (capture ~#3c3c3c); hover = 5.5% (dark) / 4.5% (light), `.worktree-sidebar-card-hover`.
    let dark = t().dark;
    if selected {
        row_el = row_el.fill(fg_u8(if dark { 23 } else { 19 }));
    } else if hovered {
        row_el = row_el.fill(fg_u8(if dark { 14 } else { 11 }));
    }
    if let (Some(color), Some(status)) = (dot, status) {
        row_el = row_el.child(
            row()
                .key(format!("session.{index}.state"))
                .role("img")
                .label(crate::view::shell::workspaces::mark_state_label(status))
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .fill(color)
                .radius(RADIUS_CHIP),
        );
    }
    row_el = row_el.child(sized_label(
        title,
        FS_BODY,
        if selected || unread {
            fg_text()
        } else {
            fg_body()
        },
        19.0,
        if selected || unread {
            FontWeight::Medium
        } else {
            FontWeight::Regular
        },
        selected,
    ));
    row_el = row_el.child(spacer());
    if unread {
        row_el = row_el.child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .fill(t().chat_unread)
                .radius(RADIUS_CHIP),
        );
    }
    row_el.child(
        fixed_label(&age, FS_TINY, muted(), 16.0).size(Size::Fixed(age_w), Size::Fixed(16.0)),
    )
}
