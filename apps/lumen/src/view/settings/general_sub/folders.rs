//! The `Workspace folder` sub-page.

use crate::icons::{self, AppIcon};
use crate::state::SettingsField;
use crate::view::prelude::*;
use crate::view::settings::fields::text_field_sized;
use crate::view::settings::general_sub::{
    BUTTON_H, INPUT_H, PAD_Y, hint_block, hint_lines, hint_lines_for_error,
};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::DESC_FS_PX;
use crate::view::settings::metrics::{TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker, settings_switch_row,
};
use crate::view::text::text_width_px;
use crate::view::theme::{FS_BODY, ICON_MD, SPACE_MD, edges, fg_text, muted, reading_height};
use crate::view::widgets::fixed_label_medium;

/// An outline button with a leading icon and a label (`Browse`).
fn icon_text_button(
    state: &State,
    key: String,
    svg: &'static str,
    label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let label_w = text_width_px(label, TITLE_FS_PX, true) + 1.0;
    let width = (2.0 + 20.0 + 14.0 + 6.0 + label_w).ceil();
    let spec = ButtonSpec::new(&key, label)
        .variant(ButtonVariant::Control)
        .height(BUTTON_H)
        .width(width)
        .font(TITLE_FS_PX);
    let spec = spec.svg(svg).icon_size(ICON_MD);
    (Button::new(spec).on_press(on_press).build(state), width)
}

pub(super) fn folder_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let width = cols.content_w;
    let browse_label = tr("Browse");
    let (browse, browse_w) = icon_text_button(
        state,
        format!("{kp}settings.workspace.browse"),
        icons::svg(AppIcon::FolderOpen),
        &browse_label,
        |s: &mut State| s.pick_settings_folder(SettingsField::WorkspaceDir),
    );
    let field_w = (width - browse_w - 8.0).max(120.0);
    let hint = tr(
        "Where new worktrees go. A path such as .lumen/worktrees is taken inside each project, a full path is one folder for all. When empty, they go next to the repository.",
    );
    let hint_lines = hint_lines(&hint, width);
    let error = state
        .settings_ui()
        .pages_error()
        .map(|text| hint_lines_for_error(text, width));
    let mut height = PAD_Y * 2.0
        + TITLE_LINE_H_PX
        + 8.0
        + INPUT_H
        + 8.0
        + reading_height(DESC_FS_PX, hint_lines.len());
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, PAD_Y, 0.0, PAD_Y))
        .gap(SPACE_MD)
        .child(fixed_label_medium(
            &tr("Workspace directory"),
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ))
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(INPUT_H))
                .gap(SPACE_MD)
                .child(text_field_sized(
                    state,
                    kp,
                    SettingsField::WorkspaceDir,
                    "Next to the repository",
                    field_w,
                    INPUT_H,
                    FS_BODY,
                ))
                .child(browse),
        )
        .child(hint_block(&hint_lines, muted(), width));
    if let Some(lines) = error {
        let extra = 4.0 + reading_height(DESC_FS_PX, lines.len());
        height += extra;
        block = block
            .size(Size::Grow(1.0), Size::Fixed(height))
            .child(hint_block(&lines, t().danger, width));
    }
    let nest_on = state.nest_workspaces();
    vec![
        settings_group_marker(""),
        anchored(state, kp, "workspace-folder", block),
        anchored(
            state,
            kp,
            "workspace-nesting",
            settings_switch_row(
                state,
                cols,
                "Folder per project",
                "Create workspaces inside a repo-named subfolder (an absolute folder only).",
                nest_on,
                &format!("{kp}settings.workspace.nest"),
                State::set_nest_workspaces,
            ),
        ),
    ]
}
