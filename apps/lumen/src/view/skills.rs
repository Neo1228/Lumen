//! Skills page: skills and custom slash commands from `.claude`, `.agents` and `.lumen` in the
//! user home and the workspace, with enable/disable, open file and template creation.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{SkillEntry, SkillFreshness, SkillKind, SkillScope, SkillTab, State};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{ToolPill, pill_button, pill_toolbar, pill_width};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, LINE_H_SMALL, RADIUS_MD, accent, cyan, dim, divider,
    edges, fg_text, muted, yellow,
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
    let removable = !compact && entry.scope != SkillScope::Plugin;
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
        + pill_width(&toggle_label, 62.0)
        + if compact {
            0.0
        } else {
            pill_width(&open_label, 48.0) + pill_width(&share_label, 48.0) + 2.0 * 4.0
        }
        + cluster_actions * 4.0;
    let text_budget = (width - 20.0 - 56.0 - 8.0 - cluster_w - 4.0 * 8.0).max(12.0);
    let name = fit_text(&entry.name, FS_BODY, text_budget, false);
    let description = if entry.description.is_empty() {
        tr("skills.no_description")
    } else {
        fit_text(&entry.description, FS_SMALL, text_budget, false)
    };
    let badge = scope_badge(entry.scope, entry.source);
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
                (
                    "kind",
                    Arg::Str(&crate::state::i18n::tr_source(entry.kind.label())),
                ),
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
                    &crate::state::i18n::tr_source(entry.kind.label()),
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
                .child(
                    pill_button(
                        state,
                        &toggle_label,
                        &format!("skills.toggle.{index}"),
                        62.0,
                        false,
                    )
                    .on_press(move |s: &mut State| s.skills_toggle_path(&toggle_path_b)),
                )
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
                    .child({
                        let share_path = path_text.clone();
                        pill_button(
                            state,
                            &tr("skills.share"),
                            &format!("skills.share.{index}"),
                            48.0,
                            false,
                        )
                        .on_press(move |s: &mut State| {
                            s.skills_share_path(&share_path);
                        })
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
    let dialog_w = 600.0_f32.min(width - 48.0);
    let dialog_h = 420.0_f32.min(height - 32.0);
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let inner = dialog_w - 40.0;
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
