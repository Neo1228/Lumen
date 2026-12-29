//! The new-workspace dialog: a stacked-label form (`NewWorkspaceComposerCard`). Project select,
//! `Create from` source tabs over the name or issue/PR field, the prompt, then a collapsible
//! `Advanced` list of property rows (branch, base branch, run setup, `More options`) and a footer
//! with Cancel and Create.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{CreateField, FieldBox, NewWorkspaceView, SourceTab, WorkspaceAgent};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialogs::{
    BUTTON_H, NEW_PAD, NEW_W, dialog_frame, error_block, field_text, field_text_sized,
    new_workspace_creating,
};
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_to_width};
use crate::view::theme::ALPHA_HALF;
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_SMALL, FS_TINY, FS_XL, RADIUS_MD, RADIUS_SM, control_border, dim,
    edges, fg_text, green, muted, over, red, yellow,
};
use crate::view::theme::{FS_3XS, ICON_MD, ICON_SM};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    checkbox, dialog_surface, fixed_label, fixed_label_medium, hairline, is_hovered, spacer,
    switch_control,
};

const FOLDER_PLUS: &str = include_str!("../../../../../assets/icons/folder-plus.svg");
const SMILE: &str = include_str!("../../../../../assets/icons/smile.svg");
const SLIDERS: &str = include_str!("../../../../../assets/icons/settings-2.svg");
const LINK: &str = include_str!("../../../../../assets/icons/link.svg");
const SEARCH: &str = include_str!("../../../../../assets/icons/search.svg");

/// `h-9` input and select.
const FIELD_H: f32 = 36.0;
/// Input text (`md:text-sm`).
const INPUT_FS: f32 = 14.0;
/// Property key column of the Advanced rows.
const KEY_W: f32 = 107.0;
/// An Advanced row below its 1px rule.
const ROW_H: f32 = 37.0;
const TAB_W: f32 = 30.0;
/// A project row of the task list: name over branch and folder.
const ALSO_ROW_H: f32 = 40.0;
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

    /// Move down to `top` (measured from the panel's top edge).
    fn at(&mut self, top: f32) {
        let gap = top - self.y;
        if gap > 0.0 {
            self.gap(gap);
        }
    }
}

fn wash() -> Color {
    // `dark:bg-input/30`.
    if t().dark {
        let input = t().input;
        crate::view::theme::wash(input, (f32::from(input.a) * 0.3).round() as u8)
    } else {
        Color::TRANSPARENT
    }
}

/// Height of the dialog title line.
const TITLE_ROW_H: f32 = 26.0;

fn title_row(inner: f32) -> El {
    // The menu item, the sidebar button and the dialog all say "New workspace".
    let title = tr("newws.title");
    let title_w = text_width_px(&title, FS_XL, true) + 1.0;
    row()
        .size(Size::Fixed(inner), Size::Fixed(TITLE_ROW_H))
        .child(
            El::text(title, FS_XL, fg_text())
                .semibold()
                .size(Size::Fixed(title_w), Size::Fixed(TITLE_ROW_H)),
        )
}

/// The close button in the panel's top-right corner (`absolute top-4 right-4`).
fn close_button(state: &State) -> El {
    crate::view::widgets::controls::dialog_close(
        state,
        "newws.close",
        &tr("overlay.action.close"),
        |s: &mut State| s.close_nav_overlay(),
    )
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
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, label, svg)
            .icon_size(ICON_SM)
            .ink(if hovered { fg_text() } else { muted() })
            .fill(if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM),
        press,
    )
}

