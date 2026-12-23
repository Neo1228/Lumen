//! Browser pane: agent browser use, home page, search engine, zoom, memory saver and browsing data.

use crate::state::i18n::Arg;
use crate::state::{BrowserClearKind, SearchEngine, SettingsField};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, muted_line, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row,
};
use crate::view::text::fit_text;
use crate::view::theme::{FS_BODY, FS_LABEL, FS_LG, FS_SMALL, ICON_MD, RADIUS_MD};

const ZOOMS: [(&str, &str); 7] = [
    ("50%", "50%"),
    ("75%", "75%"),
    ("90%", "90%"),
    ("100%", "100%"),
    ("110%", "110%"),
    ("125%", "125%"),
    ("150%", "150%"),
];
const MEMORY_MINUTES: [&str; 4] = ["15 minutes", "30 minutes", "1 hour", "4 hours"];
const USER_AGENTS: [(&str, &str); 3] = [
    ("Native", "Use the built-in browser identity."),
    (
        "Clean",
        "Trim the client hints and platform details pages can read.",
    ),
    ("Custom", "Send a fixed user agent for new pages."),
];
const ROUTING: [&str; 3] = [
    "Open in Lumen",
    "Open in the system browser",
    "Ask each time",
];
const PLACEMENT: [&str; 3] = ["Split beside the current pane", "New tab", "New window"];
const LINK_CLICK: [&str; 3] = ["Show actions", "Open link", "Use default behavior"];
const PROFILE_NEW: [&str; 2] = ["Share the Default profile", "Give each worktree a profile"];
const REMOTE: [&str; 2] = ["Open in this computer's browser", "Open on the remote host"];

const PROMPTS: [&str; 3] = [
    "Using the Lumen CLI, open https://github.com/notifications and click the first unread pull request.",
    "Take a screenshot of my open Linear board with the Lumen CLI and tell me what's blocked.",
    "With the Lumen CLI, go to our staging app, log in (my cookies are imported), and verify the checkout flow works.",
];

/// The "Try it" card: a heading, a hint and one quoted prompt per row with a copy button.
fn prompt_starters(state: &State, cols: SettingsCols, kp: &str) -> El {
    use crate::icons::{self, AppIcon};
    use crate::view::theme::{fg_text, muted, over};
    use crate::view::widgets::{fixed_label, fixed_label_medium, ghost_svg_button, prompt_card};
    const PAD: f32 = 16.0;
    const BOX_PAD_X: f32 = 12.0;
    const BOX_PAD_Y: f32 = 8.0;
    const LINE_H: f32 = 16.0;
    let card = t().card;
    let faded = |color: Color, percent: u32, base: Color| {
        over(
            crate::view::theme::wash(color, (u32::from(color.a) * percent / 100).min(255) as u8),
            base,
        )
    };
    let inner_w = cols.content_w - 2.0 * PAD - 2.0;
    let text_w = (inner_w - 2.0 - 2.0 * BOX_PAD_X - 8.0 - 24.0).max(120.0);
    let hint = tr(
        "Paste any of these into Claude Code, Codex, or another agent in a project where the skill is installed.",
    );
    let mut list = col().size(Size::Grow(1.0), Size::Fixed(0.0)).gap(8.0);
    let mut list_h = 0.0;
    for (i, prompt) in PROMPTS.iter().enumerate() {
        let quoted = format!("\u{201c}{prompt}\u{201d}");
        let lines = crate::view::text::wrap_to_width(&quoted, 11.0, text_w, false);
        let text_owned = (*prompt).to_owned();
        let copy = ghost_svg_button(
            state,
            icons::svg(AppIcon::Copy),
            format!("{kp}settings.browser.prompt.{i}"),
            tr("Copy prompt starter"),
            14.0,
            false,
            move |s: &mut State| s.copy_text(&text_owned, "prompt"),
        );
        let card_el = prompt_card(
            &lines,
            11.0,
            LINE_H,
            BOX_PAD_X,
            BOX_PAD_Y,
            faded(t().background, 60, card),
            faded(t().border, 50, card),
            copy,
        );
        let card_h = match card_el.style.height {
            Size::Fixed(h) => h,
            _ => 0.0,
        };
        list_h += card_h + if i > 0 { 8.0 } else { 0.0 };
        list = list.child(card_el);
    }
    let hint_lines = crate::view::text::wrap_to_width(&hint, 12.0, inner_w, false);
    let hint_h = 16.0 * hint_lines.len().max(1) as f32;
    let mut hint_col = col().size(Size::Grow(1.0), Size::Fixed(hint_h));
    for line in &hint_lines {
        hint_col = hint_col.child(fixed_label(line, 12.0, muted(), 16.0));
    }
    let height = PAD + 20.0 + 4.0 + hint_h + 12.0 + list_h + PAD;
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges::xy(0.0, PAD))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(8.0)
                .child(El::icon(icons::svg(AppIcon::Sparkles), ICON_MD, muted()))
                .child(fixed_label_medium(
                    &tr("Try it — example prompts"),
                    14.0,
                    fg_text(),
                    20.0,
                )),
        )
        .child(row().size(Size::Grow(1.0), Size::Fixed(4.0)))
        .child(hint_col)
        .child(row().size(Size::Grow(1.0), Size::Fixed(12.0)))
        .child(list)
}

