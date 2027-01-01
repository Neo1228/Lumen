//! The pull-request dialog of the Source Control tab: title, description, reviewers, draft flag
//! and the buttons that regenerate the text or create the request.

use super::fit_path::text_width;
use super::source_control_field::{
    field_fill, field_height, scm_filter_field_labeled, scm_text_field_rows,
};
use super::source_control_widgets::{PILL_H, PillTone, divider, pill};
use crate::icons::{self, AppIcon};
use crate::state::{PrField, ScmField};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_head, fit_text, mono_width, wrap_to_width};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_SMALL,
    RADIUS_MD, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, dim, edges, fg_text,
    inspector_surface, muted, over,
};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{icon_button, is_hovered, spacer};
use lumen_i18n::Arg;

const FIELD_H: f32 = CONTROL;

fn label(text: String, inner: f32) -> El {
    El::text(
        fit_text(&text, FS_CAPTION, inner, true),
        FS_CAPTION,
        muted(),
    )
    .semibold()
    .size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL))
}

/// A field that is not the one holding keyboard text now: a press moves the text field to it.
fn inactive_field(
    state: &State,
    key: &str,
    shown: &str,
    placeholder: &str,
    aria: &str,
    width: f32,
    field: PrField,
) -> El {
    let hovered = is_hovered(state, key);
    let empty = shown.is_empty();
    let text = fit_text(
        if empty { placeholder } else { shown },
        FS_SMALL,
        width - 18.0,
        false,
    );
    crate::view::widgets::press::Pressable::new(key.to_owned(), aria.to_owned())
        .rest(field_fill())
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(FIELD_H))
                .border(
                    if hovered {
                        t().ring
                    } else {
                        over(t().border_strong, field_fill())
                    },
                    1.0,
                )
                .radius(RADIUS_MD)
                .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, SPACE_XS))
                .align(Align::Center)
                .child(
                    El::text(
                        text.clone(),
                        FS_SMALL,
                        if empty { dim() } else { fg_text() },
                    )
                    .size(
                        Size::Fixed(text_width(&text, FS_SMALL, false) + 1.0),
                        Size::Fixed(LINE_H_SMALL),
                    ),
                ),
            move |s: &mut State| s.scm_pr_focus(field),
        )
}

/// The whole dialog, replacing the panel body.
pub(super) fn pr_dialog(state: &State, width: f32, height: f32) -> Option<El> {
    let dialog = state.scm_depth().pr()?;
    let inner = (width - 24.0).max(160.0);
    let mut panel = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(inspector_surface())
        .clip();
    panel = panel
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
                .padding(edges(SPACE_LG, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .gap(SPACE_XS)
                .child(
                    El::text(
                        fit_text(&tr("git.pr.title"), FS_SMALL, inner - 32.0, true),
                        FS_SMALL,
                        fg_text(),
                    )
                    .semibold()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Close,
                        "scm.pr.close",
                        &tr("git.pr.close"),
                        ICON_MD,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.scm_pr_cancel()),
                ),
        )
        .child(divider(width));
    let mut y = 37.0_f32;
    let mut body = col()
        .size(Size::Fixed(width), Size::Auto)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .gap(SPACE_XS);
    y += 8.0;
    body = base_picker(state, body, inner, &mut y);
    body = text_fields(state, body, inner, &mut y);
    body = body.children(draft_toggle(state, inner));
    body = facts_and_warning(state, body, inner);
    if let Some(error) = &dialog.error {
        body = body.child(error_card(error, inner));
    }
    if let Some(url) = &dialog.created {
        body = body.child(created_card(state, url, inner));
    }
    body = body.children(action_buttons(state, inner));
    Some(panel.child(body))
}