/// A 36px input or select shell: `rounded-md border border-input dark:bg-input/30`.
fn control(key: &str, label: &str, focused: bool, press: impl Fn(&mut State) + 'static) -> El {
    let field = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Grow(1.0), Size::Fixed(FIELD_H))
        .radius(RADIUS_MD)
        .fill(wash())
        .border(if focused { t().ring } else { control_border() }, 1.0)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(press);
    if focused {
        let width = match field.style.width {
            Size::Fixed(w) => w,
            _ => 0.0,
        };
        if width > 0.0 {
            return crate::view::widgets::input_frame(field, width, FIELD_H, RADIUS_MD);
        }
    }
    field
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
        (mono_width(&shown, FS_SMALL) + 1.0 + 8.0 * 2.0 + 12.0 + 4.0 + 12.0 + 4.0 + 2.0).ceil();
    crate::view::widgets::press::Pressable::new("newws.base_chip", tr("newws.base"))
        .rest(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(24.0))
                .radius(RADIUS_MD)
                .border(over(control_border(), t().dialog_surface), 1.0)
                .padding(Edges::xy(8.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .child(El::icon(icons::svg(AppIcon::GitBranch), ICON_SM, muted()))
                .child(El::mono(shown.clone(), FS_SMALL, muted()).size(
                    Size::Fixed(mono_width(&shown, FS_SMALL) + 1.0),
                    Size::Fixed(16.0),
                ))
                .child(El::icon(
                    icons::svg(AppIcon::ChevronsUpDown),
                    ICON_SM,
                    fg_u8(ALPHA_HALF),
                )),
            |s: &mut State| s.new_workspace_cycle_base(1),
        )
}

/// The project badge: two initials on a tinted square (`OR`).
fn project_badge(name: &str) -> El {
    let initials: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    let hash = name.bytes().fold(7u32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u32::from(b))
    });
    let tints = [
        Color::rgb(0x8b, 0x5c, 0xf6), // token-ignore: project swatch the user picks
        Color::rgb(0x3b, 0x82, 0xf6), // token-ignore: project swatch the user picks
        Color::rgb(0x14, 0xb8, 0xa6), // token-ignore: project swatch the user picks
        Color::rgb(0xf9, 0x73, 0x16), // token-ignore: project swatch the user picks
        Color::rgb(0xec, 0x48, 0x99), // token-ignore: project swatch the user picks
        Color::rgb(0x22, 0xc5, 0x5e), // token-ignore: project swatch the user picks
    ];
    let tint = tints[(hash as usize) % tints.len()];
    let text_w = text_width_px(&initials, 10.0, true) + 1.0;
    row()
        .size(Size::Fixed(20.0), Size::Fixed(16.0))
        .radius(RADIUS_SM)
        .fill(crate::view::theme::wash(tint, 46))
        .center()
        .child(
            El::text(initials, FS_3XS, tint)
                .semibold()
                .size(Size::Fixed(text_w), Size::Fixed(14.0)),
        )
}

fn repo_select(state: &State, view: &NewWorkspaceView, width: f32) -> El {
    let focused = view.focus == CreateField::Repo;
    let room = (width - 2.0 - 24.0 - 20.0 - 14.0 - 16.0).max(40.0);
    let name = fit_text(&view.repo_name, FS_BODY + 1.0, room, false);
    control(
        "newws.repo",
        &tr("newws.repository"),
        focused,
        |s: &mut State| {
            s.new_workspace_focus(CreateField::Repo);
            s.new_workspace_cycle_repo(1);
        },
    )
    .hover_wash(state)
    .size(Size::Fixed(width), Size::Fixed(FIELD_H))
    .child(project_badge(&view.repo_name))
    .child(fixed_label(&name, FS_BODY + 1.0, fg_text(), 20.0))
    .child(spacer())
    .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted()))
}

/// `Run on`: the one target this build runs on, with the way to the others in Settings.
fn run_target_select(state: &State) -> El {
    control(
        "newws.run_on",
        &tr("newws.run_on"),
        false,
        |s: &mut State| s.new_workspace_open_targets(),
    )
    .hover_wash(state)
    .child(El::icon(
        icons::svg(AppIcon::SquareTerminal),
        ICON_MD,
        muted(),
    ))
    .child(fixed_label(
        &tr("newws.run_local"),
        FS_BODY + 1.0,
        fg_text(),
        20.0,
    ))
    .child(spacer())
    .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted()))
}