fn indexed<'a>(
    labels: &'a [&'a str],
    prefix: &'a str,
    current: u8,
) -> Vec<(&'a str, String, bool, u8)> {
    labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            (
                *label,
                format!("settings.{prefix}.{i}"),
                current as usize == i,
                i as u8,
            )
        })
        .collect()
}

fn as_refs<'a>(owned: &'a [(&'a str, String, bool, u8)]) -> Vec<(&'a str, &'a str, bool, u8)> {
    owned
        .iter()
        .map(|(label, key, selected, value)| (*label, key.as_str(), *selected, *value))
        .collect()
}

/// Computer Use pane: agent desktop control, permission helper rows and the kill switch.
pub(super) fn computer_use_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let mut rows = vec![settings_group_marker("a11y_i18n.settings.computer_use")];
    let current_os = lumen_computer::TargetOs::current();
    rows.push(anchored(
        state,
        kp,
        "computer-use",
        settings_switch_row(
            state,
            cols,
            "Computer use",
            "settings_a.computer.desc",
            prefs.computer_use,
            &format!("{kp}settings.computer.use"),
            State::set_computer_use,
        ),
    ));
    if prefs.computer_use {
        let steps = lumen_computer::permission_steps(current_os);
        rows.push(settings_action_row(
            cols,
            "settings_a.computer.summary_title",
            &format!(
                "{} {}",
                tr("settings_a.computer.summary_desc"),
                tr_args(
                    "settings_a.computer.required",
                    &[("n", Arg::Usize(steps.len()))],
                )
            ),
            vec![action_button(
                state,
                kp,
                "computer.refresh",
                "settings_a.computer.refresh",
                |s| s.privacy_refresh_permissions(),
            )],
        ));
        rows.push(settings_action_row(
            cols,
            "settings_a.computer.skill_title",
            "settings_a.computer.skill_desc",
            vec![action_button(
                state,
                kp,
                "computer.skill.open",
                "automations.run.open",
                |s: &mut State| s.open_skills_page(),
            )],
        ));
        rows.push(settings_switch_row(
            state,
            cols,
            "Ask before each action",
            "Show an approval card naming the action, its target or text, and wait for your answer.",
            prefs.computer_ask_each_action,
            &format!("{kp}settings.computer.ask"),
            State::set_computer_ask_each_action,
        ));
        for step in lumen_computer::permission_steps(current_os) {
            let mut controls = Vec::new();
            if step.deep_link.is_some() {
                let step_id = step.id;
                controls.push(action_button(
                    state,
                    kp,
                    &format!("computer.perm.{}", step.id),
                    "Open System Settings",
                    move |s| s.open_computer_permission_settings(step_id),
                ));
            }
            if let Some(command) = step.reset_command.clone() {
                controls.push(action_button(
                    state,
                    kp,
                    &format!("computer.reset.{}", step.id),
                    "settings_a.computer.reset_access",
                    move |s| s.copy_text(&command, "reset command"),
                ));
            }
            rows.push(settings_action_row(
                cols,
                step.title,
                &step.detail,
                controls,
            ));
        }
        let helpers = state.computer_helper_status();
        let found: Vec<&str> = helpers
            .iter()
            .filter(|(_, present)| *present)
            .map(|(name, _)| *name)
            .collect();
        let missing: Vec<&str> = helpers
            .iter()
            .filter(|(_, present)| !*present)
            .map(|(name, _)| *name)
            .collect();
        rows.push(settings_info_row(
            "Helper programs",
            tr_args(
                "state.computer.helpers",
                &[
                    ("found", Arg::Str(&names_or_none(&found))),
                    ("missing", Arg::Str(&names_or_none(&missing))),
                ],
            ),
        ));
        let chord = prefs.computer_kill_chord.clone();
        rows.push(settings_action_row(
            cols,
            "Kill switch",
            &tr_args(
                "state.computer.kill_desc",
                &[("chord", Arg::Str(chord.trim_end_matches('.')))],
            ),
            vec![if state.computer_kill_switch_engaged() {
                action_button(state, kp, "computer.kill.release", "Release", |s| {
                    s.release_computer_kill_switch();
                })
            } else {
                action_button(
                    state,
                    kp,
                    "computer.kill.engage",
                    "Stop computer use",
                    |s| {
                        s.engage_computer_kill_switch();
                    },
                )
            }],
        ));
        rows.push(settings_info_row(
            "Screenshots are not redacted",
            lumen_computer::SCREENSHOT_SECRET_WARNING.to_owned(),
        ));
    }
    rows
}