/// The branch line; pressing it lists the base branches.
fn base_picker(state: &State, mut body: El, inner: f32, y: &mut f32) -> El {
    let Some(dialog) = state.scm_depth().pr() else {
        return body;
    };
    let branch = state
        .scm_snapshot()
        .and_then(|s| s.branch.clone())
        .unwrap_or_default();
    // Branch line: pressing it lists the base branches.
    let route = format!("{branch} → {}", dialog.base);
    let shown = fit_mono_head(&route, FS_CAPTION, inner - 16.0);
    body = body.child(
        crate::view::widgets::press::Pressable::new("scm.pr.base", tr("nav_flows.pr.base_choose"))
            .build(
                row()
                    .size(Size::Fixed(inner), Size::Fixed(CONTROL_COMPACT))
                    .align(Align::Center)
                    .gap(SPACE_XS)
                    .child(El::mono(shown.clone(), FS_CAPTION, muted()).size(
                        Size::Fixed(mono_width(&shown, FS_CAPTION).ceil() + 1.0),
                        Size::Fixed(LINE_H_SMALL),
                    ))
                    .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())),
                |s: &mut State| s.scm_pr_toggle_base(),
            )
            .hover_wash(state),
    );
    *y += 24.0 + 4.0;
    if dialog.base_open {
        for (index, name) in state.scm_pr_base_choices().into_iter().take(30).enumerate() {
            let key = format!("scm.pr.base.{index}");
            let hovered = is_hovered(state, &key);
            let shown = fit_mono_head(&name, FS_CAPTION, inner - 8.0);
            body = body.child(
                crate::view::widgets::press::Pressable::new(key, name.clone())
                    .rest(if hovered {
                        mix_alpha(t().selected, 30.0, 255)
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(name == dialog.base)
                            .size(Size::Fixed(inner), Size::Fixed(CONTROL_COMPACT))
                            .radius(RADIUS_MD)
                            .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                            .align(Align::Center)
                            .child(El::mono(shown.clone(), FS_CAPTION, fg_text()).size(
                                Size::Fixed(mono_width(&shown, FS_CAPTION).ceil() + 1.0),
                                Size::Fixed(LINE_H_SMALL),
                            )),
                        move |s: &mut State| s.scm_pr_pick_base(&name),
                    ),
            );
            *y += 24.0 + 4.0;
        }
    }
    body
}

/// Title, description and reviewers.
fn text_fields(state: &State, mut body: El, inner: f32, y: &mut f32) -> El {
    let Some(dialog) = state.scm_depth().pr() else {
        return body;
    };
    // Title.
    body = body.child(label(tr("git.pr.field_title"), inner));
    *y += 16.0 + 4.0;
    let title_active = dialog.active == PrField::Title;
    if title_active {
        state.report_scm_field_rect(ScmField::Filter, 12.0, *y, inner, FIELD_H);
        body = body.child(scm_filter_field_labeled(
            state,
            inner,
            &tr("git.pr.placeholder_title"),
            &tr("git.pr.field_title"),
        ));
    } else {
        body = body.child(inactive_field(
            state,
            "scm.pr.title",
            &dialog.title,
            &tr("git.pr.placeholder_title"),
            &tr("git.pr.field_title"),
            inner,
            PrField::Title,
        ));
    }
    *y += FIELD_H + 4.0;
    // Description.
    body = body.child(label(tr("git.pr.field_body"), inner));
    *y += 16.0 + 4.0;
    let (body_field, rows) = scm_text_field_rows(
        state,
        ScmField::Note,
        inner,
        96.0,
        7,
        &tr("git.pr.placeholder_body"),
        &tr("git.pr.field_body"),
    );
    let body_h = field_height(rows, 96.0);
    state.report_scm_field_rect(ScmField::Note, 12.0, *y, inner, body_h);
    body = body.child(body_field);
    *y += body_h + 4.0;
    let drafting = dialog.drafting.is_some();
    let draft_ai = if drafting {
        tr("review_loop.pr.drafting")
    } else {
        tr("review_loop.pr.draft_ai")
    };
    body = body.child(
        row()
            .size(Size::Fixed(inner), Size::Fixed(PILL_H))
            .align(Align::Center)
            .child(spacer())
            .child(pill(
                state,
                "scm.pr.draft_ai",
                &draft_ai,
                PillTone::Plain,
                drafting || dialog.busy || dialog.created.is_some(),
                |s: &mut State| s.scm_pr_draft_with_ai(),
            )),
    );
    *y += PILL_H + 4.0;
    // Reviewers.
    body = body.child(label(tr("git.pr.field_reviewers"), inner));
    *y += 16.0 + 4.0;
    if dialog.active == PrField::Reviewers {
        state.report_scm_field_rect(ScmField::Filter, 12.0, *y, inner, FIELD_H);
        body = body.child(scm_filter_field_labeled(
            state,
            inner,
            &tr("git.pr.placeholder_reviewers"),
            &tr("git.pr.field_reviewers"),
        ));
    } else {
        body = body.child(inactive_field(
            state,
            "scm.pr.reviewers",
            &dialog.reviewers,
            &tr("git.pr.placeholder_reviewers"),
            &tr("git.pr.field_reviewers"),
            inner,
            PrField::Reviewers,
        ));
    }
    body
}

