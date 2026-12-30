//! The "Getting started" dialog: a header with the title and "Hide checklist", a left list of the
//! eleven milestones in two groups (Setup 1-9, Milestones 10-11, each with a done count) and, to
//! the right, the selected step with what the app sees and the button that does it.

use crate::icons::{self, AppIcon};
use crate::state::{SetupAction, SetupGuideView, SetupMilestone};
use crate::theme_tokens::HAIRLINE;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_2XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::theme_tokens::{SPACE_2XL_PLUS, SPACE_2XS_PLUS, SPACE_XL_PLUS, SPACE_XS_PLUS};
use crate::view::dialog_scroll::{DIALOG_MARGIN, scroll_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialogs::dialog_frame;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::edges;
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, RADIUS_MD, dim, fg_body, fg_text, green,
    muted, over,
};
use crate::view::theme::{FS_XL, ICON_MD, ICON_SM, ICON_XL, RADIUS_LG};
use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered,
    spacer,
};
use lumen_i18n::Arg;

const SETUP_W: f32 = 1080.0;
const SETUP_H: f32 = 780.0;
/// `py-4` around an 18px/28px title, `gap-1` and a 14px/20px description.
const HEAD_H: f32 = 85.0;
const PAD_X: f32 = 28.0;
const NAV_W: f32 = 256.0;
const NAV_ROW_H: f32 = 36.0;
const NAV_GAP: f32 = 2.0;
const GROUP_H: f32 = 28.0;
const STEP_GAP: f32 = 24.0;

fn glyph(svg: SetupAction) -> &'static str {
    match svg {
        SetupAction::OpenNotifications => icons::svg(AppIcon::Inbox),
        SetupAction::ChooseModel => icons::svg(AppIcon::Bot),
        SetupAction::OpenAppearance => icons::svg(AppIcon::Eye),
        SetupAction::OpenAgentSurface => icons::svg(AppIcon::SquareTerminal),
        SetupAction::OpenCodeHosts => crate::view::brand_marks::mark("github")
            .map_or_else(|| icons::svg(AppIcon::GitFork), |(svg, _)| svg),
        SetupAction::OpenSkills => icons::svg(AppIcon::ListChecks),
        SetupAction::OpenIntegrations => icons::svg(AppIcon::Plug),
        SetupAction::OpenRepoSettings => icons::svg(AppIcon::Settings),
        SetupAction::AddProject => icons::svg(AppIcon::FolderOpen),
        SetupAction::NewWorkspace => icons::svg(AppIcon::GitBranch),
        SetupAction::OpenBrowser => icons::svg(AppIcon::Globe),
    }
}

pub(in crate::view) fn setup_guide_dialog(
    state: &State,
    view: &SetupGuideView,
    width: f32,
    height: f32,
) -> El {
    let panel_w = SETUP_W.min(width - 48.0);
    let panel_h = SETUP_H
        .min(height - 48.0)
        .max(420.0)
        .min(height - 2.0 * DIALOG_MARGIN);
    let inner_w = panel_w - 2.0;
    let view_h = panel_h - 2.0 - HEAD_H - 1.0;
    // The two columns keep their full height; a shorter panel scrolls them.
    let body_h = view_h.max(nav_height(view.steps.len()) + 38.0);
    // As wide as the longest step title, so long as the detail keeps the larger half.
    let longest = view
        .steps
        .iter()
        .map(|step| {
            text_width_px(&tr(&step.milestone.text_id("title")), FS_BODY + 1.0, false) + 80.0
        })
        .fold(0.0, f32::max);
    let nav_w = if panel_w < 760.0 {
        140.0
    } else {
        longest.clamp(NAV_W, (inner_w * 0.5).max(NAV_W))
    };
    let detail_w = inner_w - 2.0 * PAD_X - nav_w - STEP_GAP * 2.0 - 1.0;
    let body = row()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .padding(Edges::xy(PAD_X, SPACE_2XL_PLUS + HAIRLINE))
        .gap(STEP_GAP)
        .child(nav_column(state, view, nav_w, body_h - 38.0))
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Grow(1.0))
                .fill(t().border),
        )
        .child(detail_column(state, view, detail_w, body_h - 38.0));
    let (body, _, _) = scroll_body(state, "setup", col().child(body), inner_w, view_h);
    let panel = dialog_surface("setup.panel")
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header(state, view, inner_w))
        .child(hairline(t().border, 1.0))
        .child(body);
    dialog_frame(
        "setup.scrim",
        &tr("setup.title"),
        panel,
        panel_w,
        panel_h,
        width,
        height,
    )
}