pub(super) fn browser_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.pane_prefs();
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 80.0).max(80.0)
    } else {
        214.0 + 20.0
    };
    let engine = state.browser_search_engine();
    let keys: Vec<String> = SearchEngine::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("settings.browser.engine.{index}"))
        .collect();
    let options: Vec<(&str, &str, bool, SearchEngine)> = SearchEngine::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                keys[index].as_str(),
                engine == *choice,
                *choice,
            )
        })
        .collect();
    let zoom_labels: Vec<&str> = ZOOMS.iter().map(|(label, _)| *label).collect();
    let zoom_owned = indexed(&zoom_labels, "browser.zoom.opt", prefs.browser_zoom);
    let zoom_opts = as_refs(&zoom_owned);
    let minutes_owned = indexed(
        &MEMORY_MINUTES,
        "browser.memory.opt",
        prefs.browser_memory_minutes,
    );
    let minutes_opts = as_refs(&minutes_owned);
    let ua_labels: Vec<&str> = USER_AGENTS.iter().map(|(label, _)| *label).collect();
    let ua_owned = indexed(&ua_labels, "browser.ua.opt", prefs.browser_user_agent);
    let ua_opts = as_refs(&ua_owned);
    let route_owned = indexed(&ROUTING, "browser.routing.opt", prefs.browser_link_routing);
    let route_opts = as_refs(&route_owned);
    let place_owned = indexed(
        &PLACEMENT,
        "browser.placement.opt",
        prefs.browser_open_placement,
    );
    let place_opts = as_refs(&place_owned);
    let plain_owned = indexed(&LINK_CLICK, "browser.plain.opt", prefs.browser_plain_click);
    let plain_opts = as_refs(&plain_owned);
    let middle_owned = indexed(
        &LINK_CLICK,
        "browser.middle.opt",
        prefs.browser_middle_click,
    );
    let middle_opts = as_refs(&middle_owned);
    let profile_owned = indexed(
        &PROFILE_NEW,
        "browser.profile.opt",
        prefs.browser_profile_new_tabs,
    );
    let profile_opts = as_refs(&profile_owned);
    let remote_owned = indexed(
        &REMOTE,
        "browser.remote.opt",
        prefs.browser_remote_workspaces,
    );
    let remote_opts = as_refs(&remote_owned);
    let ssh_owned = indexed(&REMOTE, "browser.ssh.opt", prefs.browser_ssh_workspaces);
    let ssh_opts = as_refs(&ssh_owned);
    let mut rows = vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "browser-agent-use",
            settings_switch_row(
                state,
                cols,
                "settings_a.browser.agent_use_title",
                "settings_a.browser.agent_use_desc",
                prefs.browser_agent_use,
                &format!("{kp}settings.browser.agent_use"),
                State::set_browser_agent_use,
            ),
        ),
    ];
    if prefs.browser_agent_use {
        rows.push(settings_action_row(
            cols,
            "Use an existing browser session",
            "Computer Use can control local apps and use existing browser sessions. Install the Lumen Computer Use skill and grant privacy permissions on macOS.",
            vec![action_button(
                state,
                kp,
                "browser.session.open",
                "Open computer use",
                |s| {
                    s.show_settings_anchor(crate::state::SettingsPane::Browser, "computer-use");
                },
            )],
        ));
        rows.push(settings_action_row(
            cols,
            "Install browser use skill",
            "Install the Browser Use skill so agents can operate Lumen's browser.",
            vec![
                El::text(tr("Ready"), FS_LABEL, crate::view::theme::green())
                    .size(Size::Fixed(82.0), Size::Fixed(20.0)),
                action_button(state, kp, "browser.skill.recheck", "Re-check", |s| {
                    s.sync_agent_tools();
                    s.settings_show_note(&tr("Browser tools re-checked"));
                }),
            ],
        ));
        let stored = state.browser_imported_cookie_count();
        let mut description = tr("settings_a.browser.import_cookies_desc");
        if stored > 0 {
            description.push(' ');
            description.push_str(&tr_args(
                "settings.browser_cookies_count",
                &[("n", Arg::Usize(stored))],
            ));
        }
        let mut controls = vec![action_button(
            state,
            kp,
            "browser.cookies.dialog",
            if stored > 0 { "Re-import" } else { "Import" },
            |s| s.browser_dialog_open("cookies"),
        )];
        if stored > 0 {
            controls.push(action_button(
                state,
                kp,
                "browser.cookies.forget",
                "settings.browser_cookies_forget",
                |s| s.browser_forget_imported_cookies(),
            ));
        }
        rows.push(settings_action_row(
            cols,
            "Import browser cookies",
            &description,
            controls,
        ));
        rows.push(prompt_starters(state, cols, kp));
    }
    rows.push(settings_group_marker(""));
    rows.extend([
        anchored(
            state,
            kp,
            "browser-home",
            settings_action_row(
                cols,
                "Default home page",
                "Leave blank to open an empty tab.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::BrowserHome,
                        "https://google.com",
                        if cols.stacked { field_w } else { 208.0 },
                    ),
                    action_button(state, kp, "browser.home.save", "Save", |s| {
                        s.settings_save_browser_home();
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "search-engine",
            settings_select_row(
                state,
                small,
                "Default search engine",
                "Used for searches in the address bar.",
                &options,
                "browser_engine",
                kp,
                State::settings_set_search_engine,
            ),
        ),
        anchored(
            state,
            kp,
            "browser-zoom",
            settings_select_row(
                state,
                small,
                "Default zoom",
                "Zoom for sites you haven't zoomed yourself. Pages you zoom keep their own level.",
                &zoom_opts,
                "browser_zoom",
                kp,
                State::set_browser_zoom,
            ),
        ),
        anchored(
            state,
            kp,
            "browser-memory-saver",
            settings_switch_row(
                state,
                cols,
                "Memory Saver",
                "Unload inactive tabs to free memory. Reloading restores the page where you left it.",
                prefs.browser_memory_saver,
                &format!("{kp}settings.browser.memory_saver"),
                State::set_browser_memory_saver,
            ),
        ),
    ]);
    if prefs.browser_memory_saver {
        rows.push(settings_select_row(
            state,
            small,
            "Unviewed for",
            "Unload tabs after this much time without being viewed.",
            &minutes_opts,
            "browser_memory_minutes",
            kp,
            State::set_browser_memory_minutes,
        ));
    }
    rows.extend([
        settings_select_row(
            state,
            small,
            "Browser identity",
            "Set the user agent for pages rendered in Lumen's browser. Native keeps client hints intact.",
            &ua_opts,
            "browser_user_agent",
            kp,
            State::set_browser_user_agent,
        ),
    ]);
    if prefs.browser_user_agent == 2 {
        rows.push(settings_action_row(
            cols,
            "terminal_browser.identity.custom_label",
            "terminal_browser.identity.custom_desc",
            vec![
                text_field(
                    state,
                    kp,
                    SettingsField::BrowserUserAgent,
                    "terminal_browser.identity.custom_placeholder",
                    if cols.stacked { field_w } else { 208.0 },
                ),
                action_button(state, kp, "browser.ua.save", "Save", |s| {
                    s.settings_save_browser_custom_user_agent();
                }),
            ],
        ));
    }
    rows.extend([
        anchored(
            state,
            kp,
            "browser-site-permissions",
            settings_action_row(
                cols,
                "Site permissions",
                "Review site permissions for your camera, microphone, location, external apps and more.",
                vec![action_button(state, kp, "browser.permissions.open", "Manage", |s| {
                    s.browser_dialog_open("permissions");
                })],
            ),
        ),
        settings_select_row(
            state,
            small,
            "Link routing",
            "Open web links in Lumen. Sign-in pages still use your system browser.",
            &route_opts,
            "browser_link_routing",
            kp,
            State::set_browser_link_routing,
        ),
        settings_switch_row(
            state,
            cols,
            if prefs.browser_link_routing == 0 {
                "Hold Shift to open in your web browser"
            } else {
                "Hold Shift to open in Lumen"
            },
            if prefs.browser_link_routing == 0 {
                "Use ⌘⇧-click to open a link in your web browser."
            } else {
                "Use ⌘⇧-click to open a link in Lumen instead of your system browser."
            },
            prefs.browser_modifier_shift,
            &format!("{kp}settings.browser.modifier_shift"),
            State::set_browser_modifier_shift,
        ),
        settings_switch_row(
            state,
            cols,
            "Open links in the background",
            "Open links from terminals, chats and Markdown without moving focus.",
            prefs.browser_open_background,
            &format!("{kp}settings.browser.open_background"),
            State::set_browser_open_background,
        ),
        settings_select_row(
            state,
            small,
            "Open links as",
            "Split opens beside the current tab; a tab opens in the same browser pane.",
            &place_opts,
            "browser_open_placement",
            kp,
            State::set_browser_open_placement,
        ),
        settings_group_marker_desc(
            "File and URL link clicks",
            "Choose how links and file paths open in terminals and chats.",
        ),
        settings_select_row(
            state,
            small,
            "Plain click",
            "Choose what a click does. Cmd/Ctrl-click always opens the link directly.",
            &plain_opts,
            "browser_plain_click",
            kp,
            State::set_browser_plain_click,
        ),
        settings_select_row(
            state,
            small,
            "Middle click",
            "Choose what a mouse-wheel click does on a detected terminal URL.",
            &middle_opts,
            "browser_middle_click",
            kp,
            State::set_browser_middle_click,
        ),
        settings_group_marker(""),
        settings_switch_row(
            state,
            cols,
            "Localhost worktree labels",
            "Give each worktree its own localhost label so parallel dev servers are easy to tell apart.",
            prefs.browser_localhost_labels,
            &format!("{kp}settings.browser.localhost_labels"),
            State::set_browser_localhost_labels,
        ),
        settings_select_row(
            state,
            small,
            "Profile for new tabs",
            "Share the Default profile or keep each worktree's cookies and logins separate.",
            &profile_opts,
            "browser_profile_new_tabs",
            kp,
            State::set_browser_profile_new_tabs,
        ),
        settings_group_marker_desc(
            "Remote browsing",
            "Choose where remote workspace pages render.",
        ),
        settings_select_row(
            state,
            small,
            "Remote server workspaces",
            "Applies to new pages. Traffic from remote workspaces can stay on this computer.",
            &remote_opts,
            "browser_remote_workspaces",
            kp,
            State::set_browser_remote_workspaces,
        ),
        settings_select_row(
            state,
            small,
            "SSH workspaces",
            "Where browser traffic leaves for workspaces opened over SSH.",
            &ssh_opts,
            "browser_ssh_workspaces",
            kp,
            State::set_browser_ssh_workspaces,
        ),
        settings_group_marker_desc(
            "Session & cookies",
            "Manage browser profiles and import cookies from Chrome, Edge, Comet, or other browsers.",
        ),
        anchored(
            state,
            kp,
            "browser-session-cookies",
            settings_action_row(
                cols,
                "Session & cookies",
                "Select a default profile for new browser tabs. Import cookies and switch profiles per-tab via the ··· toolbar menu.",
                vec![
                    action_button(state, kp, "browser.profile.add", "New profile", |s| {
                        s.browser_dialog_open("profile");
                    }),
                    action_button(state, kp, "browser.profile.import", "Import cookies", |s| {
                        s.browser_dialog_open("cookies");
                    }),
                ],
            ),
        ),
        settings_switch_row(
            state,
            cols,
            "Suggest importing logins on sign-in pages",
            "On sign-in pages, offer to import newer cookies for that site from another local browser.",
            state.settings_ui().workflow().browser_suggest_sign_in_import,
            &format!("{kp}settings.browser.sign_in_import"),
            State::settings_set_browser_suggest_sign_in_import,
        ),
        settings_action_row(
            cols,
            "Cookies",
            "Remove cookies stored for the active browser profile.",
            vec![action_button(
                state,
                kp,
                "browser.cookies.clear",
                clear_label(state, false, "Clear cookies…"),
                |s| clear_on_second_press(s, BrowserClearKind::Cookies),
            )],
        ),
        settings_action_row(
            cols,
            "Google cookies",
            "Lumen skips device-bound Google cookies. For sign-in problems, clear Google cookies in the active profile and sign in again. Other sites stay signed in.",
            vec![action_button(
                state,
                kp,
                "browser.google_cookies.clear",
                clear_label(state, false, "Clear Google cookies…"),
                |s| clear_on_second_press(s, BrowserClearKind::Cookies),
            )],
        ),
        settings_group_marker_desc(
            "Passwords",
            "Saved logins for Lumen’s browser: add, import, edit and delete them.",
        ),
        anchored(
            state,
            kp,
            "browser-passwords",
            settings_info_row(
                "Saved logins",
                "No saved logins yet. Saved logins live in this computer’s browser profiles and stay local."
                    .to_owned(),
            ),
        ),
        settings_group_marker_desc(
            "Extensions",
            "Chrome extensions for the selected local browser profile.",
        ),
        anchored(
            state,
            kp,
            "browser-extensions",
            settings_switch_row(
                state,
                cols,
                "Enable extensions",
                "Run Chrome extensions from the selected local browser profile.",
                state.settings_ui().workflow().browser_extensions_enabled,
                &format!("{kp}settings.browser.extensions_enabled"),
                State::settings_set_browser_extensions_enabled,
            ),
        ),
        settings_info_row(
            "Installed extensions",
            "No extensions installed. Add one from the Chrome Web Store in the browser panel."
                .to_owned(),
        ),
    ]);
    // Lumen's own browsing data controls stay below the reference rows.
    rows.push(settings_group_marker_desc(
        "Stored data",
        "Cookies, cache and site storage used by the built-in browser.",
    ));
    rows.push(anchored(
        state,
        kp,
        "browser-clear",
        settings_action_row(
            cols,
            "Clear browsing data",
            "Removes cookies, cache or site storage from the browser Lumen drives.",
            vec![
                action_button(
                    state,
                    kp,
                    "browser.clear.cookies",
                    clear_label(state, false, "Cookies"),
                    |s| clear_on_second_press(s, BrowserClearKind::Cookies),
                ),
                action_button(state, kp, "browser.clear.cache", "Cache", |s| {
                    s.browser_clear_data(BrowserClearKind::Cache);
                }),
                action_button(
                    state,
                    kp,
                    "browser.clear.all",
                    clear_label(state, true, "Everything"),
                    |s| clear_on_second_press(s, BrowserClearKind::All),
                ),
            ],
        ),
    ));
    rows.push(muted_line(
        tr("Passwords, cookies and extensions live in this computer's browser profiles and stay local."),
        cols.content_w - 8.0,
    ));
    rows
}

fn browser_modal_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    crate::view::widgets::text_button(
        state,
        key,
        label,
        if primary {
            crate::view::widgets::TextButtonTone::Primary
        } else {
            crate::view::widgets::TextButtonTone::Outline
        },
        13.0,
        32.0,
        64.0,
        on_press,
    )
}