/// Icon-only source tabs (`TabsList variant="line"`): the active tab carries a 1px underline
/// clipped directly above the 1px strip rule.
fn source_tabs(state: &State, active: SourceTab) -> El {
    let tab =
        |key: &'static str, label: String, on: bool, glyph: El, to: SourceTab| {
            let hovered = is_hovered(state, key);
            crate::view::widgets::press::Pressable::new(key, label)
                .focusable(false)
                .build(
                    row()
                        .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 1.0))
                        .child(
                            col()
                                .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 1.0))
                                .child(
                                    row()
                                        .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 2.0))
                                        .center()
                                        .child(glyph),
                                )
                                .child(row().size(Size::Fixed(TAB_W), Size::Fixed(1.0)).fill(
                                    if on {
                                        fg_text()
                                    } else if hovered {
                                        fg_u8(ALPHA_HOVER)
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                )),
                        ),
                    move |s: &mut State| s.new_workspace_set_tab(to),
                )
        };
    let tone = |on: bool| if on { fg_text() } else { muted() };
    let icon = |app: AppIcon, on: bool| El::icon(icons::svg(app), ICON_MD, tone(on));
    let github_icon = |on: bool| {
        crate::view::brand_marks::mark_el("github", ICON_MD, tone(on))
            .unwrap_or_else(|| icon(AppIcon::GitFork, on))
    };
    let name_on = active == SourceTab::Name;
    let name_glyph = El::text("Aa", FS_SMALL, tone(name_on)).semibold().size(
        Size::Fixed(text_width_px("Aa", FS_SMALL, true) + 1.0),
        Size::Fixed(16.0),
    );
    col()
        .size(Size::Grow(1.0), Size::Fixed(TABS_H))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(TABS_H - 1.0))
                .padding(edges(4.0, 0.0, 0.0, 0.0))
                .gap(6.0)
                .child(tab(
                    "newws.tab.smart",
                    tr("newws.tab_smart"),
                    active == SourceTab::Smart,
                    icon(AppIcon::Sparkles, active == SourceTab::Smart),
                    SourceTab::Smart,
                ))
                .child(tab(
                    "newws.tab.link",
                    tr("newws.tab_github"),
                    active == SourceTab::Github,
                    github_icon(active == SourceTab::Github),
                    SourceTab::Github,
                ))
                .child(tab(
                    "newws.tab.branch",
                    tr("newws.tab_branch"),
                    active == SourceTab::Branch,
                    icon(AppIcon::GitBranch, active == SourceTab::Branch),
                    SourceTab::Branch,
                ))
                .child(tab(
                    "newws.tab.name",
                    tr("newws.tab_name"),
                    name_on,
                    name_glyph,
                    SourceTab::Name,
                )),
        )
        .child(hairline(
            over(
                crate::view::theme::wash(t().border, (f32::from(t().border.a) * 0.4).round() as u8),
                t().dialog_surface,
            ),
            1.0,
        ))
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
    let mut button = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .checked(checked)
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .radius(RADIUS_SM)
        .fill(if checked {
            over(
                crate::view::theme::wash(t().primary, 34),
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
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .build(
            row()
                .size(
                    Size::Fixed(text_width_px(label, FS_BODY, false) + 1.0 + 8.0 + 14.0 + 8.0),
                    Size::Fixed(h),
                )
                .padding(edges(0.0, 0.0, 8.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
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
                        ICON_MD,
                        if strong || hovered {
                            fg_text()
                        } else {
                            muted()
                        },
                    )
                    .key(format!("{key}.chev"))
                    .rotate_eased(if open {
                        std::f32::consts::PI
                    } else {
                        0.0
                    }),
                ),
            press,
        )
        .hover_wash(state)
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

/// The other projects that can join the task, with the branch and folder each would get.
fn also_section(state: &State, view: &NewWorkspaceView, inner: f32, stack: &mut Stack) {
    let chosen = view.also.iter().filter(|project| project.selected).count();
    let mut label = tr("task.dialog.toggle");
    if chosen > 0 {
        label = format!("{label} ({chosen})");
    }
    let label = fit_text(&label, FS_BODY, inner - 40.0, false);
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(40.0))
            .align(Align::Center)
            .child(disclosure(
                state,
                "newws.also",
                &label,
                view.also_open,
                FIELD_H,
                chosen > 0,
                |s: &mut State| s.new_workspace_toggle_also_list(),
            )),
        40.0,
    );
    if !view.also_open {
        return;
    }
    let note = |stack: &mut Stack, text: &str| {
        for line in wrap_to_width(text, FS_TINY, inner, false) {
            stack.push(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(16.0))
                    .child(fixed_label(&line, FS_TINY, muted(), 16.0)),
                16.0,
            );
        }
    };
    note(stack, &tr("task.dialog.hint"));
    stack.gap(4.0);
    for (index, project) in view.also.iter().enumerate() {
        let root = project.root.clone();
        let text_w = (inner - 16.0 - 10.0 - 4.0).max(40.0);
        let name = fit_text(&project.name, FS_BODY, text_w, false);
        let detail = fit_text(&project.detail, FS_TINY, text_w, false);
        let body = row()
            .key(format!("newws.also.{index}.row"))
            .checked(project.selected)
            .size(Size::Grow(1.0), Size::Fixed(ALSO_ROW_H))
            .gap(10.0)
            .align(Align::Center)
            .child(checkbox(project.selected, !project.git))
            .child(
                col()
                    .size(Size::Fixed(text_w), Size::Fixed(34.0))
                    .child(fixed_label(
                        &name,
                        FS_BODY,
                        if project.git { fg_text() } else { dim() },
                        18.0,
                    ))
                    .child(fixed_label(
                        &detail,
                        FS_TINY,
                        if project.failed && project.git {
                            red()
                        } else {
                            dim()
                        },
                        16.0,
                    )),
            );
        stack.push(
            crate::view::widgets::press::Pressable::new(
                format!("newws.also.{index}"),
                project.name.clone(),
            )
            .enabled(project.git)
            .build(body, move |s: &mut State| {
                s.new_workspace_toggle_also(&root);
            }),
            ALSO_ROW_H,
        );
    }
    if !state.remote_hosts().is_empty() {
        note(stack, &tr("task.dialog.remote"));
    }
}

