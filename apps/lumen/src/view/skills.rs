//! Skills page: skills and custom slash commands from `.claude`, `.agents` and `.lumen` in the
//! user home and the workspace, with enable/disable, open file and template creation.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    FileFinding, FindingKind, LoadMode, ReviewLineKind, SkillEntry, SkillFreshness, SkillKind,
    SkillReview, SkillScope, SkillTab, State, format_context_tokens,
};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{ToolPill, pill_button, pill_toolbar, pill_width};
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, LINE_H_SMALL, RADIUS_MD, accent, cyan, dim, divider,
    edges, fg_text, green, muted, red, yellow,
};
use crate::view::theme::{ICON_MD, RADIUS_LG};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, modal_overlay, scrim,
    spacer,
};

const SEARCH_H: f32 = 32.0;
const TOOLBAR_H: f32 = 34.0;
const ROW_H: f32 = 62.0;
const GAP: f32 = 8.0;

fn line(text: impl Into<String>, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(h))
}

pub(super) fn skills_body(state: &State, width: f32) -> (El, f32) {
    let entries = state.skills_visible();
    let (enabled, total) = state.skills_count_enabled();
    let mut blocks: Vec<El> = Vec::new();
    let mut total_h = 0.0_f32;
    let active_tab = state.skills_tab();
    let mut tabs = row()
        .key("skills.tabs")
        .role("tablist")
        .label(tr("settings_a.skills.page_title"))
        .size(Size::Fixed(width), Size::Fixed(32.0))
        .align(Align::Center)
        .gap(6.0);
    for tab in SkillTab::ALL {
        let key = match tab {
            SkillTab::All => "settings_a.skills.tab.all",
            SkillTab::Home => "settings_a.skills.tab.home",
            SkillTab::Workspace => "settings_a.skills.tab.workspace",
            SkillTab::Bundled => "settings_a.skills.tab.bundled",
            SkillTab::Plugins => "settings_a.skills.tab.plugins",
            SkillTab::SharedLinks => "settings_a.skills.tab.shared",
        };
        let active = tab == active_tab;
        tabs = tabs.child(
            pill_button(
                state,
                &tr(key),
                &format!("skills.tab.{}", tab.key()),
                80.0,
                active,
            )
            .on_press(move |s: &mut State| s.skills_set_tab(tab)),
        );
    }
    blocks.push(tabs);
    total_h += 32.0 + GAP;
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
                .gap(6.0)
                .child(fixed_label_semibold(
                    &tr("skills.empty_title"),
                    FS_BODY,
                    fg_text(),
                    20.0,
                ))
                .child(fixed_label(
                    &tr("skills.empty_hint"),
                    FS_SMALL,
                    muted(),
                    18.0,
                ))
                .child(fixed_label(
                    &tr("skills.empty_new_hint"),
                    FS_SMALL,
                    dim(),
                    18.0,
                )),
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

fn search_row(state: &State, width: f32) -> El {
    let query = state.skills_query().to_owned();
    let placeholder = tr("skills.search_placeholder");
    let shown = if query.is_empty() {
        placeholder.to_owned()
    } else {
        query.clone()
    };
    let mut el = row()
        .key("skills.search")
        .role("textbox")
        .focusable(true)
        .label(placeholder.clone())
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .fill(t().input)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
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

fn toolbar(state: &State, width: f32, enabled: usize, total: usize) -> El {
    let filter = state.skills_filter();
    let pills = vec![
        ToolPill::new(
            tr_args(
                "skills.filter",
                &[(
                    "label",
                    Arg::Str(&crate::state::i18n::tr_source(filter.label())),
                )],
            ),
            "skills.filter",
            116.0,
            filter != crate::state::SkillFilter::All,
            |s: &mut State| s.skills_cycle_filter(),
        ),
        ToolPill::new(
            tr("skills.new_skill"),
            "skills.new.skill",
            78.0,
            false,
            |s: &mut State| {
                s.skills_new(SkillKind::Skill);
            },
        ),
        ToolPill::new(
            tr("skills.new_command"),
            "skills.new.command",
            98.0,
            false,
            |s: &mut State| {
                s.skills_new(SkillKind::Command);
            },
        ),
    ];
    pill_toolbar(
        state,
        "skills.toolbar",
        width,
        TOOLBAR_H,
        pills,
        Some((
            tr_args(
                "skills.enabled_n",
                &[
                    ("enabled", Arg::Usize(enabled)),
                    ("total", Arg::Usize(total)),
                ],
            ),
            FS_SMALL,
            muted(),
            17.0,
        )),
    )
}

fn scope_badge(scope: SkillScope, source: &str) -> String {
    let place = match scope {
        SkillScope::User => tr("skills.scope.user"),
        SkillScope::Workspace => tr("skills.scope.workspace"),
        SkillScope::Plugin => tr("skills.scope.plugin"),
    };
    format!("{place} · {source}")
}

fn kind_label(kind: SkillKind) -> String {
    if kind == SkillKind::Instructions {
        tr("sidebar_home.pins.kind_instructions")
    } else {
        crate::state::i18n::tr_source(kind.label())
    }
}

fn finding_label(finding: &FileFinding) -> String {
    let what = tr(match finding.kind {
        FindingKind::HiddenText => "sidebar_home.pins.hidden_text",
        FindingKind::RemoteExecution => "sidebar_home.pins.remote_execution",
        FindingKind::CredentialAccess => "sidebar_home.pins.credential_access",
        FindingKind::EncodedBlob => "sidebar_home.pins.encoded_blob",
    });
    format!(
        "{}:{}  {}",
        lumen_core::visible::reveal(&finding.file),
        finding.line,
        what
    )
}

/// Load mode and approximate token cost of an entry.
fn cost_label(entry: &SkillEntry) -> String {
    let review = entry.review;
    let load = tr(match review.load {
        LoadMode::Always => "sidebar_home.pins.always",
        LoadMode::OnDemand => "sidebar_home.pins.on_demand",
    });
    let tokens = format_context_tokens(review.tokens);
    let tokens = if review.index_tokens > 0 {
        tr_args(
            "sidebar_home.pins.tokens_listed",
            &[
                ("n", Arg::Str(&tokens)),
                (
                    "listed",
                    Arg::Str(&format_context_tokens(review.index_tokens)),
                ),
            ],
        )
    } else {
        tr_args("sidebar_home.pins.tokens", &[("n", Arg::Str(&tokens))])
    };
    [load, tokens].join(" · ")
}

/// `text` cut into lines of at most `columns` monospace cells; wide characters take two.
fn code_lines(text: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let (ch, cells) = match ch {
            '\t' => (' ', 1),
            ch if ch.is_ascii() => (ch, 1),
            ch => (ch, 2),
        };
        if used + cells > columns && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += cells;
    }
    lines.push(current);
    lines
}

/// The warnings and unapproved difference of one entry, under its row.
fn review_block(state: &State, width: f32, entry: &SkillEntry, review: &SkillReview) -> (El, f32) {
    const PAD: f32 = 12.0;
    const LINE: f32 = 16.0;
    let inner = width - 2.0 * PAD - 2.0;
    let mut rows: Vec<El> = Vec::new();
    let mut height = 0.0_f32;
    let mut prose = |rows: &mut Vec<El>, text: &str, color: Color| {
        for part in wrap_to_width(text, FS_SMALL, inner, false) {
            rows.push(fixed_label(&part, FS_SMALL, color, LINE));
            height += LINE;
        }
    };
    if review.changed {
        let id = if entry.kind == SkillKind::Instructions {
            "sidebar_home.pins.review_changed_file"
        } else {
            "sidebar_home.pins.review_changed"
        };
        prose(&mut rows, &tr(id), yellow());
    }
    if let Some(error) = &review.error {
        prose(
            &mut rows,
            &tr_args("sidebar_home.pins.unreadable", &[("err", Arg::Str(error))]),
            red(),
        );
    }
    let short = |commit: &str| commit.chars().take(8).collect::<String>();
    if !review.approved_commit.is_empty() && review.approved_commit != review.commit {
        prose(
            &mut rows,
            &tr_args(
                "sidebar_home.pins.review_commit",
                &[
                    ("from", Arg::Str(&short(&review.approved_commit))),
                    ("to", Arg::Str(&short(&review.commit))),
                ],
            ),
            muted(),
        );
    }
    for finding in &review.findings {
        prose(&mut rows, &finding_label(finding), yellow());
    }
    let columns = ((inner / mono_width("0", FS_TINY).max(1.0)).floor() as usize).max(8);
    for line in &review.lines {
        let (color, text) = match line.kind {
            ReviewLineKind::File => (fg_text(), line.text.clone()),
            ReviewLineKind::Hunk => (cyan(), line.text.clone()),
            ReviewLineKind::Added => (green(), line.text.clone()),
            ReviewLineKind::Removed => (red(), line.text.clone()),
            ReviewLineKind::Context => (muted(), line.text.clone()),
            ReviewLineKind::Unshown => (
                yellow(),
                tr_args(
                    "sidebar_home.pins.unshown",
                    &[("name", Arg::Str(&line.text))],
                ),
            ),
        };
        for part in code_lines(&text, columns) {
            rows.push(El::mono(part.clone(), FS_TINY, color).size(
                Size::Fixed((mono_width(&part, FS_TINY) + 1.0).min(inner)),
                Size::Fixed(LINE),
            ));
            height += LINE;
        }
    }
    if review.omitted > 0 {
        let note = tr_args(
            "sidebar_home.pins.omitted",
            &[("n", Arg::Usize(review.omitted))],
        );
        for part in wrap_to_width(&note, FS_SMALL, inner, false) {
            rows.push(fixed_label(&part, FS_SMALL, yellow(), LINE));
            height += LINE;
        }
    }
    let close = tr("sidebar_home.pins.close");
    let approve = tr("sidebar_home.pins.approve");
    let mut actions = row()
        .size(Size::Fixed(inner), Size::Fixed(30.0))
        .align(Align::Center)
        .justify(Justify::End)
        .gap(8.0);
    let toggle = review.path.to_string_lossy().into_owned();
    actions = actions.child(
        pill_button(
            state,
            &close,
            "skills.review.close",
            pill_width(&close, 56.0),
            false,
        )
        .on_press(move |s: &mut State| s.skills_review_toggle(&toggle)),
    );
    if review.changed {
        actions = actions.child(
            pill_button(
                state,
                &approve,
                "skills.review.approve",
                pill_width(&approve, 72.0),
                true,
            )
            .on_press(|s: &mut State| {
                s.skills_review_approve();
            }),
        );
    }
    rows.push(actions);
    let height = height + 30.0 + 2.0 * PAD;
    let block = col()
        .key("skills.review")
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().background)
        .border(t().panel_border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(PAD, PAD, PAD, PAD))
        .gap(0.0)
        .children(rows);
    (block, height)
}

