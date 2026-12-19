//! Skills pane: share skills with an unlisted link, and every skill and command found for
//! this workspace, each switched on or off.

use crate::icons::{self, AppIcon};
use crate::state::{SkillEntry, SkillKind};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, named_button};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};
use crate::view::theme::{green, muted, over, yellow};
use crate::view::widgets::{fixed_label, fixed_label_medium};

/// Most entries listed; the Skills page lists the rest.
const LISTED: usize = 30;

fn entry_row(state: &State, cols: SettingsCols, kp: &str, index: usize, entry: &SkillEntry) -> El {
    let kind = match entry.kind {
        SkillKind::Skill => "Skill",
        SkillKind::Command => "Command",
    };
    let detail = if entry.description.is_empty() {
        entry.display.clone()
    } else {
        entry.description.clone()
    };
    let detail = if detail.chars().count() > 160 {
        format!(
            "{}…",
            detail.chars().take(160).collect::<String>().trim_end()
        )
    } else {
        detail
    };
    let detail = format!("{} · {}", tr(kind), detail);
    let path = entry.path.to_string_lossy().into_owned();
    let (word, color, button) = if entry.enabled {
        ("On", green(), "Disable")
    } else {
        ("Off", yellow(), "Enable")
    };
    let name = if entry.kind == SkillKind::Command {
        format!("/{}", entry.name)
    } else {
        entry.name.clone()
    };
    settings_action_row(
        cols,
        &name,
        &detail,
        vec![
            El::text(tr(word).to_string(), 13.0, color).size(Size::Fixed(28.0), Size::Fixed(20.0)),
            named_button(
                state,
                kp,
                &format!("skills.toggle.{index}"),
                button,
                format!("{} {}", tr(button), name),
                move |s| s.skills_toggle_path(&path),
            ),
        ],
    )
}

/// A numbered step of the sharing guide. The description wraps to the width the card leaves, so
/// a long line in either language grows the row instead of running past the card.
fn step(number: &str, title: &str, desc: &str, card_w: f32) -> El {
    // Row padding (4 + 4), the 24px badge and its 30px gap leave the text column.
    let text_w = (card_w - 8.0 - 24.0 - 30.0).max(120.0);
    let desc = tr(desc);
    let lines = crate::view::text::wrap_to_width(&desc, 12.5, text_w, false);
    let text_h = 20.0 + 2.0 + 17.0 * lines.len().max(1) as f32;
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .justify(Justify::Center)
        .gap(2.0)
        .child(fixed_label_medium(
            &tr(title),
            14.0,
            crate::view::theme::fg_text(),
            20.0,
        ));
    for line in &lines {
        text = text.child(fixed_label(line, 12.5, muted(), 17.0));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(text_h.max(24.0) + 16.0))
        .align(Align::Center)
        .gap(30.0)
        .padding(Edges::xy(4.0, 8.0))
        .child(
            row()
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .radius(999.0)
                .fill(over(t().accent, t().card))
                .center()
                .child(El::text(number.to_owned(), 12.0, muted())),
        )
        .child(text)
}