fn header(state: &State, view: &SetupGuideView, inner_w: f32) -> El {
    let hide_label = if view.hidden {
        tr("setup.show")
    } else {
        tr("setup.hide")
    };
    let hide_w = (text_width_px(&hide_label, FS_SMALL, false) + 16.0).ceil();
    let hide_hover = is_hovered(state, "setup.hide");
    row()
        .size(Size::Grow(1.0), Size::Fixed(HEAD_H))
        .padding(edges(PAD_X, 0.0, SPACE_2XL, 0.0))
        .gap(SPACE_XS)
        .align(Align::Start)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(HEAD_H))
                .padding(edges(0.0, SPACE_2XL_PLUS, 0.0, 0.0))
                .gap(SPACE_2XS_PLUS)
                .child(
                    El::text(tr("setup.title"), FS_XL, fg_text())
                        .semibold()
                        .size(
                            Size::Fixed(text_width_px(&tr("setup.title"), 18.0, true) + 1.0),
                            Size::Fixed(28.0),
                        ),
                )
                .child(fixed_label(
                    &fit_text(&tr("setup.subtitle"), 14.0, inner_w - 260.0, false),
                    14.0,
                    muted(),
                    20.0,
                )),
        )
        .child(
            row()
                .size(Size::Fixed(hide_w), Size::Fixed(24.0 + 13.0))
                .padding(edges(0.0, SPACE_XL + HAIRLINE, 0.0, 0.0))
                .child(
                    crate::view::widgets::press::Pressable::new("setup.hide", hide_label.clone())
                        .rest(if hide_hover {
                            fg_u8(ALPHA_HOVER)
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(Size::Fixed(hide_w), Size::Fixed(24.0))
                                .radius(RADIUS_MD)
                                .center()
                                .child(fixed_label_medium(&hide_label, FS_SMALL, fg_body(), 16.0)),
                            move |s: &mut State| {
                                if s.checklist_hidden() {
                                    s.setup_guide_show_row();
                                } else {
                                    s.hide_checklist();
                                    s.close_nav_overlay();
                                }
                            },
                        ),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(24.0), Size::Fixed(24.0 + 13.0))
                .padding(edges(0.0, SPACE_XL + HAIRLINE, 0.0, 0.0))
                .child(crate::view::widgets::controls::dialog_close(
                    state,
                    "setup.close",
                    &tr("common.close_dialog"),
                    |s: &mut State| s.close_nav_overlay(),
                )),
        )
}

/// Height of the milestone list: two group labels, the gap between the groups and the rows.
fn nav_height(rows: usize) -> f32 {
    2.0 * GROUP_H + 11.0 + rows as f32 * NAV_ROW_H + (rows as f32 + 2.0) * NAV_GAP
}

/// A group label (`SETUP 1/9`) above its rows.
fn group_label(title: &str, done: usize, total: usize) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(GROUP_H))
        .padding(Edges::xy(0.0, 0.0))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(fixed_label_medium(
            &title.to_uppercase(),
            FS_TINY,
            muted(),
            16.0,
        ))
        .child(fixed_label(
            &format!("{done}/{total}"),
            FS_TINY,
            muted(),
            16.0,
        ))
}

fn step_mark(done: bool, number: usize) -> El {
    if done {
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .radius(RADIUS_LG)
            .fill(fg_text())
            .center()
            .child(El::icon(
                icons::svg(AppIcon::Check),
                ICON_SM,
                t().background,
            ))
    } else {
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .radius(RADIUS_LG)
            .center()
            .child(fixed_label(&number.to_string(), FS_TINY, muted(), 16.0))
    }
}