fn skill_row(state: &State, width: f32, index: usize, entry: &SkillEntry) -> El {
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
    let update_label = tr("skills.update");
    let open_label = tr("skills.open");
    let share_label = tr("skills.share");
    let compact = width < 520.0;
    let update_w = if entry.freshness == SkillFreshness::UpdateAvailable {
        pill_width(&update_label, 52.0) + 4.0
    } else {
        0.0
    };
    // A plugin owns its skills; anything else can go to the Trash.
    let removable = !compact && installable && entry.scope != SkillScope::Plugin;
    let armed = state.skills_remove_armed(&path_text);
    let remove_label = tr(if armed {
        "fixup.skills.remove_confirm"
    } else {
        "settings.remove"
    });
    let cluster_actions = 1.0 + if compact { 0.0 } else { 2.0 } + if removable { 1.0 } else { 0.0 };
    let remove_w = if removable {
        pill_width(&remove_label, 56.0) + 4.0
    } else {
        0.0
    };
    let cluster_w = update_w
        + remove_w
        + review_w
        + if installable {
            pill_width(&toggle_label, 62.0)
        } else {
            0.0
        }
        + if compact {
            0.0
        } else if installable {
            pill_width(&open_label, 48.0) + pill_width(&share_label, 48.0) + 2.0 * 4.0
        } else {
            pill_width(&open_label, 48.0)
        }
        + cluster_actions * 4.0;
    let text_budget = (width - 20.0 - 56.0 - 8.0 - cluster_w - 4.0 * 8.0).max(12.0);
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
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(move |s: &mut State| s.skills_select(index))
        .hover_wash(state)
        .child(
            row()
                .size(Size::Fixed(56.0), Size::Fixed(20.0))
                .fill(if entry.kind == SkillKind::Skill {
                    t().accent
                } else {
                    t().panel_surface
                })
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
                .gap(2.0)
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(19.0))
                        .align(Align::Center)
                        .gap(6.0)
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
                .gap(4.0)
                .justify(Justify::End)
                .then_if(entry.freshness == SkillFreshness::UpdateAvailable, |el| {
                    let update_path = path_text.clone();
                    el.child(
                        pill_button(
                            state,
                            &tr("skills.update"),
                            &format!("skills.update.{index}"),
                            52.0,
                            false,
                        )
                        .on_press(move |s: &mut State| {
                            s.skills_update_path_task(&update_path);
                        }),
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
                    el.child(
                        pill_button(
                            state,
                            &toggle_label,
                            &format!("skills.toggle.{index}"),
                            62.0,
                            false,
                        )
                        .on_press(move |s: &mut State| s.skills_toggle_path(&toggle_path_b)),
                    )
                })
                .then_if(!compact, |el| {
                    el.child(
                        pill_button(
                            state,
                            &tr("skills.open"),
                            &format!("skills.open.{index}"),
                            48.0,
                            false,
                        )
                        .on_press(move |s: &mut State| {
                            s.skills_open_path(&open_path);
                        }),
                    )
                    .then_if(installable, |el| {
                        let share_path = path_text.clone();
                        el.child(
                            pill_button(
                                state,
                                &tr("skills.share"),
                                &format!("skills.share.{index}"),
                                48.0,
                                false,
                            )
                            .on_press(move |s: &mut State| {
                                s.skills_share_path(&share_path);
                            }),
                        )
                    })
                })
                .then_if(removable, |el| {
                    let remove_path = path_text.clone();
                    el.child(
                        pill_button(
                            state,
                            &remove_label,
                            &format!("skills.remove.{index}"),
                            56.0,
                            false,
                        )
                        .on_press(move |s: &mut State| s.skills_remove_press(&remove_path)),
                    )
                }),
        )
}

