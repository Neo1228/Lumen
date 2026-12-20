//! The new-workspace dialog: a stacked-label form (`NewWorkspaceComposerCard`). Project select,
//! `Create from` source tabs over the name or issue/PR field, the prompt, then a collapsible
//! `Advanced` list of property rows (branch, base branch, run setup, `More options`) and a footer
//! with Cancel and Create.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{CreateField, FieldBox, NewWorkspaceView};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialogs::{
    BUTTON_H, ButtonKind, NEW_PAD, NEW_W, dialog_button, dialog_frame, error_block, field_text,
    new_workspace_creating,
};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, control_border, dim, edges,
    fg_text, green, muted, over, red,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, hairline, is_hovered, spacer, switch_control,
};

const FOLDER_PLUS: &str = include_str!("../../../../../assets/icons/folder-plus.svg");
const LINK: &str = include_str!("../../../../../assets/icons/link.svg");
const SEARCH: &str = include_str!("../../../../../assets/icons/search.svg");

/// `h-9` input and select.
const FIELD_H: f32 = 36.0;
/// A label line: `h-5 text-xs font-medium`.
const LABEL_H: f32 = 20.0;
/// Property key column of the Advanced rows.
const KEY_W: f32 = 107.0;
/// An Advanced row below its 1px rule.
const ROW_H: f32 = 37.0;
const TAB_W: f32 = 30.0;
/// Tab strip: 24px tab body, 2px active underline inside it, 1px rule below.
const TABS_H: f32 = 27.0;

/// Vertical stack of fixed-height blocks with the running y inside the panel.
struct Stack {
    blocks: Vec<(El, f32)>,
    y: f32,
}

impl Stack {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            y: NEW_PAD + 1.0,
        }
    }

    /// Add a block and return its top edge inside the panel.
    fn push(&mut self, el: El, h: f32) -> f32 {
        let top = self.y;
        self.blocks.push((el, h));
        self.y += h;
        top
    }

    fn gap(&mut self, h: f32) {
        self.push(row().size(Size::Grow(1.0), Size::Fixed(h)), h);
    }
}

fn wash() -> Color {
    // `dark:bg-input/30`.
    if t().dark {
        let input = t().input;
        Color::rgba(
            input.r,
            input.g,
            input.b,
            (f32::from(input.a) * 0.3).round() as u8,
        )
    } else {
        Color::TRANSPARENT
    }
}