fn draft_toggle(state: &State, inner: f32) -> Option<El> {
    let dialog = state.scm_depth().pr()?;
    // Draft.
    let draft_hover = is_hovered(state, "scm.pr.draft");
    let draft_label = tr("git.pr.draft");
    let mut check = row()
        .size(Size::Fixed(14.0), Size::Fixed(14.0))
        .radius(RADIUS_XS)
        .center();
    check = if dialog.draft {
        check
            .fill(t().accent)
            .border(t().accent, 1.0)
            .child(El::icon(icons::svg(AppIcon::Check), ICON_SM, t().on_accent))
    } else {
        check.border(over(t().border_strong, inspector_surface()), 1.0)
    };
    Some(
        crate::view::widgets::press::Pressable::new("scm.pr.draft", draft_label.clone())
            .rest(if draft_hover {
                mix_alpha(t().selected, 30.0, 255)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(dialog.draft)
                    .size(Size::Fixed(inner), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_MD)
                    .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(check)
                    .child(
                        El::text(draft_label, FS_SMALL, fg_text())
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                |s: &mut State| s.scm_pr_toggle_draft(),
            ),
    )
}

fn error_card(error: &str, inner: f32) -> El {
    let tone = t().danger;
    let lines: Vec<String> = wrap_to_width(error, FS_CAPTION, inner - 20.0, false)
        .into_iter()
        .take(6)
        .collect();
    let mut card = col()
        .key("scm.pr.error")
        .size(
            Size::Fixed(inner),
            Size::Fixed(lines.len() as f32 * LINE_H_SMALL + 16.0),
        )
        .fill(mix_alpha(tone, 8.0, 255))
        .border(mix_alpha(tone, 40.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD));
    for line in lines {
        card = card.child(
            El::text(line, FS_CAPTION, tone)
                .size(Size::Fixed(inner - 20.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    card
}

/// The address of the created pull request, to open or copy.
fn created_card(state: &State, url: &str, inner: f32) -> El {
    let copy_label = tr("git.pr.copy");
    let open_label = tr("nav_flows.pr.open");
    // The actions sit below the address, so it gets the whole card width.
    let url_w = inner - 20.0;
    let shown = fit_mono_head(url, FS_CAPTION, url_w);

    col()
        .key("scm.pr.done")
        .size(
            Size::Fixed(inner),
            Size::Fixed(2.0 * SPACE_MD + 2.0 * LINE_H_SMALL + PILL_H),
        )
        .fill(mix_alpha(t().accent, 10.0, 255))
        .border(mix_alpha(t().accent, 40.0, 255), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
        .child(
            El::text(tr("git.pr.done"), FS_CAPTION, fg_text())
                .semibold()
                .size(Size::Fixed(url_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::mono(shown, FS_CAPTION, muted())
                .size(Size::Fixed(url_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            row()
                .size(Size::Fixed(url_w), Size::Fixed(PILL_H))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(spacer())
                .child(pill(
                    state,
                    "scm.pr.open",
                    &open_label,
                    PillTone::Plain,
                    false,
                    |s: &mut State| s.scm_pr_open_url(),
                ))
                .child(pill(
                    state,
                    "scm.pr.copy",
                    &copy_label,
                    PillTone::Plain,
                    false,
                    |s: &mut State| s.scm_pr_copy_url(),
                )),
        )
}

fn action_buttons(state: &State, inner: f32) -> Option<El> {
    let dialog = state.scm_depth().pr()?;
    // Buttons.
    let regenerate = tr("git.pr.regenerate");
    let cancel = tr("git.pr.cancel");
    let create = if dialog.busy {
        tr("git.pr.creating_short")
    } else {
        tr("git.pr.create")
    };
    let blocked = state.scm_pr_blocker().is_some();
    Some(
        row()
            .size(Size::Fixed(inner), Size::Fixed(PILL_H + 6.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(pill(
                state,
                "scm.pr.regenerate",
                &regenerate,
                PillTone::Plain,
                dialog.busy || dialog.created.is_some(),
                |s: &mut State| s.scm_pr_regenerate(),
            ))
            .child(spacer())
            .child(pill(
                state,
                "scm.pr.cancel",
                &cancel,
                PillTone::Plain,
                dialog.busy,
                |s: &mut State| s.scm_pr_cancel(),
            ))
            .child(pill(
                state,
                "scm.pr.create",
                &create,
                PillTone::Primary,
                blocked,
                |s: &mut State| s.scm_pr_submit(),
            )),
    )
}

/// What the pull request holds and what stands in the way.
fn facts_and_warning(state: &State, mut body: El, inner: f32) -> El {
    let Some(dialog) = state.scm_depth().pr() else {
        return body;
    };
    // Facts.
    let facts = tr_args(
        "a11y_i18n.plural.git.pr.facts",
        &[
            ("commits", Arg::Usize(dialog.commits.len())),
            ("files", Arg::Usize(dialog.files.len())),
        ],
    );
    let mut facts_text = facts;
    if state
        .scm_snapshot()
        .is_some_and(|s| s.upstream.is_none() || s.ahead > 0)
    {
        facts_text.push_str(" · ");
        facts_text.push_str(&tr("git.pr.publish_hint"));
    }
    for line in wrap_to_width(&facts_text, FS_CAPTION, inner, false)
        .into_iter()
        .take(2)
    {
        body = body.child(
            El::text(line, FS_CAPTION, muted()).size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let left_out = state.scm_pr_uncommitted();
    let reason = state
        .scm_pr_blocker()
        .filter(|key| matches!(*key, "git.pr.conflicts" | "git.pr.no_commits"));
    let warning = reason.map(tr).or_else(|| {
        (left_out > 0 && dialog.created.is_none())
            .then(|| tr_args("git.pr.uncommitted", &[("n", Arg::Usize(left_out))]))
    });
    if let Some(warning) = warning {
        for line in wrap_to_width(&warning, FS_CAPTION, inner, false)
            .into_iter()
            .take(3)
        {
            body = body.child(
                El::text(line, FS_CAPTION, t().danger)
                    .size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL)),
            );
        }
        if left_out > 0 {
            body = body.child(pill(
                state,
                "scm.pr.commit_first",
                &tr("git.pr.commit_first"),
                PillTone::Plain,
                dialog.busy,
                |s: &mut State| s.scm_pr_cancel(),
            ));
        }
    }
    body
}

/// Tooltips of the dialog's controls.
pub(super) fn tooltip(key: &str) -> Option<String> {
    Some(match key {
        "scm.pr.close" => tr("git.pr.close"),
        _ => return None,
    })
}