/// Overlay layer for the Skills install dialog and share result dialog.
pub(in crate::view) fn skills_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.skills_install_is_open() {
        return Some(install_dialog(state, width, height));
    }
    if state.skills_share_path_open().is_some() {
        return Some(share_dialog(state, width, height));
    }
    None
}

fn install_dialog(state: &State, width: f32, height: f32) -> El {
    if let Some(preview) = state.skills_import_preview() {
        return import_preview_dialog(state, preview, width, height);
    }
    let dialog_w = 480.0_f32.min(width - 48.0);
    let dialog_h = 196.0;
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let inner = dialog_w - 40.0;
    let placeholder = tr("skills.install_placeholder");
    let field_key = "skills.field.install";
    let field_body = state.skills_install_field().clone();
    let body = single_line_body(
        state,
        field_key,
        &field_body,
        true,
        &placeholder,
        inner - 20.0,
        FieldLook {
            font: FS_BODY,
            color: if field_body.is_empty() {
                dim()
            } else {
                fg_text()
            },
            placeholder_color: dim(),
            height: 18.0,
        },
        Some((left + 20.0 + 11.0, top + 58.0 + 8.0)),
    );
    let panel = dialog_surface("skills.install.dialog")
        .role("dialog")
        .label(tr("skills.install_title"))
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(edges(20.0, 18.0, 20.0, 16.0))
        .gap(8.0)
        .child(fixed_label_semibold(
            &tr("skills.install_title"),
            FS_LABEL,
            fg_text(),
            18.0,
        ))
        .child(fixed_label(
            &fit_text(&tr("skills.install_detail"), FS_SMALL, inner, false),
            FS_SMALL,
            muted(),
            18.0,
        ))
        .child(
            crate::view::widgets::press::Pressable::new(field_key, placeholder.clone())
                .frame(row())
                .role("text")
                .size(Size::Fixed(inner), Size::Fixed(34.0))
                .fill(t().background)
                .border(t().ring, 1.0)
                .radius(RADIUS_MD)
                .padding(edges(10.0, 0.0, 10.0, 0.0))
                .align(Align::Center)
                .child(body),
        )
        .child(fixed_label(
            &fit_text(&tr("skills.install_hint"), FS_TINY, inner, false),
            FS_TINY,
            dim(),
            16.0,
        ))
        .child(spacer())
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(32.0))
                .gap(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    pill_button(
                        state,
                        &tr("skills.install_cancel"),
                        "skills.install.cancel",
                        72.0,
                        false,
                    )
                    .on_press(|s: &mut State| s.skills_install_close()),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(
                        "skills.install.confirm",
                        tr("skills.install_confirm"),
                    )
                    .rest(t().primary)
                    .build(
                        row()
                            .size(Size::Fixed(84.0), Size::Fixed(30.0))
                            .radius(RADIUS_MD)
                            .center()
                            .child(fixed_label_medium(
                                &tr("skills.install_confirm"),
                                FS_SMALL,
                                t().primary_foreground,
                                17.0,
                            )),
                        |s: &mut State| s.skills_install_submit(),
                    ),
                ),
        );
    modal_overlay(
        width,
        height,
        scrim(
            "skills.install.scrim",
            &tr("skills.install_cancel"),
            width,
            height,
            120,
            |s: &mut State| s.skills_install_close(),
        ),
        panel,
    )
}