fn title_row(state: &State, inner: f32) -> El {
    let title = tr("newws.title");
    let title_w = text_width_px(&title, 16.0, true) + 1.0;
    row()
        .size(Size::Fixed(inner), Size::Fixed(24.0))
        .align(Align::Start)
        .gap(8.0)
        .child(
            El::text(title, 16.0, fg_text())
                .semibold()
                .size(Size::Fixed(title_w), Size::Fixed(22.0)),
        )
        .child(spacer())
        .child(
            row()
                .button("newws.close", tr("overlay.action.close"))
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .radius(RADIUS_MD)
                .fill(if is_hovered(state, "newws.close") {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .center()
                .on_press(|s: &mut State| s.close_nav_overlay())
                .child(El::icon(icons::svg(AppIcon::Close), 14.0, muted())),
        )
}

/// `text-xs font-medium text-muted-foreground` label line with an optional trailing control.
fn label_row(label: &str, optional: bool, trailing: Option<El>) -> El {
    label_row_with(label, optional, LABEL_H, trailing)
}

/// `Create from [Optional]` with a trailing control that is taller than a label line.
fn label_row_h(label: &str, height: f32, trailing: Option<El>) -> El {
    label_row_with(label, true, height, trailing)
}

fn label_row_with(label: &str, optional: bool, height: f32, trailing: Option<El>) -> El {
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .gap(4.0)
        .child(fixed_label_medium(label, FS_SMALL, muted(), 16.0));
    if optional {
        line = line.child(fixed_label(&tr("newws.optional"), FS_SMALL, dim(), 16.0));
    }
    line = line.child(spacer());
    if let Some(trailing) = trailing {
        line = line.child(trailing);
    }
    line
}

/// `size-5` ghost icon button at the end of a label line.
fn icon_button(
    state: &State,
    key: &str,
    label: &str,
    svg: &'static str,
    press: fn(&mut State),
) -> El {
    let hovered = is_hovered(state, key);
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .radius(RADIUS_SM)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .center()
        .on_press(press)
        .child(El::icon(
            svg,
            12.0,
            if hovered { fg_text() } else { muted() },
        ))
}

/// A 36px input or select shell: `rounded-md border border-input dark:bg-input/30`.
fn control(key: &str, label: &str, focused: bool, press: impl Fn(&mut State) + 'static) -> El {
    row()
        .button(key, label.to_owned())
        .size(Size::Grow(1.0), Size::Fixed(FIELD_H))
        .radius(RADIUS_MD)
        .fill(wash())
        .border(if focused { t().ring } else { control_border() }, 1.0)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(press)
}

/// The base branch the worktree starts from, as a chip that steps through the branches.
fn base_chip(state: &State, view: &NewWorkspaceView) -> El {
    let hovered = is_hovered(state, "newws.base_chip");
    let text = if view.base.is_empty() {
        tr("newws.base_default")
    } else {
        view.base.text()
    };
    let shown = fit_text(&text, FS_SMALL, 160.0, false);
    let width =
        (text_width_px(&shown, FS_SMALL, false) + 1.0 + 8.0 * 2.0 + 12.0 + 4.0 + 12.0 + 4.0).ceil();
    row()
        .button("newws.base_chip", tr("newws.base"))
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .radius(RADIUS_MD)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .padding(Edges::xy(8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.new_workspace_cycle_base(1))
        .child(El::icon(icons::svg(AppIcon::GitBranch), 12.0, muted()))
        .child(fixed_label(&shown, FS_SMALL, muted(), 16.0))
        .child(El::icon(
            icons::svg(AppIcon::ChevronsUpDown),
            12.0,
            fg_u8(128),
        ))
}

fn repo_select(state: &State, view: &NewWorkspaceView, inner: f32) -> El {
    let focused = view.focus == CreateField::Repo;
    // Content width: the control minus border, padding, icon, chevron and gaps.
    let room = (inner - 2.0 - 24.0 - 14.0 - 14.0 - 24.0).max(60.0);
    let name = fit_text(&view.repo_name, FS_BODY, room * 0.6, true);
    let name_w = text_width_px(&name, FS_BODY, false) + 1.0;
    let count = (view.repo_count > 1).then(|| {
        tr_args(
            "newws.repositories",
            &[("count", Arg::Usize(view.repo_count))],
        )
    });
    let count_w = count
        .as_ref()
        .map_or(0.0, |text| text_width_px(text, FS_TINY, false) + 9.0);
    let path_budget = (room - name_w - 8.0 - count_w).max(0.0);
    let path = fit_text(&view.repo_path, FS_SMALL, path_budget, false);
    let mut body = control(
        "newws.repo",
        &tr("newws.repository"),
        focused,
        |s: &mut State| {
            s.new_workspace_focus(CreateField::Repo);
            s.new_workspace_cycle_repo(1);
        },
    )
    .child(El::icon(icons::svg(AppIcon::Folder), 14.0, muted()))
    .child(fixed_label_medium(&name, FS_BODY, fg_text(), 18.0));
    if !path.is_empty() {
        body = body.child(fixed_label(&path, FS_SMALL, dim(), 16.0));
    }
    body = body.child(spacer());
    if let Some(count) = count {
        body = body.child(fixed_label(&count, FS_TINY, muted(), 16.0));
    }
    let _ = state;
    body.child(El::icon(icons::svg(AppIcon::ChevronDown), 14.0, muted()))
}

/// Icon-only source tabs (`TabsList variant="line"`): active tab carries a 2px underline.
fn source_tabs(state: &State, from_link: bool) -> El {
    let tab = |key: &'static str, label: String, active: bool, glyph: El, link: bool| {
        let hovered = is_hovered(state, key);
        row()
            .button(key, label)
            .focusable(false)
            .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 1.0))
            .on_press(move |s: &mut State| s.new_workspace_set_source(link))
            .child(
                col()
                    .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 1.0))
                    .child(
                        row()
                            .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 5.0))
                            .center()
                            .child(glyph),
                    )
                    .child(row().size(Size::Fixed(TAB_W), Size::Fixed(2.0)))
                    .child(
                        row()
                            .size(Size::Fixed(TAB_W), Size::Fixed(2.0))
                            .fill(if active {
                                fg_text()
                            } else if hovered {
                                fg_u8(ALPHA_HOVER)
                            } else {
                                Color::TRANSPARENT
                            }),
                    ),
            )
    };
    let tone = |active: bool| if active { fg_text() } else { muted() };
    let name_glyph = El::text("Aa", FS_SMALL, tone(!from_link)).semibold().size(
        Size::Fixed(text_width_px("Aa", FS_SMALL, true) + 1.0),
        Size::Fixed(16.0),
    );
    let link_glyph = El::icon(LINK, 14.0, tone(from_link));
    col()
        .size(Size::Grow(1.0), Size::Fixed(TABS_H))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(TABS_H - 1.0))
                .padding(edges(4.0, 0.0, 0.0, 0.0))
                .gap(6.0)
                .child(tab(
                    "newws.tab.name",
                    tr("newws.tab_name"),
                    !from_link,
                    name_glyph,
                    false,
                ))
                .child(tab(
                    "newws.tab.link",
                    tr("newws.tab_link"),
                    from_link,
                    link_glyph,
                    true,
                )),
        )
        .child(hairline(over(t().border, t().dialog_surface), 1.0))
}

