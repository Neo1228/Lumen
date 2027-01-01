//! The `Worktrees from other tools` sub-page.

use crate::state::SettingsField;
use crate::state::worktree_sources::BUILT_IN;
use crate::theme_tokens::HAIRLINE;
use crate::view::prelude::*;
use crate::view::settings::fields::{outline_button, text_field_sized};
use crate::view::settings::general_sub::{
    BUTTON_H, INPUT_H, hint_block, hint_lines, hint_lines_for_error, icon_only_button, source_row,
};
use crate::view::settings::glyphs;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker, settings_group_marker_desc,
};
use crate::view::text::text_width_px;
use crate::view::theme::{
    FS_BODY, LINE_H_BODY, RADIUS_MD, SPACE_LG, SPACE_MD, divider, edges, fg_text, muted,
};
use crate::view::widgets::{blank, fixed_label_medium, is_hovered, switch_control_with};

pub(super) fn worktree_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let width = cols.content_w;
    let box_w = width;
    let inner_w = box_w - 2.0;
    let visibility = state.worktree_visibility();
    let mut entries: Vec<El> = Vec::new();
    for source in BUILT_IN {
        let on = visibility.built_in_shown(source.id);
        let id = source.id;
        let switch = switch_control_with(
            state,
            &format!("{kp}settings.worktrees.built-in.{id}"),
            source.label,
            on,
            move |s: &mut State, on| s.set_worktree_built_in_shown(id, on),
        );
        entries.push(source_row(
            source.label,
            &format!("{}/*", source.folder),
            true,
            inner_w,
            vec![switch],
        ));
    }
    for custom in &visibility.custom {
        let id = custom.id.clone();
        let remove_id = id.clone();
        let switch = switch_control_with(
            state,
            &format!("{kp}settings.worktrees.custom.{id}"),
            &custom.root,
            custom.shown,
            move |s: &mut State, on| s.set_worktree_custom_shown(&id, on),
        );
        let remove = icon_only_button(
            state,
            format!("{kp}settings.worktrees.remove.{}", custom.id),
            &tr("Remove folder"),
            glyphs::TRASH,
            true,
            move |s: &mut State| s.remove_worktree_source(&remove_id),
        );
        entries.push(source_row(
            &custom.root,
            &format!("{}/*", custom.root.trim_end_matches('/')),
            true,
            inner_w,
            vec![remove, switch],
        ));
    }
    let other = switch_control_with(
        state,
        &format!("{kp}settings.worktrees.other"),
        &tr("Other locations"),
        visibility.other_shown,
        |s: &mut State, on| s.set_worktree_other_shown(on),
    );
    entries.push(source_row(
        &tr("Other locations"),
        &tr("Outside listed sources"),
        false,
        inner_w,
        vec![other],
    ));
    let mut list = col()
        .size(Size::Fixed(box_w), Size::Fixed(0.0))
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip();
    let mut list_h = 2.0;
    for (index, entry) in entries.into_iter().enumerate() {
        if index > 0 {
            list = list.child(crate::view::widgets::hairline(divider(), 1.0));
            list_h += 1.0;
        }
        if let Size::Fixed(h) = entry.style.height {
            list_h += h;
        }
        list = list.child(entry);
    }
    let add_label = tr("Add folder…");
    let add_w = (text_width_px(&add_label, TITLE_FS_PX, true) + 24.0).ceil();
    let add_key = format!("{kp}settings.worktrees.add");
    let add_hover = is_hovered(state, &add_key);
    list = list.child(
        row()
            .size(Size::Fixed(inner_w), Size::Fixed(BUTTON_H))
            .child(
                crate::view::widgets::press::Pressable::new(add_key, add_label.clone())
                    .rest(if add_hover {
                        crate::view::widgets::ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(Size::Fixed(add_w), Size::Fixed(BUTTON_H))
                            .radius(RADIUS_MD)
                            .padding(Edges::xy(SPACE_LG, 0.0))
                            .align(Align::Center)
                            .child(fixed_label_medium(
                                &add_label,
                                TITLE_FS_PX,
                                fg_text(),
                                LINE_H_BODY,
                            )),
                        |s: &mut State| s.pick_settings_folder(SettingsField::WorktreeRoot),
                    ),
            ),
    );
    list_h += BUTTON_H;
    let mut extra: Vec<El> = Vec::new();
    let mut extra_h = 0.0;
    if !state.folder_chooser_available() {
        // No native chooser here: type the folder instead.
        let add_btn_label = tr("Add");
        let add_btn_w = (text_width_px(&add_btn_label, TITLE_FS_PX, true) + 32.0).ceil();
        extra.push(
            row()
                .size(Size::Fixed(width), Size::Fixed(INPUT_H))
                .gap(SPACE_MD)
                .child(text_field_sized(
                    state,
                    kp,
                    SettingsField::WorktreeRoot,
                    "/absolute/folder",
                    width - add_btn_w - 8.0,
                    INPUT_H,
                    FS_BODY,
                ))
                .child(
                    outline_button(
                        state,
                        &add_btn_label,
                        &format!("{kp}settings.worktrees.add-typed"),
                        add_btn_w,
                    )
                    .on_press(|s: &mut State| s.add_worktree_source_from_field()),
                ),
        );
        extra_h += 8.0 + INPUT_H;
    }
    let error = state
        .settings_ui()
        .pages_error()
        .map(|text| hint_lines_for_error(text, width));
    if let Some(lines) = &error {
        extra.push(hint_block(lines, t().danger, width));
        extra_h += 8.0 + lines.len() as f32 * DESC_LINE_H_PX;
    }
    let intro =
        tr("The sidebar lists the worktrees of every source that is on, also ones added later.");
    let intro_lines = hint_lines(&intro, width);
    let height = SPACE_LG
        + TITLE_LINE_H_PX
        + intro_lines.len() as f32 * DESC_LINE_H_PX
        + 8.0
        + list_h
        + extra_h
        + 12.0;
    let mut block = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, SPACE_LG, 0.0, SPACE_LG))
        .child(fixed_label_medium(
            &tr("Sources"),
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ))
        .child(hint_block(&intro_lines, muted(), width))
        .child(blank(8.0))
        .child(list.size(Size::Fixed(box_w), Size::Fixed(list_h)));
    for item in extra {
        block = block.child(blank(8.0)).child(item);
    }
    let mut out = vec![
        settings_group_marker(""),
        anchored(state, kp, "external-worktrees", block),
    ];
    let hidden = state.hidden_worktrees();
    if !hidden.is_empty() {
        out.push(settings_group_marker_desc(
            "Hidden worktrees",
            "Worktrees hidden from the sidebar. Show one to bring it back.",
        ));
        for (index, item) in hidden.iter().enumerate().take(50) {
            let path = item.path.clone();
            let name = if item.branch.is_empty() {
                std::path::Path::new(&item.path)
                    .file_name()
                    .map_or_else(|| item.path.clone(), |n| n.to_string_lossy().into_owned())
            } else {
                item.branch.clone()
            };
            let show = outline_button(
                state,
                &tr("Show"),
                &format!("{kp}settings.worktrees.show.{index}"),
                64.0,
            )
            .on_press(move |s: &mut State| s.show_hidden_worktree_source(&path));
            out.push(source_row(
                &name,
                &format!("{} · {}", item.source, item.path),
                false,
                width,
                vec![show],
            ));
        }
    }
    out
}