fn import_preview_dialog(
    state: &State,
    preview: &crate::state::SkillImportPreview,
    width: f32,
    height: f32,
) -> El {
    const WARNINGS_SHOWN: usize = 5;
    let dialog_w = 600.0_f32.min(width - 48.0);
    let inner = dialog_w - 40.0;
    let mut warnings: Vec<String> = preview
        .content_warnings
        .iter()
        .take(WARNINGS_SHOWN)
        .map(finding_label)
        .collect();
    if preview.content_warnings.len() > WARNINGS_SHOWN {
        warnings.push(tr_args(
            "skills.import_more",
            &[(
                "n",
                Arg::Usize(preview.content_warnings.len() - WARNINGS_SHOWN),
            )],
        ));
    }
    if !warnings.is_empty() {
        warnings.insert(0, tr("sidebar_home.pins.import_warnings"));
    }
    let warnings_h = warnings.len() as f32 * 21.0;
    let dialog_h = (420.0 + warnings_h).min(height - 32.0);
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let title = tr("skills.import_preview_title");
    let source = tr_args(
        "a11y_i18n.plural.skills.import_source_summary",
        &[
            ("kind", Arg::Str(&preview.source_kind)),
            ("url", Arg::Str(&preview.source_url)),
            ("files", Arg::Usize(preview.files.len())),
            ("bytes", Arg::Usize(preview.total_bytes)),
        ],
    );
    let freshness = preview.freshness_label();
    let replaced = state.skills_import_replaces();
    let attention = if !replaced.is_empty() {
        tr_args(
            "skills.import_replaces",
            &[("names", Arg::Str(&replaced.join(", ")))],
        )
    } else if preview.needs_attention() {
        tr("skills.import_warning")
    } else {
        tr("skills.import_review")
    };
    let mut files = col().size(Size::Grow(1.0), Size::Fixed(150.0)).gap(2.0);
    for file in preview.files.iter().take(6) {
        let flag = if file.executable {
            tr("skills.import_flag_executable")
        } else if file.script {
            tr("skills.import_flag_script")
        } else {
            String::new()
        };
        files = files.child(fixed_label(
            &fit_text(&format!("{}{flag}", file.path), FS_TINY, inner, false),
            FS_TINY,
            if file.executable || file.script {
                yellow()
            } else {
                muted()
            },
            15.0,
        ));
    }
    if preview.files.len() > 6 {
        files = files.child(fixed_label(
            &tr_args(
                "skills.import_more",
                &[("n", Arg::Usize(preview.files.len() - 6))],
            ),
            FS_TINY,
            dim(),
            15.0,
        ));
    }
    let scripts = if preview.scripts.is_empty() {
        tr("skills.import_no_scripts")
    } else {
        format!(
            "{}: {}",
            tr("skills.import_scripts"),
            preview.scripts.join(", ")
        )
    };
    let executables = format!(
        "{}: {}",
        tr("skills.import_executables"),
        preview.executables.len()
    );
    let secrets = if preview.secret_warnings.is_empty() {
        String::new()
    } else {
        format!(
            "{}: {}",
            tr("skills.import_secrets"),
            preview.secret_warnings.join("; ")
        )
    };
    let panel = dialog_surface("skills.import.dialog")
        .role("dialog")
        .label(title.clone())
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(edges(20.0, 18.0, 20.0, 16.0))
        .gap(6.0)
        .child(fixed_label_semibold(&title, FS_LABEL, fg_text(), 18.0))
        .child(fixed_label(
            &fit_text(&source, FS_TINY, inner, false),
            FS_TINY,
            muted(),
            15.0,
        ))
        .child(fixed_label(
            &fit_text(
                &format!("{}: {}", tr("skills.import_freshness"), freshness),
                FS_TINY,
                inner,
                false,
            ),
            FS_TINY,
            dim(),
            15.0,
        ))
        .child(fixed_label(
            &fit_text(&scripts, FS_TINY, inner, false),
            FS_TINY,
            yellow(),
            15.0,
        ))
        .child(fixed_label(
            &fit_text(&executables, FS_TINY, inner, false),
            FS_TINY,
            yellow(),
            15.0,
        ))
        .child(fixed_label(
            &fit_text(&secrets, FS_TINY, inner, false),
            FS_TINY,
            yellow(),
            15.0,
        ))
        .child(fixed_label(
            &fit_text(&attention, FS_SMALL, inner, false),
            FS_SMALL,
            if replaced.is_empty() {
                muted()
            } else {
                yellow()
            },
            17.0,
        ))
        .children(
            warnings
                .iter()
                .map(|text| {
                    fixed_label(
                        &fit_text(text, FS_TINY, inner, false),
                        FS_TINY,
                        yellow(),
                        15.0,
                    )
                })
                .collect::<Vec<_>>(),
        )
        .child(files)
        .child(spacer())
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(32.0))
                .gap(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    pill_button(
                        state,
                        &tr("skills.install_cancel"),
                        "skills.import.cancel",
                        72.0,
                        false,
                    )
                    .on_press(|s: &mut State| s.skills_import_cancel()),
                )
                .child(
                    crate::view::widgets::press::Pressable::new(
                        "skills.import.trust",
                        tr("skills.import_trust"),
                    )
                    .rest(t().primary)
                    .build(
                        row()
                            .size(Size::Fixed(132.0), Size::Fixed(30.0))
                            .radius(RADIUS_MD)
                            .center()
                            .child(fixed_label_medium(
                                &tr("skills.import_trust"),
                                FS_SMALL,
                                t().primary_foreground,
                                17.0,
                            )),
                        |s: &mut State| {
                            s.skills_import_trust();
                        },
                    ),
                ),
        );
    modal_overlay(
        width,
        height,
        scrim(
            "skills.import.scrim",
            &tr("skills.install_cancel"),
            width,
            height,
            120,
            |s: &mut State| s.skills_import_cancel(),
        ),
        panel,
    )
}