fn nav_column(state: &State, view: &SetupGuideView, width: f32, height: f32) -> El {
    let mut column = col()
        .key("setup.list")
        .role("list")
        .label(tr("setup.title"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(NAV_GAP);
    let mut group_open: Option<bool> = None;
    for step in &view.steps {
        let setup = step.milestone.is_setup();
        if group_open != Some(setup) {
            if group_open.is_some() {
                column = column.child(row().size(Size::Grow(1.0), Size::Fixed(11.0)));
            }
            let (done, total) = if setup { view.setup } else { view.milestones };
            column = column.child(group_label(
                &if setup {
                    tr("setup.group.setup")
                } else {
                    tr("setup.group.milestones")
                },
                done,
                total,
            ));
            group_open = Some(setup);
        }
        let key = format!("setup.step.{}", step.milestone.slug());
        let hovered = is_hovered(state, &key);
        let milestone = step.milestone;
        let title = tr(&milestone.text_id("title"));
        column = column.child(
            crate::view::widgets::press::Pressable::new(key, title.clone())
                .rest(if step.selected {
                    t().accent
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(step.selected)
                        .size(Size::Grow(1.0), Size::Fixed(NAV_ROW_H))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(0.0, 0.0))
                        .gap(SPACE_LG)
                        .align(Align::Center)
                        .child(row().size(Size::Fixed(0.0), Size::Fixed(1.0)))
                        .child(step_mark(step.done, step.number))
                        .child(fixed_label(
                            &fit_text(&title, FS_BODY + 1.0, width - 52.0, false),
                            FS_BODY + 1.0,
                            if step.selected {
                                t().accent_foreground
                            } else if step.done {
                                fg_body()
                            } else {
                                fg_text()
                            },
                            20.0,
                        )),
                    move |s: &mut State| s.setup_guide_select(milestone),
                ),
        );
    }
    column
}

fn wrapped(text: &str, size: f32, color: Color, width: f32, line_h: f32) -> (El, f32) {
    let lines = wrap_to_width(text, size, width, false);
    let height = lines.len().max(1) as f32 * line_h;
    let mut block = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for line in lines {
        let w = (text_width_px(&line, size, false) + 1.0).min(width);
        block = block.child(El::text(line, size, color).size(Size::Fixed(w), Size::Fixed(line_h)));
    }
    (block, height)
}

fn detail_column(state: &State, view: &SetupGuideView, width: f32, height: f32) -> El {
    let title = tr(&view.selected.text_id("title"));
    let desc = tr(&view.selected.text_id("desc"));
    let (desc_el, desc_h) = wrapped(&desc, FS_BODY, muted(), width, 20.0);
    let (status_text, status_color, status_icon) = if view.selected_done {
        (tr("setup.done"), green(), icons::svg(AppIcon::Check))
    } else {
        (tr("setup.todo"), muted(), icons::svg(AppIcon::CircleDot))
    };
    let fact = fact_text(view);
    let mut status = row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .radius(RADIUS_LG)
        .border(over(t().border, t().dialog_surface), 1.0)
        .padding(Edges::xy(SPACE_2XL, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(El::icon(status_icon, ICON_MD, status_color))
        .child(fixed_label_medium(
            &status_text,
            FS_BODY,
            status_color,
            18.0,
        ));
    if let Some(fact) = fact {
        let status_w = text_width_px(&status_text, FS_BODY, true) + 1.0;
        let fact_budget = (width - 32.0 - 14.0 - 8.0 * 2.0 - status_w).max(0.0);
        if fact_budget >= 24.0 {
            status = status.child(spacer()).child(fixed_label(
                &fit_text(&fact, FS_SMALL, fact_budget, false),
                FS_SMALL,
                muted(),
                16.0,
            ));
        }
    }
    let action_label = tr(&view.selected.text_id("action"));
    let milestone = view.selected;
    // Sized by the kit itself, so a long label keeps the 12px padding.
    let mut spec = ButtonSpec::new("setup.act", &action_label)
        .variant(if view.selected_done {
            ButtonVariant::Ghost
        } else {
            ButtonVariant::Primary
        })
        .font(FS_SMALL)
        .radius(RADIUS_MD);
    if view.selected_done {
        spec = spec.ink(muted());
    }
    let action = Button::new(spec)
        .on_press(move |s: &mut State| s.setup_guide_act(milestone))
        .build(state);
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, SPACE_XS_PLUS, 0.0, 0.0))
        .gap(SPACE_XL_PLUS)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .gap(SPACE_XL)
                .align(Align::Center)
                .child(El::icon(glyph(view.action), ICON_XL, muted()))
                .child(fixed_label_semibold(
                    &fit_text(&title, 20.0, width - 40.0, true),
                    20.0,
                    fg_text(),
                    28.0,
                )),
        )
        .child(desc_el.size(Size::Grow(1.0), Size::Fixed(desc_h)))
        .child(status)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .child(action)
                .child(spacer()),
        )
        .child(spacer())
        .child(fixed_label(
            &fit_text(
                &tr_args(
                    "a11y_i18n.plural.setup.progress_hint",
                    &[
                        ("done", Arg::Usize(view.setup.0 + view.milestones.0)),
                        ("total", Arg::Usize(view.setup.1 + view.milestones.1)),
                    ],
                ),
                FS_CAPTION,
                width,
                false,
            ),
            FS_CAPTION,
            dim(),
            16.0,
        ))
}

/// What the app sees for the step, in words; `None` when the step has nothing to count.
fn fact_text(view: &SetupGuideView) -> Option<String> {
    let id = match view.selected {
        SetupMilestone::DefaultAgent => "setup.default_agent.fact",
        SetupMilestone::Skills => "setup.skills.fact",
        SetupMilestone::Integrations => "setup.integrations.fact",
        SetupMilestone::MultipleRepos => "setup.multiple_repos.fact",
        SetupMilestone::TwoTasks => "setup.two_tasks.fact",
        _ => return None,
    };
    Some(tr_args(id, &[("value", Arg::Str(&view.value))]))
}