/// Browser settings dialogs: New profile, Import cookies and Site permissions.
pub(in crate::view) fn browser_dialog_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    use crate::view::settings::rows::settings_info_row;
    use crate::view::widgets::{dialog_surface, modal_overlay, scrim};
    let kind = state.pane_prefs().browser_dialog.clone();
    if kind.is_empty() {
        return None;
    }
    let permission_count = state.pane_prefs().browser_site_permissions.len().min(4);
    let profile_count = state.pane_prefs().browser_profiles.len();
    let dialog_error = state.pane_prefs().browser_dialog_error.clone();
    let error_h = if dialog_error.is_empty() { 0.0 } else { 26.0 };
    let (panel_w, panel_h, title): (f32, f32, &str) = match kind.as_str() {
        "profile" => (
            384.0,
            256.0 + profile_count as f32 * 28.0 + error_h,
            &crate::view::i18n::tr("visual_fix.browser.new_profile"),
        ),
        "cookies" => (520.0, 288.0 + error_h, "Import browser cookies"),
        _ => (
            620.0,
            264.0 + permission_count as f32 * 48.0 + error_h,
            "Site permissions",
        ),
    };
    let panel_w = panel_w.min(width - 32.0).max(280.0);
    let panel_h = panel_h.min(height - 32.0).max(160.0);
    let x = ((width - panel_w) / 2.0).max(0.0);
    let y = ((height - panel_h) / 2.0).max(0.0);
    let inner_w = panel_w - 40.0;
    let header = row()
        .size(Size::Fixed(panel_w), Size::Fixed(52.0))
        .align(Align::Center)
        .padding(Edges::xy(20.0, 0.0))
        .child(
            El::text(tr(title), FS_LG, crate::view::theme::fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(22.0)),
        );
    let footer = |buttons: Vec<El>| {
        row()
            .size(Size::Fixed(panel_w), Size::Fixed(48.0))
            .align(Align::Center)
            .justify(Justify::End)
            .padding(Edges::xy(20.0, 0.0))
            .gap(8.0)
            .children(buttons)
    };
    let close_btn = browser_modal_button(
        state,
        "settings.browser.dialog.close",
        &tr(if kind == "profile" { "Cancel" } else { "Close" }),
        false,
        |s| s.browser_dialog_close(),
    );
    let body = match kind.as_str() {
        "profile" => {
            let profiles = state.pane_prefs().browser_profiles.clone();
            let field = text_field(
                state,
                "",
                SettingsField::BrowserProfileName,
                "settings_a.browser.profile_name_placeholder",
                inner_w,
            );
            let mut body = col()
                .size(Size::Fixed(panel_w), Size::Grow(1.0))
                .padding(Edges::xy(20.0, 0.0))
                .gap(10.0)
                .child(
                    El::text(
                        tr("settings_a.browser.profile_name"),
                        FS_LABEL,
                        crate::view::theme::muted(),
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
                )
                .child(field);
            if !dialog_error.is_empty() {
                body = body.child(
                    El::text(
                        fit_text(&dialog_error, 12.0, inner_w, false),
                        FS_SMALL,
                        t().destructive,
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
                );
            }
            body = body.child(
                El::text(
                    tr("settings_a.browser.profiles_label"),
                    FS_SMALL,
                    crate::view::theme::muted(),
                )
                .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
            );
            let mut list = col().size(Size::Fixed(inner_w), Size::Grow(1.0)).gap(4.0);
            let default_row = row()
                .size(Size::Fixed(inner_w), Size::Fixed(24.0))
                .align(Align::Center)
                .child(
                    El::text(
                        tr("settings_a.browser.profile_default"),
                        FS_LABEL,
                        crate::view::theme::fg_text(),
                    )
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(18.0)),
                );
            list = list.child(default_row);
            for name in profiles {
                let remove_name = name.clone();
                list = list.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(24.0))
                        .align(Align::Center)
                        .child(
                            El::text(
                                fit_text(&name, 12.5, inner_w - 32.0, false),
                                FS_LABEL,
                                crate::view::theme::fg_text(),
                            )
                            .medium()
                            .size(Size::Grow(1.0), Size::Fixed(18.0)),
                        )
                        .child(crate::view::widgets::icon_pill_button(
                            state,
                            format!("settings.browser.profile.remove.{name}"),
                            || tr("Remove"),
                            crate::icons::AppIcon::Close,
                            24.0,
                            true,
                            false,
                            move |s: &mut State| s.browser_profile_remove(&remove_name),
                        )),
                );
            }
            body.child(list)
        }
        "cookies" => {
            let stored = state.browser_imported_cookie_count();
            let mut description = tr("settings_a.browser.import_cookies_desc");
            if stored > 0 {
                description.push(' ');
                description.push_str(&tr_args(
                    "settings.browser_cookies_count",
                    &[("n", Arg::Usize(stored))],
                ));
            }
            let field = text_field(
                state,
                "",
                SettingsField::BrowserCookieFile,
                "settings.browser_cookies_path",
                inner_w,
            );
            let lines = crate::view::text::wrap_to_width(&description, 12.0, inner_w, false);
            let desc_h = lines.len().max(1) as f32 * 16.0;
            let mut desc_col = col().size(Size::Fixed(inner_w), Size::Fixed(desc_h));
            for line in lines {
                desc_col = desc_col.child(
                    El::text(line, FS_SMALL, crate::view::theme::muted())
                        .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
                );
            }
            let mut body = col()
                .size(Size::Fixed(panel_w), Size::Grow(1.0))
                .padding(Edges::xy(20.0, 0.0))
                .gap(10.0)
                .child(desc_col)
                .child(
                    El::text(
                        tr("settings_a.browser.cookie_file_label"),
                        FS_LABEL,
                        crate::view::theme::muted(),
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(18.0)),
                )
                .child(field);
            if !dialog_error.is_empty() {
                body = body.child(
                    El::text(
                        fit_text(&dialog_error, 12.0, inner_w, false),
                        FS_SMALL,
                        t().destructive,
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
                );
            }
            if stored > 0 {
                body = body.child(
                    El::text(
                        format!("{}: {}", tr("settings_a.browser.cookies_stored"), stored),
                        FS_SMALL,
                        crate::view::theme::muted(),
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
                );
            }
            body
        }
        _ => {
            let perms = state.pane_prefs().browser_site_permissions.clone();
            let origin_w = (inner_w - 110.0).max(120.0);
            let add_row = row()
                .size(Size::Fixed(inner_w), Size::Fixed(38.0))
                .align(Align::Center)
                .gap(8.0)
                .child(text_field(
                    state,
                    "",
                    SettingsField::BrowserSiteOrigin,
                    "settings_a.browser.site_placeholder",
                    origin_w,
                ))
                .child(browser_modal_button(
                    state,
                    "settings.browser.permissions.add",
                    &tr("settings_a.browser.add_site"),
                    true,
                    |s| s.browser_permission_add(),
                ));
            let desc_text = tr("settings_a.browser.site_permissions_desc");
            let desc_lines = crate::view::text::wrap_to_width(&desc_text, 12.0, inner_w, false);
            let desc_h = desc_lines.len().max(1) as f32 * 16.0;
            let mut desc_col = col().size(Size::Fixed(inner_w), Size::Fixed(desc_h));
            for line in desc_lines {
                desc_col = desc_col.child(
                    El::text(line, FS_SMALL, crate::view::theme::muted())
                        .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
                );
            }
            let mut body = col()
                .size(Size::Fixed(panel_w), Size::Grow(1.0))
                .padding(Edges::xy(20.0, 0.0))
                .gap(8.0)
                .child(desc_col)
                .child(add_row);
            if !dialog_error.is_empty() {
                body = body.child(
                    El::text(
                        fit_text(&dialog_error, 12.0, inner_w, false),
                        FS_SMALL,
                        t().destructive,
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
                );
            }
            if perms.is_empty() {
                body = body.child(settings_info_row(
                    "settings_a.browser.no_sites",
                    String::new(),
                ));
            } else {
                for (origin, decision) in perms.iter().take(4) {
                    let decision = decision.clone();
                    let origin_owned = origin.clone();
                    let cycle_label = match decision.as_str() {
                        "Allow" => tr("settings_a.browser.permission_allow"),
                        "Block" => tr("settings_a.browser.permission_block"),
                        _ => tr("settings_a.browser.permission_ask"),
                    };
                    let row_w = (inner_w - 150.0).max(100.0);
                    let remove_origin = origin.clone();
                    body = body.child(
                        row()
                            .size(Size::Fixed(inner_w), Size::Fixed(40.0))
                            .align(Align::Center)
                            .gap(8.0)
                            .padding(Edges::xy(10.0, 0.0))
                            .radius(RADIUS_MD)
                            .border(t().border, 1.0)
                            .child(
                                El::text(
                                    fit_text(origin, 13.0, row_w, false),
                                    FS_BODY,
                                    crate::view::theme::fg_text(),
                                )
                                .medium()
                                .size(Size::Fixed(row_w), Size::Fixed(18.0)),
                            )
                            .child(
                                crate::view::widgets::press::Pressable::new(
                                    format!("settings.browser.permission.{origin}"),
                                    cycle_label.clone(),
                                )
                                .frame(crate::view::widgets::badge_pill_sized(
                                    &fit_text(&cycle_label, 12.0, 68.0, true),
                                    12.0,
                                    true,
                                    crate::view::theme::fg_text(),
                                    Color::TRANSPARENT,
                                    Some((t().border, 1.0)),
                                    8.0,
                                    28.0,
                                    8.0,
                                    84.0,
                                    None,
                                ))
                                .on_press(move |s: &mut State| {
                                    s.browser_permission_cycle(&origin_owned)
                                }),
                            )
                            .child(crate::view::widgets::icon_pill_button(
                                state,
                                format!("settings.browser.permission.remove.{origin}"),
                                || tr("Remove"),
                                crate::icons::AppIcon::Close,
                                24.0,
                                true,
                                false,
                                move |s: &mut State| s.browser_permission_remove(&remove_origin),
                            )),
                    );
                }
            }
            body
        }
    };
    let buttons = match kind.as_str() {
        "profile" => vec![
            close_btn,
            browser_modal_button(
                state,
                "settings.browser.profile.create",
                &tr("Create"),
                true,
                |s| s.browser_profile_create(),
            ),
        ],
        "cookies" => {
            let stored = state.browser_imported_cookie_count();
            let mut buttons = Vec::new();
            if stored > 0 {
                buttons.push(browser_modal_button(
                    state,
                    "settings.browser.cookies.forget",
                    &tr("settings.browser_cookies_forget"),
                    false,
                    |s| s.browser_forget_imported_cookies(),
                ));
            }
            buttons.push(close_btn);
            buttons.push(browser_modal_button(
                state,
                "settings.browser.cookies.import",
                &tr(if stored > 0 { "Re-import" } else { "Import" }),
                true,
                |s| {
                    let path = s
                        .settings_ui()
                        .text(SettingsField::BrowserCookieFile)
                        .to_owned();
                    s.browser_import_cookies(&path);
                },
            ));
            buttons
        }
        _ => vec![close_btn],
    };
    let panel = dialog_surface("settings.browser.dialog")
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(x, y)
        .gap(0.0)
        .child(header)
        .child(body)
        .child(footer(buttons));
    let scrim = scrim(
        "settings.browser.dialog.scrim",
        &tr("Close"),
        width,
        height,
        140,
        |s: &mut State| s.browser_dialog_close(),
    );
    Some(modal_overlay(width, height, scrim, panel))
}

/// A comma list of helper names, or the word for none.
fn names_or_none(names: &[&str]) -> String {
    if names.is_empty() {
        tr("state.computer.none")
    } else {
        names.join(", ")
    }
}

/// The label of a clear button, asking for the second press once armed.
fn clear_label<'a>(state: &State, everything: bool, label: &'a str) -> &'a str {
    let armed = state
        .settings_ui()
        .confirm_armed(&crate::state::Confirm::BrowserClear(everything));
    if armed {
        "session.undo.confirm_again"
    } else {
        label
    }
}

/// Stored data cannot be brought back, so clearing it takes two presses.
fn clear_on_second_press(state: &mut State, kind: BrowserClearKind) {
    let everything = kind == BrowserClearKind::All;
    if state.settings_confirm(crate::state::Confirm::BrowserClear(everything)) {
        state.browser_clear_data(kind);
    }
}