fn share_dialog(state: &State, width: f32, height: f32) -> El {
    let path = state
        .skills_share_path_open()
        .unwrap_or_default()
        .to_owned();
    let dialog_w = 460.0_f32.min(width - 48.0);
    let dialog_h = 168.0;
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let inner = dialog_w - 40.0;
    let panel = dialog_surface("skills.share.dialog")
        .role("dialog")
        .label(tr("skills.share_title"))
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(edges(20.0, 18.0, 20.0, 16.0))
        .gap(8.0)
        .child(fixed_label_semibold(
            &tr("skills.share_title"),
            FS_LABEL,
            fg_text(),
            18.0,
        ))
        .child(fixed_label(
            &fit_text(&tr("skills.share_detail"), FS_SMALL, inner, false),
            FS_SMALL,
            muted(),
            18.0,
        ))
        .child(
            row()
                .key("skills.share.path")
                .size(Size::Fixed(inner), Size::Fixed(30.0))
                .fill(t().background)
                .border(t().input, 1.0)
                .radius(RADIUS_MD)
                .padding(edges(8.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&path, FS_SMALL, inner - 16.0, false),
                    FS_SMALL,
                    fg_text(),
                    17.0,
                )),
        )
        .child(spacer())
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(30.0))
                .justify(Justify::End)
                .align(Align::Center)
                .child(
                    pill_button(
                        state,
                        &tr("skills.share_close"),
                        "skills.share.close",
                        72.0,
                        false,
                    )
                    .on_press(|s: &mut State| s.skills_close_share()),
                ),
        );
    modal_overlay(
        width,
        height,
        scrim(
            "skills.share.scrim",
            &tr("skills.share_close"),
            width,
            height,
            120,
            |s: &mut State| s.skills_close_share(),
        ),
        panel,
    )
}
