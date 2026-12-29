//! The new-workspace dialog: a stacked-label form (`NewWorkspaceComposerCard`). Project select,
//! `Create from` source tabs over the name or issue/PR field, the prompt, then a collapsible
//! `Advanced` list of property rows (branch, base branch, run setup, `More options`) and a footer
//! with Cancel and Create.

use crate::icons::{self, AppIcon};
use crate::state::{CreateField, FieldBox, NewWorkspaceView, SourceTab, WorkspaceAgent};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_MD, SPACE_XL, SPACE_XS};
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
use lumen_i18n::Arg;

mod dialog;
mod header;
mod options;
mod sources;
pub(super) use dialog::new_workspace_dialog;
use header::{TITLE_ROW_H, close_button, title_row};
use options::{also_section, create_button, disclosure, property_row, rule, setup_detail};
use sources::{field_action, source_tabs};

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

/// `Create from [Optional]` with a trailing control that is taller than a label line.
fn label_row_h(label: &str, height: f32, trailing: Option<El>) -> El {
    label_row_with(label, true, height, trailing)
}

fn label_row_with(label: &str, optional: bool, height: f32, trailing: Option<El>) -> El {
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .gap(SPACE_XS)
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
        .padding(Edges::xy(SPACE_XL, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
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
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_XS)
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