pub(super) fn skills_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let (enabled, total) = state.skills_count_enabled();
    // Card inner width: the group card's padding and border come off the page column.
    let card_w = cols.content_w - 2.0 * 21.0 - 2.0;
    let open_row_h = {
        let text_w = (card_w - 24.0 - 28.0 - 16.0 - 16.0 - 16.0).max(120.0);
        let lines = crate::view::text::wrap_to_width(
            &tr("Publish a bundle, install from a link, or manage installed and shared skills."),
            12.5,
            text_w,
            false,
        );
        (20.0 + 2.0 + 17.0 * lines.len().max(1) as f32 + 16.0).max(56.0)
    };
    let entries = state.skills_all();
    let mut rows: Vec<El> = vec![
        settings_group_marker_desc(
            "Unlisted skill links",
            "Bundles are unlisted. Anyone with the link has access, so share it only with people you trust.",
        ),
        anchored(
            state,
            kp,
            "share-allow",
            settings_switch_row(
                state,
                cols,
                "Allow agents and the Lumen CLI to publish skill links",
                "Let commands publish named skills. Off by default because folders may contain scripts, settings or secrets.",
                prefs.share_allow_publish,
                &format!("{kp}settings.share.allow_publish"),
                State::set_share_allow_publish,
            ),
        ),
        anchored(
            state,
            kp,
            "share-show-button",
            settings_switch_row(
                state,
                cols,
                "Show Skills button",
                "Show the Skills shortcut in the sidebar.",
                prefs.share_show_skills_button,
                &format!("{kp}settings.share.show_skills_button"),
                State::set_share_show_skills_button,
            ),
        ),
        anchored(
            state,
            kp,
            "share-sign-in",
            settings_action_row(
                cols,
                "Sign in to share skills",
                "Use your Lumen account to publish bundles and manage their links. Recipients do not need an account.",
                vec![action_button(
                    state,
                    kp,
                    "share.sign_in",
                    "Sign in to Lumen",
                    |s| {
                        s.settings_show_note("Sharing skills needs a Lumen account");
                    },
                )],
            ),
        ),
        settings_group_marker_desc(
            "How to share skills",
            "Publish one skill or a bundle of skills behind one link.",
        ),
        step(
            "1",
            "Select one or more skills",
            "Open Skills, choose Share skills, and select the skills to bundle behind one link.",
            card_w,
        ),
        step(
            "2",
            "Review and publish",
            "Review included files, scripts, and executables before uploading the immutable bundle.",
            card_w,
        ),
        step(
            "3",
            "Copy the unlisted link",
            "Anyone with the link can inspect and install all or selected skills without signing in.",
            card_w,
        ),
        step(
            "4",
            "Manage or revoke links",
            "Revoking blocks future access. Skills already installed on another machine remain there.",
            card_w,
        ),
        row()
            .button(
                format!("{kp}settings.skills.open_row"),
                "Open skills".to_owned(),
            )
            .size(Size::Grow(1.0), Size::Fixed(open_row_h))
            .align(Align::Center)
            .gap(16.0)
            .radius(8.0)
            .padding(Edges::xy(12.0, 0.0))
            .border(t().border, 1.0)
            .on_press(|s: &mut State| s.open_skills_page())
            .child(
                row()
                    .size(Size::Fixed(28.0), Size::Fixed(28.0))
                    .radius(6.0)
                    .fill(over(
                        Color::rgba(t().accent.r, t().accent.g, t().accent.b, 102),
                        t().card,
                    ))
                    .center()
                    .child(El::icon(icons::svg(AppIcon::Brain), 14.0, muted())),
            )
            .child({
                let desc = tr(
                    "Publish a bundle, install from a link, or manage installed and shared skills.",
                );
                // Row padding (12 + 12), the 28px tile, 16px gaps and the 16px chevron.
                let text_w = (card_w - 24.0 - 28.0 - 16.0 - 16.0 - 16.0).max(120.0);
                let lines = crate::view::text::wrap_to_width(&desc, 12.5, text_w, false);
                let mut text = col()
                    .size(
                        Size::Grow(1.0),
                        Size::Fixed(20.0 + 2.0 + 17.0 * lines.len().max(1) as f32),
                    )
                    .justify(Justify::Center)
                    .gap(2.0)
                    .child(fixed_label_medium(
                        &tr("Open skills"),
                        14.0,
                        crate::view::theme::fg_text(),
                        20.0,
                    ));
                for line in &lines {
                    text = text.child(fixed_label(line, 12.5, muted(), 17.0));
                }
                text
            })
            .child(El::icon(icons::svg(AppIcon::ChevronRight), 16.0, muted())),
    ];
    // Existing installed-skills list stays below the sharing controls.
    rows.push(settings_group_marker_desc(
        "Installed skills",
        "Skills found on this computer and how many are enabled.",
    ));
    rows.push(anchored(
        state,
        kp,
        "skills-open",
        settings_action_row(
            cols,
            "Open skills",
            &format!(
                "{enabled} / {total} · {}",
                tr("Create, edit and search them on the Skills page.")
            ),
            vec![
                action_button(state, kp, "skills.refresh", "Refresh", |s| {
                    s.refresh_skills();
                }),
                action_button(state, kp, "skills.open", "Open", |s| {
                    s.open_skills_page();
                }),
            ],
        ),
    ));
    if entries.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "skills-list",
            settings_info_row(
                "No skills found",
                tr("Nothing in .claude, .agents or .lumen for this workspace or your home folder."),
            ),
        ));
        return rows;
    }
    for (index, entry) in entries.iter().take(LISTED).enumerate() {
        let row = entry_row(state, cols, kp, index, entry);
        rows.push(if index == 0 {
            anchored(state, kp, "skills-list", row)
        } else {
            row
        });
    }
    if entries.len() > LISTED {
        rows.push(settings_info_row(
            "More skills",
            format!(
                "+{} · {}",
                entries.len() - LISTED,
                tr("more on the Skills page.")
            ),
        ));
    }
    rows
}