/// Small bordered action inside a field (`Fetch`).
fn field_action(
    state: &State,
    key: &str,
    label: &str,
    enabled: bool,
    checked: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && enabled;
    let width = (text_width_px(label, FS_TINY, false) + 20.0).ceil();
    let mut button = row()
        .button(key, label.to_owned())
        .checked(checked)
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .radius(RADIUS_SM)
        .fill(if checked {
            over(
                Color::rgba(t().primary.r, t().primary.g, t().primary.b, 34),
                t().dialog_surface,
            )
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .border(over(control_border(), t().dialog_surface), 1.0)
        .center()
        .child(fixed_label(
            label,
            FS_TINY,
            if !enabled {
                dim()
            } else if checked {
                fg_text()
            } else {
                muted()
            },
            16.0,
        ));
    if enabled {
        button = button.on_press(press);
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}

/// One `PROPERTY_ROW`: 107px key, then the value, below a 1px rule.
fn property_row(key: &str, value: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(KEY_W), Size::Fixed(18.0))
                .align(Align::Center)
                .child(fixed_label(key, FS_BODY, muted(), 18.0)),
        )
        .child(value)
}

fn rule() -> El {
    hairline(over(t().border, t().dialog_surface), 1.0)
}

/// `Advanced ^` / `More options v` disclosure row.
fn disclosure(
    state: &State,
    key: &str,
    label: &str,
    open: bool,
    h: f32,
    strong: bool,
    press: fn(&mut State),
) -> El {
    let hovered = is_hovered(state, key);
    row()
        .button(key, label.to_owned())
        .size(
            Size::Fixed(text_width_px(label, FS_BODY, false) + 1.0 + 8.0 + 14.0 + 8.0),
            Size::Fixed(h),
        )
        .padding(edges(0.0, 0.0, 8.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(press)
        .child(fixed_label_medium(
            label,
            FS_BODY,
            if strong || hovered {
                fg_text()
            } else {
                muted()
            },
            18.0,
        ))
        .child(
            El::icon(
                icons::svg(AppIcon::ChevronDown),
                14.0,
                if strong || hovered {
                    fg_text()
                } else {
                    muted()
                },
            )
            .key(format!("{key}.chev"))
            .rotate_eased(if open { std::f32::consts::PI } else { 0.0 }),
        )
}

fn setup_detail(view: &NewWorkspaceView) -> (String, bool) {
    let mut parts = Vec::new();
    if view.include_entries > 0 {
        parts.push(tr_args(
            "newws.setup_include",
            &[("n", Arg::Usize(view.include_entries))],
        ));
    }
    if view.include_globs > 0 {
        parts.push(tr_args(
            "newws.setup_globs",
            &[("n", Arg::Usize(view.include_globs))],
        ));
    }
    if view.hook_commands > 0 {
        parts.push(tr_args(
            "newws.setup_hooks",
            &[("hooks", Arg::Usize(view.hook_commands))],
        ));
    }
    if view.setup_script {
        parts.push(if view.script_trusted {
            tr("newws.setup_script_trusted")
        } else {
            tr("newws.setup_script_untrusted")
        });
    }
    let enabled = view.include_entries
        + view.include_globs
        + view.hook_commands
        + usize::from(view.setup_script && view.script_trusted)
        > 0;
    let detail = if parts.is_empty() {
        tr("newws.setup_none_all")
    } else {
        parts.join(" · ")
    };
    (detail, enabled)
}

/// The primary action: label plus the submit chord keycap (`ButtonKeyHint`).
fn create_button(state: &State, enabled: bool) -> El {
    let label = tr("newws.create");
    let hint = if cfg!(target_os = "macos") {
        "⌘↵"
    } else {
        "Ctrl+↵"
    };
    let hovered = is_hovered(state, "newws.create") && enabled;
    let text_w = text_width_px(&label, FS_SMALL, false);
    let hint_w = text_width_px(hint, 10.0, true) + 12.0;
    let width = (text_w + hint_w + 8.0 + 24.0).ceil();
    let fill = if hovered {
        over(
            Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
            t().dialog_surface,
        )
    } else {
        t().primary
    };
    let fore = t().primary_foreground;
    let fade = |c: Color| {
        if enabled {
            c
        } else {
            Color::rgba(c.r, c.g, c.b, (f32::from(c.a) * 0.5) as u8)
        }
    };
    let mut button = row()
        .button("newws.create", label.clone())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .radius(RADIUS_MD)
        .fill(fade(fill))
        .center()
        .gap(8.0)
        .child(
            El::text(label.clone(), FS_SMALL, fade(fore))
                .medium()
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(16.0)),
        )
        .child(
            row()
                .size(Size::Fixed(hint_w), Size::Fixed(18.0))
                .radius(4.0)
                .border(over(Color::rgba(fore.r, fore.g, fore.b, 40), fill), 1.0)
                .center()
                .child(
                    El::text(hint, 10.0, fade(fore))
                        .medium()
                        .size(Size::Fixed(hint_w - 11.0), Size::Fixed(14.0)),
                ),
        );
    if enabled {
        button = button.on_press(|s: &mut State| s.submit_new_workspace());
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}

pub(super) fn new_workspace_dialog(
    state: &State,
    view: &NewWorkspaceView,
    width: f32,
    height: f32,
) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    let inner = panel_w - 2.0 * NEW_PAD - 2.0;
    if view.creating {
        return new_workspace_creating(state, view, panel_w, inner, width, height);
    }
    let mut stack = Stack::new();
    let mut fields: Vec<(&'static str, f32, f32, f32)> = Vec::new();

    stack.push(title_row(state, inner), 24.0);
    stack.gap(26.0);

    // Project.
    stack.push(
        label_row_with(
            &tr("newws.repository"),
            false,
            24.0,
            Some(icon_button(
                state,
                "newws.add_repo",
                &tr("newws.add_repo"),
                FOLDER_PLUS,
                |s: &mut State| s.open_add_repo(),
            )),
        ),
        24.0,
    );
    stack.gap(2.0);
    stack.push(repo_select(state, view, inner), FIELD_H);
    stack.gap(16.0);

    // Create from: label row with the base-branch chip, source tabs over the name or link field.
    stack.push(
        label_row_h(&tr("newws.create_from"), 24.0, Some(base_chip(state, view))),
        24.0,
    );
    stack.gap(8.0);
    stack.push(source_tabs(state, view.from_link), TABS_H);
    stack.gap(5.0);
    let source_y;
    if view.from_link {
        let focused = view.focus == CreateField::Link;
        let fetch_label = if view.linking {
            "…".to_owned()
        } else {
            tr("newws.fetch")
        };
        let fetch_w = text_width_px(&fetch_label, FS_TINY, false) + 20.0;
        let text_w = (inner - 2.0 - 24.0 - 14.0 - 16.0 - fetch_w).max(60.0);
        let body = control(
            "newws.link",
            &tr("newws.link_label"),
            focused,
            |s: &mut State| {
                s.new_workspace_focus(CreateField::Link);
            },
        )
        .child(El::icon(LINK, 14.0, muted()))
        .child(field_text(
            state,
            "newws.link",
            &tr("newws.link_placeholder"),
            focused,
            text_w,
        ))
        .child(field_action(
            state,
            "newws.link.fetch",
            &fetch_label,
            !view.linking && !view.link.is_empty(),
            view.link_status.is_some(),
            |s: &mut State| s.new_workspace_lookup_link(),
        ));
        source_y = stack.push(body, FIELD_H);
        fields.push(("newws.link", source_y, 1.0 + 12.0 + 14.0 + 8.0, text_w));
    } else {
        let focused = view.focus == CreateField::Name;
        let text_w = (inner - 2.0 - 24.0 - 14.0 - 8.0).max(60.0);
        let body = control("newws.name", &tr("newws.name"), focused, |s: &mut State| {
            s.new_workspace_focus(CreateField::Name);
        })
        .child(El::icon(SEARCH, 14.0, muted()))
        .child(field_text(
            state,
            "newws.name",
            &tr("newws.name_placeholder"),
            focused,
            text_w,
        ));
        source_y = stack.push(body, FIELD_H);
        fields.push(("newws.name", source_y, 1.0 + 12.0 + 14.0 + 8.0, text_w));
    }
    let mut link_note = view.link_status.clone().or_else(|| view.link_error.clone());
    if view.linking {
        link_note = Some(tr("newws.looking_up"));
    }
    if view.from_link
        && let Some(note) = link_note
    {
        let failed = view.link_error.is_some() && !view.linking;
        let text = fit_text(&note, FS_TINY, inner, false);
        stack.gap(4.0);
        stack.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .child(fixed_label(
                    &text,
                    FS_TINY,
                    if failed { red() } else { green() },
                    16.0,
                )),
            16.0,
        );
    }
    stack.gap(20.0);

    // Prompt (the agent's first message).
    stack.push(label_row(&tr("newws.prompt_short"), true, None), LABEL_H);
    stack.gap(4.0);
    let prompt_focus = view.focus == CreateField::Prompt;
    let prompt_w = (inner - 2.0 - 24.0).max(60.0);
    let prompt_y = stack.push(
        control(
            "newws.prompt",
            &tr("newws.prompt_short"),
            prompt_focus,
            |s: &mut State| {
                s.new_workspace_focus(CreateField::Prompt);
            },
        )
        .child(field_text(
            state,
            "newws.prompt",
            &tr("newws.prompt_placeholder"),
            prompt_focus,
            prompt_w,
        )),
        FIELD_H,
    );
    fields.push(("newws.prompt", prompt_y, 1.0 + 12.0, prompt_w));

    // Advanced.
    stack.gap(6.0);
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(52.0))
            .align(Align::Center)
            .child(disclosure(
                state,
                "newws.advanced",
                &tr("newws.advanced"),
                view.advanced_open,
                FIELD_H,
                true,
                |s: &mut State| s.new_workspace_toggle_advanced(),
            )),
        52.0,
    );
    if view.advanced_open {
        stack.push(rule(), 1.0);
        // Branch the worktree gets, and where it goes.
        let branch = if view.name.is_empty() && !view.from_link {
            tr("newws.branch_auto")
        } else if view.destination.is_empty() {
            view.branch.clone()
        } else {
            format!("{} · {}", view.branch, view.destination)
        };
        let branch = fit_text(&branch, FS_BODY, inner - KEY_W, false);
        stack.push(
            property_row(
                &tr("newws.branch"),
                fixed_label(&branch, FS_BODY, dim(), 18.0),
            ),
            ROW_H,
        );
        stack.push(rule(), 1.0);
        // Base branch with a fetch toggle.
        let base_focus = view.focus == CreateField::Base;
        let hint = (view.branch_count > 1).then(|| {
            tr_args(
                "newws.base_count",
                &[("count", Arg::Usize(view.branch_count))],
            )
        });
        let fetch = tr("newws.fetch");
        let fetch_w = text_width_px(&fetch, FS_TINY, false) + 20.0;
        let hint_w = hint
            .as_ref()
            .map_or(0.0, |text| text_width_px(text, FS_TINY, false) + 9.0);
        let base_w = (inner - KEY_W - 8.0 - fetch_w - hint_w - 8.0).max(40.0);
        let mut value = row()
            .size(Size::Grow(1.0), Size::Fixed(ROW_H))
            .align(Align::Center)
            .gap(8.0)
            .child(field_text(state, "newws.base", "main", base_focus, base_w));
        value = value.child(spacer());
        if let Some(hint) = hint {
            value = value.child(fixed_label(&hint, FS_TINY, dim(), 16.0));
        }
        value = value.child(field_action(
            state,
            "newws.fetch",
            &fetch,
            true,
            view.fetch_base,
            |s: &mut State| s.new_workspace_toggle_fetch(),
        ));
        let base_row = row()
            .key("newws.base.row")
            .size(Size::Grow(1.0), Size::Fixed(ROW_H))
            .align(Align::Center)
            .child(
                row()
                    .button("newws.base", tr("newws.base"))
                    .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                    .align(Align::Center)
                    .on_press(|s: &mut State| s.new_workspace_focus(CreateField::Base))
                    .child(fixed_label(
                        &tr("newws.base"),
                        FS_BODY,
                        if base_focus { fg_text() } else { muted() },
                        18.0,
                    )),
            )
            .child(value);
        let base_y = stack.push(base_row, ROW_H);
        fields.push(("newws.base", base_y, KEY_W, base_w));
        stack.push(rule(), 1.0);
        // Run setup.
        let (detail, enabled) = setup_detail(view);
        let detail_w = (inner - KEY_W - 36.0 - 12.0 - 4.0).max(40.0);
        let detail = fit_text(&detail, FS_SMALL, detail_w, false);
        stack.push(
            property_row(
                &tr("newws.run_setup"),
                row()
                    .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                    .align(Align::Center)
                    .gap(12.0)
                    .child(fixed_label(&detail, FS_SMALL, dim(), 16.0))
                    .child(spacer())
                    .child(switch_control(
                        state,
                        "newws.setup",
                        &tr("newws.run_setup"),
                        view.run_setup && enabled,
                        |s: &mut State, _on| s.new_workspace_toggle_setup(),
                    )),
            ),
            ROW_H,
        );
        stack.push(rule(), 1.0);
        if view.more_open {
            // Prompt queue.
            let queue_focus = view.focus == CreateField::Queue;
            let count = (!view.queued.is_empty()).then(|| {
                tr_args(
                    "newws.queued_count",
                    &[("n", Arg::Usize(view.queued.len()))],
                )
            });
            let count_w = count
                .as_ref()
                .map_or(0.0, |text| text_width_px(text, FS_TINY, false) + 9.0);
            let queue_w = (inner - KEY_W - count_w - 8.0).max(40.0);
            let mut queue_value = row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .align(Align::Center)
                .gap(8.0)
                .child(field_text(
                    state,
                    "newws.queue",
                    &tr("newws.queue_placeholder"),
                    queue_focus,
                    queue_w,
                ))
                .child(spacer());
            if let Some(count) = count {
                queue_value = queue_value.child(fixed_label(&count, FS_TINY, muted(), 16.0));
            }
            let queue_row = row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .align(Align::Center)
                .child(
                    row()
                        .button("newws.queue", tr("newws.queue_label"))
                        .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                        .align(Align::Center)
                        .on_press(|s: &mut State| s.new_workspace_focus(CreateField::Queue))
                        .child(fixed_label(
                            &fit_text(&tr("newws.queue_label"), FS_BODY, KEY_W - 8.0, false),
                            FS_BODY,
                            if queue_focus { fg_text() } else { muted() },
                            18.0,
                        )),
                )
                .child(queue_value);
            let queue_y = stack.push(queue_row, ROW_H);
            fields.push(("newws.queue", queue_y, KEY_W, queue_w));
            if !view.queued.is_empty() {
                let listed: Vec<String> = view
                    .queued
                    .iter()
                    .enumerate()
                    .map(|(i, prompt)| format!("{}. {}", i + 1, prompt.replace('\n', " ")))
                    .collect();
                let text = fit_text(&listed.join("  "), FS_TINY, inner - KEY_W, false);
                stack.push(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(20.0))
                        .padding(edges(KEY_W, 0.0, 0.0, 0.0))
                        .child(fixed_label(&text, FS_TINY, muted(), 16.0)),
                    20.0,
                );
            }
            stack.push(rule(), 1.0);
            // Sparse checkout preset.
            let preset = fit_text(&view.preset_label, FS_BODY, inner - KEY_W - 8.0, false);
            let sparse_row = row()
                .button("newws.sparse", tr("newws.sparse_preset"))
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .align(Align::Center)
                .on_press(|s: &mut State| {
                    s.new_workspace_focus(CreateField::Sparse);
                    s.new_workspace_cycle_sparse(1);
                })
                .child(
                    row()
                        .size(Size::Fixed(KEY_W), Size::Fixed(18.0))
                        .align(Align::Center)
                        .child(fixed_label(
                            &fit_text(&tr("newws.sparse_preset"), FS_BODY, KEY_W - 8.0, false),
                            FS_BODY,
                            muted(),
                            18.0,
                        )),
                )
                .child(fixed_label(&preset, FS_BODY, dim(), 18.0));
            stack.push(sparse_row, ROW_H);
            stack.push(rule(), 1.0);
        }
        stack.push(
            disclosure(
                state,
                "newws.more",
                &tr("newws.more"),
                view.more_open,
                40.0,
                false,
                |s: &mut State| s.new_workspace_toggle_more(),
            ),
            40.0,
        );
    }
    stack.gap(if view.advanced_open { 15.0 } else { 16.0 });
    if let Some(message) = view.error.as_deref() {
        let (block, h) = error_block(message, inner);
        stack.push(block, h);
        stack.gap(12.0);
    }
    // Footer: Cancel and the primary Create.
    let can_create = view.problem.is_none();
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
            .gap(8.0)
            .align(Align::Center)
            .child(spacer())
            .child(dialog_button(
                state,
                "newws.cancel",
                &tr("common.cancel"),
                ButtonKind::Ghost,
                true,
                |s: &mut State| s.close_nav_overlay(),
            ))
            .child(create_button(state, can_create)),
        BUTTON_H,
    );
    let panel_h = stack.y + NEW_PAD + 1.0;
    let mut panel = dialog_surface("newws.panel")
        .padding(Edges::all(NEW_PAD))
        .gap(0.0);
    for (block, _) in stack.blocks {
        panel = panel.child(block);
    }
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    for (key, y, dx, w) in fields {
        state.report_field_box(
            key,
            FieldBox {
                x: left + NEW_PAD + 1.0 + dx,
                y: top + y + (FIELD_H - 18.0) / 2.0,
                w,
                h: 18.0,
                font: FS_BODY,
            },
        );
    }
    dialog_frame(
        "newws.scrim",
        &tr("newws.title"),
        panel,
        panel_w,
        panel_h,
        width,
        height,
    )
}
