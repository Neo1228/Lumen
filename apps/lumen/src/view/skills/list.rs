//! The skills list and its filters.

use super::*;
use crate::view::theme::{SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};

/// Why the list is empty: a search that matches nothing, or nothing installed yet.
fn empty_note(state: &State, width: f32) -> El {
    if !state.skills_query().trim().is_empty() {
        return crate::view::widgets::inline_empty(&tr("inspector.search.no_matches"), "", width);
    }
    let hint = format!(
        "{}\n{}",
        tr("skills.empty_hint"),
        tr("skills.empty_new_hint")
    );
    crate::view::widgets::inline_empty(&tr("skills.empty_title"), &hint, width)
}

pub(super) fn line(text: impl Into<String>, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(h))
}

pub(in super::super) fn skills_body(state: &State, width: f32) -> (El, f32) {
    let entries = state.skills_visible();
    let (enabled, total) = state.skills_count_enabled();
    let mut blocks: Vec<El> = Vec::new();
    let mut total_h = 0.0_f32;
    let active_tab = state.skills_tab();
    let tab_label = |tab: SkillTab| {
        tr(match tab {
            SkillTab::All => "settings_a.skills.tab.all",
            SkillTab::Home => "settings_a.skills.tab.home",
            SkillTab::Workspace => "settings_a.skills.tab.workspace",
            SkillTab::Bundled => "settings_a.skills.tab.bundled",
            SkillTab::Plugins => "settings_a.skills.tab.plugins",
            SkillTab::SharedLinks => "settings_a.skills.tab.shared",
        })
    };
    // A narrow window drops the common minimum, then wraps the tabs, so no tab is cut off.
    let gaps = 6.0 * (SkillTab::ALL.len() - 1) as f32;
    let even: f32 = SkillTab::ALL
        .iter()
        .map(|tab| pill_width(&tab_label(*tab), 80.0).ceil())
        .sum();
    let min_w = if even + gaps <= width { 80.0 } else { 0.0 };
    let mut lines: Vec<Vec<SkillTab>> = vec![Vec::new()];
    let mut used = 0.0_f32;
    for tab in SkillTab::ALL {
        let w = pill_width(&tab_label(tab), min_w).ceil();
        if used > 0.0 && used + 6.0 + w > width {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { 6.0 + w } else { w };
        if let Some(line) = lines.last_mut() {
            line.push(tab);
        }
    }
    let tabs_h = lines.len() as f32 * 32.0 + (lines.len() - 1) as f32 * 4.0;
    let mut tabs = col()
        .key("skills.tabs")
        .role("tablist")
        .label(tr("settings_a.skills.page_title"))
        .size(Size::Fixed(width), Size::Fixed(tabs_h))
        .gap(SPACE_XS);
    for line in lines {
        let mut strip = row()
            .size(Size::Fixed(width), Size::Fixed(32.0))
            .align(Align::Center)
            .gap(SPACE_SM);
        for tab in line {
            strip = strip.child(
                pill_button_capped(
                    state,
                    &tab_label(tab),
                    &format!("skills.tab.{}", tab.key()),
                    min_w,
                    width,
                    tab == active_tab,
                )
                .on_press(move |s: &mut State| s.skills_set_tab(tab)),
            );
        }
        tabs = tabs.child(strip);
    }
    blocks.push(tabs);
    total_h += tabs_h + GAP;
    blocks.push(search_row(state, width));
    total_h += SEARCH_H + GAP;
    blocks.push(toolbar(state, width, enabled, total));
    total_h += TOOLBAR_H + GAP;
    blocks.push(
        row()
            .size(Size::Fixed(width), Size::Fixed(16.0))
            .align(Align::Center)
            .child(fixed_label(
                &tr_args("skills.shown_n", &[("n", Arg::Usize(entries.len()))]),
                FS_TINY,
                dim(),
                15.0,
            )),
    );
    total_h += 16.0 + GAP;
    blocks.push(
        row()
            .size(Size::Fixed(width), Size::Fixed(1.0))
            .fill(divider()),
    );
    total_h += 1.0 + GAP;
    if entries.is_empty() {
        let h = 124.0;
        blocks.push(
            col()
                .key("skills.empty")
                .size(Size::Fixed(width), Size::Fixed(h))
                .center()
                .child(empty_note(state, width)),
        );
        total_h += h + GAP;
    } else {
        for (index, entry) in entries.iter().enumerate() {
            blocks.push(skill_row(state, width, index, entry));
            total_h += ROW_H + GAP;
            if let Some(review) = state
                .skills_review()
                .filter(|review| review.path == entry.path)
            {
                let (block, height) = review_block(state, width, entry, review);
                blocks.push(block);
                total_h += height + GAP;
            }
        }
    }
    total_h += 8.0;
    let body = col()
        .key("skills.body")
        .role("list")
        .label(tr("skills.list_label"))
        .size(Size::Fixed(width), Size::Fixed(total_h))
        .gap(GAP)
        .children(blocks);
    (body, total_h)
}

pub(super) fn search_row(state: &State, width: f32) -> El {
    let query = state.skills_query().to_owned();
    let placeholder = tr("skills.search_placeholder");
    let shown = if query.is_empty() {
        placeholder.clone()
    } else {
        query.clone()
    };
    let mut el = row()
        .key("skills.search")
        .role("textbox")
        .focusable(true)
        .label(placeholder)
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .fill(t().input)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_XL, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .on_press(|_s: &mut State| {})
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
        .child(line(
            fit_text(&shown, FS_BODY, (width - 110.0).max(60.0), false),
            FS_BODY,
            if query.is_empty() { dim() } else { fg_text() },
            18.0,
        ))
        .child(spacer());
    if !query.is_empty() {
        el = el.child(
            pill_button(
                state,
                &tr("skills.clear"),
                "skills.search.clear",
                56.0,
                false,
            )
            .on_press(|s: &mut State| s.skills_clear_query()),
        );
    }
    el
}

pub(super) fn toolbar(state: &State, width: f32, enabled: usize, total: usize) -> El {
    let filter = state.skills_filter();
    let shown = tr_args(
        "skills.filter",
        &[("label", Arg::Str(&lumen_i18n::tr_source(filter.label())))],
    );
    let select_w = (text_width_px_weight(&shown, FS_SMALL, lumen_framework::FontWeight::Medium)
        + select::TRIGGER_CHROME_W)
        .ceil()
        .max(116.0)
        .min(width);
    let count = tr_args(
        "skills.enabled_n",
        &[
            ("enabled", Arg::Usize(enabled)),
            ("total", Arg::Usize(total)),
        ],
    );
    row()
        .key("skills.toolbar")
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(
            select::filter_button(state, "skills.filter", &shown, select_w)
                .access(lumen_framework::AccessInfo::default().with_menu_popup())
                .on_press(|s: &mut State| s.open_row_menu("skills.filter")),
        )
        .child(spacer())
        .child(fixed_label(
            &fit_text(&count, FS_SMALL, (width - select_w - 8.0).max(24.0), false),
            FS_SMALL,
            muted(),
            17.0,
        ))
}

pub(super) fn scope_badge(scope: SkillScope, source: &str) -> String {
    let place = match scope {
        SkillScope::User => tr("skills.scope.user"),
        SkillScope::Workspace => tr("skills.scope.workspace"),
        SkillScope::Plugin => tr("skills.scope.plugin"),
    };
    format!("{place} · {source}")
}

pub(super) fn skill_row(state: &State, width: f32, index: usize, entry: &SkillEntry) -> El {
    let selected = index == state.skills_selected();
    let path_text = entry.path.to_string_lossy().into_owned();
    let shown_path = if entry.scope == SkillScope::Workspace {
        entry
            .path
            .strip_prefix(state.cwd())
            .map(|rest| rest.to_string_lossy().into_owned())
            .unwrap_or_else(|_| entry.display.clone())
    } else {
        entry.display.clone()
    };
    let toggle_path_b = path_text.clone();
    let open_path = path_text.clone();
    let row_key = format!("skills.item.{index}");
    let kind_color = match entry.kind {
        SkillKind::Skill => accent(),
        SkillKind::Command => cyan(),
        SkillKind::Instructions => fg_text(),
    };
    // Project instructions belong to the repository: nothing to switch off, share or remove.
    let installable = entry.kind != SkillKind::Instructions;
    let review_open = state
        .skills_review()
        .is_some_and(|review| review.path == entry.path);
    let reviewable = entry.review.held || entry.review.warnings > 0 || review_open;
    let review_label = tr(if review_open {
        "sidebar_home.pins.close"
    } else {
        "sidebar_home.pins.review"
    });
    let review_w = if reviewable {
        pill_width(&review_label, 56.0)
    } else {
        0.0
    };
    let toggle_label = if entry.enabled {
        tr("skills.disable")
    } else {
        tr("skills.enable")
    };
    let toggle_label = tr_args(
        "ui_polish.skills.toggle_aria",
        &[
            ("action", Arg::Str(&toggle_label)),
            ("name", Arg::Str(&entry.name)),
        ],
    );
    let update_label = tr("skills.update");
    let update_w = if entry.freshness == SkillFreshness::UpdateAvailable {
        pill_width(&update_label, 52.0) + 4.0
    } else {
        0.0
    };
    // The state of the entry (update, review, switch) stays on the row; the rest is in ⋯.
    let cluster_w = update_w
        + if review_w > 0.0 { review_w + 4.0 } else { 0.0 }
        + if installable {
            crate::view::widgets::SWITCH_W + 4.0
        } else {
            0.0
        }
        + OVERFLOW_W;
    let kind_w = kind_column_width();
    let text_budget = (width - 20.0 - kind_w - 8.0 - cluster_w - 4.0 * 8.0).max(12.0);
    let changed_badge = entry
        .review
        .held
        .then(|| tr("sidebar_home.pins.badge_changed"));
    let warning_badge = (entry.review.warnings > 0).then(|| {
        tr_args(
            "sidebar_home.pins.badge_warnings",
            &[("n", Arg::Usize(entry.review.warnings))],
        )
    });
    let badges_w: f32 = changed_badge
        .iter()
        .chain(&warning_badge)
        .map(|text| text_width_px(text, FS_TINY, false) + 6.0)
        .sum();
    // Names and descriptions come from files: hidden characters are shown.
    let shown_name = lumen_core::visible::reveal_prose(&entry.name);
    let name = fit_text(
        &shown_name,
        FS_BODY,
        (text_budget - badges_w).max(40.0),
        false,
    );
    let description = if entry.description.is_empty() {
        tr("skills.no_description")
    } else {
        fit_text(
            &lumen_core::visible::reveal_prose(&entry.description),
            FS_SMALL,
            text_budget,
            false,
        )
    };
    let badge = if installable {
        scope_badge(entry.scope, entry.source)
    } else {
        scope_badge(entry.scope, &tr("sidebar_home.pins.source_project"))
    };
    let badge = [badge, cost_label(entry)].join(" · ");
    let badge_w = text_width_px(&badge, FS_TINY, false);
    let detail = if badge_w + 40.0 >= text_budget {
        fit_text(&badge, FS_TINY, text_budget, false)
    } else {
        format!(
            "{} · {}",
            badge,
            crate::view::inspector::fit_path::fit_middle(
                &shown_path,
                FS_TINY,
                (text_budget - badge_w - 14.0).max(30.0),
                false
            )
        )
    };
    row()
        .key(format!("skills.item.{index}"))
        .role("listitem")
        .focusable(true)
        .label(tr_args(
            "skills.row_aria",
            &[
                ("kind", Arg::Str(&kind_label(entry.kind))),
                ("name", Arg::Str(&entry.name)),
            ],
        ))
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .fill(if selected {
            t().accent
        } else {
            t().panel_surface
        })
        .border(t().panel_border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .on_press(move |s: &mut State| {
            s.skills_select(index);
            s.skills_open_path(&open_path);
        })
        .hover_wash(state)
        .child(
            row()
                .size(Size::Fixed(kind_w), Size::Fixed(20.0))
                // A foreground wash stays visible on the plain, hovered and selected row.
                .fill(crate::theme_tokens::fg_u8(ALPHA_SOFT))
                .radius(RADIUS_LG)
                .center()
                .child(fixed_label(
                    &kind_label(entry.kind),
                    FS_TINY,
                    kind_color,
                    15.0,
                )),
        )
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(58.0))
                .justify(Justify::Center)
                .gap(SPACE_2XS)
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(19.0))
                        .align(Align::Center)
                        .gap(SPACE_SM)
                        .child(fixed_label_medium(&name, FS_BODY, fg_text(), 18.0))
                        .then_if(!entry.enabled, |el| {
                            el.child(fixed_label(&tr("skills.disabled"), FS_TINY, yellow(), 15.0))
                        })
                        .then_if(changed_badge.is_some(), |el| {
                            let text = changed_badge.as_deref().unwrap_or_default();
                            el.child(fixed_label(text, FS_TINY, red(), 15.0))
                        })
                        .then_if(warning_badge.is_some(), |el| {
                            let text = warning_badge.as_deref().unwrap_or_default();
                            el.child(fixed_label(text, FS_TINY, yellow(), 15.0))
                        })
                        .then_if(!entry.argument_hint.is_empty(), |el| {
                            el.child(fixed_label(
                                &fit_text(
                                    &tr_args(
                                        "skills.args",
                                        &[("hint", Arg::Str(&entry.argument_hint))],
                                    ),
                                    FS_TINY,
                                    120.0,
                                    false,
                                ),
                                FS_TINY,
                                dim(),
                                15.0,
                            ))
                        })
                        .then_if(entry.freshness == SkillFreshness::UpdateAvailable, |el| {
                            el.child(fixed_label(
                                &tr("skills.freshness.update_available"),
                                FS_TINY,
                                yellow(),
                                15.0,
                            ))
                        })
                        .then_if(entry.freshness == SkillFreshness::UpToDate, |el| {
                            el.child(fixed_label(
                                &tr("skills.freshness.up_to_date"),
                                FS_TINY,
                                cyan(),
                                15.0,
                            ))
                        }),
                )
                .child(line(
                    fit_text(&description, FS_SMALL, text_budget, false),
                    FS_SMALL,
                    muted(),
                    17.0,
                ))
                .child(fixed_label(
                    &fit_text(&detail, FS_TINY, text_budget, false),
                    FS_TINY,
                    dim(),
                    LINE_H_SMALL,
                )),
        )
        .child(
            row()
                .size(Size::Fixed(cluster_w), Size::Fixed(26.0))
                .align(Align::Center)
                .gap(SPACE_XS)
                .justify(Justify::End)
                .then_if(entry.freshness == SkillFreshness::UpdateAvailable, |el| {
                    let update_path = path_text.clone();
                    // The one action this row waits for, so it carries the primary fill.
                    el.child(
                        Button::new(
                            ButtonSpec::new(
                                &format!("skills.update.{index}"),
                                &tr("skills.update"),
                            )
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm24)
                            .width(update_w - 4.0),
                        )
                        .on_press(move |s: &mut State| {
                            s.skills_update_path_task(&update_path);
                        })
                        .build(state),
                    )
                })
                .then_if(reviewable, |el| {
                    let review_path = path_text.clone();
                    el.child(
                        pill_button(
                            state,
                            &review_label,
                            &format!("skills.review.{index}"),
                            56.0,
                            false,
                        )
                        .on_press(move |s: &mut State| s.skills_review_toggle(&review_path)),
                    )
                })
                .then_if(installable, |el| {
                    el.child(crate::view::widgets::switch_control_with(
                        state,
                        &format!("skills.toggle.{index}"),
                        &toggle_label,
                        entry.enabled,
                        move |s: &mut State, _| s.skills_toggle_path(&toggle_path_b),
                    ))
                })
                .child(row_overflow(
                    state,
                    &format!("skills.more.{index}"),
                    &entry.name,
                )),
        )
        .key(row_key)
}
