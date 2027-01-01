//! The options and the create button.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XS};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, ROW_DETAIL_H,
    TEXT_PAIR_H, edges, red,
};

/// One `PROPERTY_ROW`: 107px key, then the value, below a 1px rule.
pub(super) fn property_row(key: &str, value: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(KEY_W), Size::Fixed(LINE_H_BODY))
                .align(Align::Center)
                .child(fixed_label(key, FS_BODY, muted(), LINE_H_BODY)),
        )
        .child(value)
}

pub(super) fn rule() -> El {
    hairline(over(t().border, t().surface_raised), 1.0)
}

/// `Advanced ^` / `More options v` disclosure row.
pub(super) fn disclosure(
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
                .padding(edges(0.0, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .gap(SPACE_MD)
                .child(fixed_label_medium(
                    label,
                    FS_BODY,
                    if strong || hovered {
                        fg_text()
                    } else {
                        muted()
                    },
                    LINE_H_BODY,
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

pub(super) fn setup_detail(view: &NewWorkspaceView) -> (String, bool) {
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
pub(super) fn also_section(state: &State, view: &NewWorkspaceView, inner: f32, stack: &mut Stack) {
    let chosen = view.also.iter().filter(|project| project.selected).count();
    let mut label = tr("task.dialog.toggle");
    if chosen > 0 {
        label = format!("{label} ({chosen})");
    }
    let label = fit_text(&label, FS_BODY, inner - 40.0, false);
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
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
        for line in wrap_to_width(text, FS_CAPTION, inner, false) {
            stack.push(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .child(fixed_label(&line, FS_CAPTION, muted(), LINE_H_SMALL)),
                16.0,
            );
        }
    };
    note(stack, &tr("task.dialog.hint"));
    stack.gap(SPACE_XS);
    for (index, project) in view.also.iter().enumerate() {
        let root = project.root.clone();
        let text_w = (inner - 16.0 - 10.0 - 4.0).max(40.0);
        let name = fit_text(&project.name, FS_BODY, text_w, false);
        let detail = fit_text(&project.detail, FS_CAPTION, text_w, false);
        let body = row()
            .key(format!("newws.also.{index}.row"))
            .checked(project.selected)
            .size(Size::Grow(1.0), Size::Fixed(ALSO_ROW_H))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(checkbox(project.selected, !project.git))
            .child(
                col()
                    .size(Size::Fixed(text_w), Size::Fixed(TEXT_PAIR_H))
                    .child(fixed_label(
                        &name,
                        FS_BODY,
                        if project.git { fg_text() } else { dim() },
                        LINE_H_BODY,
                    ))
                    .child(fixed_label(
                        &detail,
                        FS_CAPTION,
                        if project.failed && project.git {
                            red()
                        } else {
                            dim()
                        },
                        LINE_H_SMALL,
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

/// The primary action: label plus the submit chord keycap.
pub(super) fn create_button(state: &State, enabled: bool, others: usize) -> El {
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
            crate::view::theme::wash(t().accent, 230),
            t().surface_raised,
        )
    } else {
        t().accent
    };
    let fore = t().on_accent;
    let fade = |c: Color| {
        if enabled {
            c
        } else {
            crate::view::theme::wash(c, (f32::from(c.a) * 0.5) as u8)
        }
    };
    // The modifier and the return key, muted on the button.
    let hint_color = fade(crate::view::theme::wash(fore, 150));
    let hint = if mac {
        row()
            .size(Size::Fixed(hint_w), Size::Fixed(LINE_H_SMALL))
            .gap(SPACE_XS)
            .justify(Justify::Center)
            .align(Align::Center)
            .child(
                El::text("⌘", FS_CAPTION, hint_color)
                    .size(Size::Fixed(12.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::icon(
                include_str!("../../../../../../assets/icons/corner-down-left.svg"),
                ICON_MD,
                hint_color,
            ))
    } else {
        row()
            .size(Size::Fixed(hint_w), Size::Fixed(LINE_H_SMALL))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(
                El::text("Ctrl", FS_CAPTION, hint_color)
                    .size(Size::Fixed(22.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::icon(
                include_str!("../../../../../../assets/icons/corner-down-left.svg"),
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
        .gap(SPACE_LG)
        .child(
            El::text(label, FS_SMALL, fade(fore))
                .medium()
                .size(Size::Fixed(text_w + 1.0), Size::Fixed(LINE_H_SMALL)),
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