/// The primary action: label plus the submit chord keycap (`ButtonKeyHint`).
fn create_button(state: &State, enabled: bool, others: usize) -> El {
    let label = if others == 0 {
        tr("newws.create")
    } else {
        tr_args("task.dialog.create", &[("n", Arg::Usize(others + 1))])
    };
    let mac = cfg!(target_os = "macos");
    let hovered = is_hovered(state, "newws.create") && enabled;
    let text_w = text_width_px(&label, FS_SMALL, true);
    let hint_w = if mac { 36.0 } else { 44.0 };
    let width = (text_w + hint_w + 12.0 + 24.0).ceil();
    let fill = if hovered {
        over(
            crate::view::theme::wash(t().primary, 230),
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
            crate::view::theme::wash(c, (f32::from(c.a) * 0.5) as u8)
        }
    };
    // `ButtonKeyHint`: the modifier and the return key, muted on the button.
    let hint_color = fade(crate::view::theme::wash(fore, 150));
    let hint = if mac {
        row()
            .size(Size::Fixed(hint_w), Size::Fixed(16.0))
            .gap(3.0)
            .justify(Justify::Center)
            .align(Align::Center)
            .child(El::text("⌘", FS_TINY, hint_color).size(Size::Fixed(12.0), Size::Fixed(16.0)))
            .child(El::icon(
                include_str!("../../../../../assets/icons/corner-down-left.svg"),
                ICON_MD,
                hint_color,
            ))
    } else {
        row()
            .size(Size::Fixed(hint_w), Size::Fixed(16.0))
            .gap(4.0)
            .align(Align::Center)
            .child(El::text("Ctrl", FS_TINY, hint_color).size(Size::Fixed(22.0), Size::Fixed(16.0)))
            .child(El::icon(
                include_str!("../../../../../assets/icons/corner-down-left.svg"),
                ICON_MD,
                hint_color,
            ))
    };
    let mut button = crate::view::widgets::press::Pressable::new("newws.create", label.clone())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .radius(RADIUS_MD)
        .fill(fade(fill))
        .center()
        .gap(12.0)
        .child(
            El::text(label.clone(), FS_SMALL, fade(fore))
                .medium()
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(16.0)),
        )
        .child(hint);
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
    // 24px padding plus the 1px border.
    let inner = panel_w - 2.0 * (NEW_PAD + 1.0);
    if view.creating {
        return new_workspace_creating(state, view, panel_w, inner, width, height);
    }
    let mut stack = Stack::new();
    let mut fields: Vec<(&'static str, f32, f32, f32)> = Vec::new();

    stack.push(title_row(inner), TITLE_ROW_H);

    // Project and where it runs.
    let col_w = ((inner - 12.0) / 2.0).floor();
    // The label lines are 24px tall (the icon button's pointer target) around the 20px lines.
    stack.at(73.0);
    stack.push(
        row()
            .size(Size::Fixed(inner), Size::Fixed(24.0))
            .gap(12.0)
            .child(
                row()
                    .size(Size::Fixed(col_w), Size::Fixed(24.0))
                    .child(label_row_with(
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
                    )),
            )
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(24.0))
                    .child(label_row_with(&tr("newws.run_on"), false, 24.0, None)),
            ),
        24.0,
    );
    stack.at(99.5);
    stack.push(
        row()
            .size(Size::Fixed(inner), Size::Fixed(FIELD_H))
            .gap(12.0)
            .child(repo_select(state, view, col_w))
            .child(run_target_select(state)),
        FIELD_H,
    );

    // Create from: label row with the base-branch chip, source tabs over the field.
    stack.at(151.5);
    stack.push(
        label_row_h(&tr("newws.create_from"), 24.0, Some(base_chip(state, view))),
        24.0,
    );
    stack.at(182.5);
    stack.push(source_tabs(state, view.tab), TABS_H);
    stack.at(215.5);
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
        .child(El::icon(LINK, ICON_MD, muted()))
        .child(field_text_sized(
            state,
            "newws.link",
            &tr("newws.link_placeholder"),
            focused,
            text_w,
            INPUT_FS,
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
    } else if view.tab == SourceTab::Branch {
        let text = if view.base.is_empty() {
            tr("newws.base_default")
        } else {
            view.base.text()
        };
        let hint = (view.branch_count > 1).then(|| {
            tr_args(
                "newws.base_count",
                &[("count", Arg::Usize(view.branch_count))],
            )
        });
        let mut body = control(
            "newws.branch_pick",
            &tr("newws.tab_branch"),
            false,
            |s: &mut State| s.new_workspace_cycle_base(1),
        )
        .child(El::icon(icons::svg(AppIcon::GitBranch), ICON_MD, muted()))
        .child(fixed_label(
            &fit_text(&text, FS_BODY, inner - 100.0, false),
            FS_BODY,
            fg_text(),
            18.0,
        ))
        .child(spacer());
        if let Some(hint) = hint {
            body = body.child(fixed_label(&hint, FS_TINY, dim(), 16.0));
        }
        stack.push(body, FIELD_H);
    } else {
        let focused = view.focus == CreateField::Name;
        let text_w = (inner - 2.0 - 24.0 - 14.0 - 8.0 - 22.0).max(60.0);
        let placeholder = if view.tab == SourceTab::Smart {
            tr("newws.smart_placeholder")
        } else {
            tr("newws.name_placeholder")
        };
        let body = control("newws.name", &tr("newws.name"), focused, |s: &mut State| {
            s.new_workspace_focus(CreateField::Name);
        })
        .child(El::icon(SEARCH, ICON_MD, muted()))
        .child(field_text(
            state,
            "newws.name",
            &placeholder,
            focused,
            text_w,
        ))
        .child(spacer())
        .child(El::icon(SMILE, ICON_MD, muted()));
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

    // Agent: a blank terminal, or an agent with its first prompt.
    let agent_top = stack.y.max(273.5);
    stack.at(agent_top - 2.0);
    stack.push(
        label_row_with(
            &tr("newws.agent"),
            true,
            24.0,
            Some(icon_button(
                state,
                "newws.agent_settings",
                &tr("newws.agent_settings"),
                SLIDERS,
                |s: &mut State| s.new_workspace_open_agent_settings(),
            )),
        ),
        24.0,
    );
    stack.at(agent_top + 22.0);
    let chosen = match (&view.agent_cli, view.agent_on) {
        (_, false) => WorkspaceAgent::Blank,
        (Some(id), true) => WorkspaceAgent::Cli(id.clone()),
        (None, true) => WorkspaceAgent::Chat,
    };
    let agent_label = view
        .agent_choices
        .iter()
        .find(|(choice, _)| *choice == chosen)
        .map_or_else(|| tr("newws.agent_chat"), |(_, label)| label.clone());
    stack.push(
        control("newws.agent", &tr("newws.agent"), false, |s: &mut State| {
            s.new_workspace_toggle_agent_menu();
        })
        .hover_wash(state)
        .child(fixed_label(
            &fit_text(&agent_label, FS_BODY + 1.0, inner - 60.0, false),
            FS_BODY + 1.0,
            fg_text(),
            20.0,
        ))
        .child(spacer())
        .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted())),
        FIELD_H,
    );
    if view.agent_menu {
        for (index, (choice, label)) in view.agent_choices.iter().enumerate() {
            stack.gap(2.0);
            let picked = choice.clone();
            stack.push(
                control(
                    &format!("newws.agent.{index}"),
                    label,
                    *choice == chosen,
                    move |s: &mut State| s.new_workspace_pick_agent(picked.clone()),
                )
                .hover_wash(state)
                .child(fixed_label(
                    &fit_text(label, FS_BODY, inner - 24.0, false),
                    FS_BODY,
                    fg_text(),
                    20.0,
                )),
                FIELD_H,
            );
        }
    }
    if view.agent_on {
        stack.gap(8.0);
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
            .child(field_text_sized(
                state,
                "newws.prompt",
                &tr("newws.prompt_placeholder"),
                prompt_focus,
                prompt_w,
                INPUT_FS,
            )),
            FIELD_H,
        );
        fields.push(("newws.prompt", prompt_y, 1.0 + 12.0, prompt_w));
    }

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
        // The branch the worktree gets (editable), then where the folder goes.
        let branch_focus = view.focus == CreateField::Branch;
        let branch_w = (inner - KEY_W - 8.0).max(40.0);
        let value = row()
            .size(Size::Grow(1.0), Size::Fixed(ROW_H))
            .align(Align::Center)
            .child(field_text(
                state,
                "newws.branch",
                &tr("newws.branch_auto"),
                branch_focus,
                branch_w,
            ));
        let branch_row = row()
            .key("newws.branch.row")
            .size(Size::Grow(1.0), Size::Fixed(ROW_H))
            .align(Align::Center)
            .child(
                crate::view::widgets::press::Pressable::new("newws.branch", tr("newws.branch"))
                    .build(
                        row()
                            .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                            .align(Align::Center)
                            .child(fixed_label(
                                &tr("newws.branch"),
                                FS_BODY,
                                if branch_focus { fg_text() } else { muted() },
                                18.0,
                            )),
                        |s: &mut State| s.new_workspace_focus(CreateField::Branch),
                    ),
            )
            .child(value);
        let branch_y = stack.push(branch_row, ROW_H);
        fields.push(("newws.branch", branch_y, KEY_W, branch_w));
        if !view.destination.is_empty() && !view.name.is_empty() {
            let destination = fit_text(&view.destination, FS_TINY, inner - KEY_W, false);
            stack.push(
                property_row("", fixed_label(&destination, FS_TINY, dim(), 16.0)),
                20.0,
            );
        }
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
                crate::view::widgets::press::Pressable::new("newws.base", tr("newws.base")).build(
                    row()
                        .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                        .align(Align::Center)
                        .child(fixed_label(
                            &tr("newws.base"),
                            FS_BODY,
                            if base_focus { fg_text() } else { muted() },
                            18.0,
                        )),
                    |s: &mut State| s.new_workspace_focus(CreateField::Base),
                ),
            )
            .child(value);
        let base_y = stack.push(base_row, ROW_H);
        fields.push(("newws.base", base_y, KEY_W, base_w));
        if let Some(count) = view.base_behind {
            let text = tr_args("review_loop.create.behind", &[("count", Arg::Usize(count))]);
            let text = fit_text(&text, FS_TINY, inner - KEY_W, false);
            stack.push(
                row()
                    .key("newws.base.behind")
                    .size(Size::Grow(1.0), Size::Fixed(18.0))
                    .padding(edges(KEY_W, 0.0, 0.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label(&text, FS_TINY, yellow(), 16.0)),
                18.0,
            );
        }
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
                    crate::view::widgets::press::Pressable::new(
                        "newws.queue",
                        tr("newws.queue_label"),
                    )
                    .build(
                        row()
                            .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                            .align(Align::Center)
                            .child(fixed_label(
                                &fit_text(&tr("newws.queue_label"), FS_BODY, KEY_W - 8.0, false),
                                FS_BODY,
                                if queue_focus { fg_text() } else { muted() },
                                18.0,
                            )),
                        |s: &mut State| s.new_workspace_focus(CreateField::Queue),
                    ),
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
            let sparse_row = crate::view::widgets::press::Pressable::new(
                "newws.sparse",
                tr("newws.sparse_preset"),
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                    .align(Align::Center)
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
                    .child(fixed_label(&preset, FS_BODY, dim(), 18.0)),
                |s: &mut State| {
                    s.new_workspace_focus(CreateField::Sparse);
                    s.new_workspace_cycle_sparse(1);
                },
            );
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
    if !view.also.is_empty() {
        also_section(state, view, inner, &mut stack);
    }
    stack.gap(if view.advanced_open { 15.0 } else { 16.0 });
    if let Some(message) = view.error.as_deref() {
        let (block, h) = error_block(message, inner);
        stack.push(block, h);
        stack.gap(12.0);
    }
    // Footer: the `Create more` switch and the primary Create.
    let can_create = view.problem.is_none();
    let footer_top = if view.advanced_open || !view.also.is_empty() {
        stack.y + 16.0
    } else {
        405.5
    };
    stack.at(footer_top);
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
            .gap(12.0)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(110.0), Size::Fixed(24.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(switch_control(
                        state,
                        "newws.create_more",
                        &tr("newws.create_more"),
                        view.create_more,
                        |s: &mut State, _on| s.new_workspace_toggle_create_more(),
                    ))
                    .child(fixed_label(
                        &tr("newws.create_more"),
                        FS_SMALL,
                        muted(),
                        16.0,
                    )),
            )
            .child(spacer())
            .child(create_button(
                state,
                can_create,
                view.also.iter().filter(|project| project.selected).count(),
            )),
        BUTTON_H,
    );
    let panel_h = stack.y + NEW_PAD - 0.5;
    let mut panel = dialog_surface("newws.panel")
        .padding(Edges::all(NEW_PAD + 1.0))
        .gap(0.0);
    for (block, _) in stack.blocks {
        panel = panel.child(block);
    }
    // `absolute` offsets measure from the content box, 25px inside the panel's corner.
    panel = panel.child(close_button(state).absolute(panel_w - 64.0, -15.5));
    let Fitted {
        panel,
        panel_h,
        offset,
    } = fit_panel(state, "newws", panel, panel_w, panel_h, height, (1, 1));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    for (key, y, dx, w) in fields {
        state.report_field_box(
            key,
            FieldBox {
                x: left + NEW_PAD + 1.0 + dx,
                y: top + y - offset + (FIELD_H - 18.0) / 2.0,
                w,
                h: 18.0,
                font: if matches!(key, "newws.link" | "newws.name" | "newws.prompt") {
                    INPUT_FS
                } else {
                    FS_BODY
                },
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
