//! The install, import and share dialogs.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD,
    SPACE_MD, SPACE_XS, dim, edges, fg_text, muted, yellow,
};

/// Title and one-line description at the top of the install and share dialogs.
pub(super) const INSTALL_HEAD_H: f32 = DIALOG_TITLE_LINE + SPACE_XS + LINE_H_SMALL;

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

/// The title line of a skills dialog: the type size every dialog of the app uses.
pub(super) fn dialog_title(title: &str, width: f32) -> El {
    fixed_label_semibold(
        &fit_text(title, DIALOG_TITLE_PX, width, true),
        DIALOG_TITLE_PX,
        fg_text(),
        DIALOG_TITLE_LINE,
    )
}

/// Two or three lines that belong together, spaced closer than the dialog's blocks.
pub(super) fn dialog_block(width: f32, height: f32) -> El {
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(SPACE_XS)
}

pub(super) fn install_dialog(state: &State, width: f32, height: f32) -> El {
    if let Some(preview) = state.skills_import_preview() {
        return import_preview_dialog(state, preview, width, height);
    }
    let dialog_w = 480.0_f32.min(width - 48.0);
    let inner = dialog_w - 2.0 * DIALOG_PAD - 2.0;
    let error = state
        .skills_import_error()
        .map(|message| crate::view::shell::dialogs::nav_error(message, inner));
    let dialog_h = 196.0 + error.as_ref().map_or(0.0, |(_, h)| h + DIALOG_GAP);
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let fetching = state.skills_import_fetching();
    let confirm = tr(if fetching {
        "plugins.gallery.installing"
    } else {
        "skills.install_confirm"
    });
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
            height: LINE_H_BODY,
        },
        // Border and padding, then the heading block, the block gap and the field inset.
        Some((
            left + 1.0 + DIALOG_PAD + 10.0,
            top + 1.0 + DIALOG_PAD + INSTALL_HEAD_H + DIALOG_GAP + 8.0,
        )),
    );
    let field = crate::view::widgets::press::Pressable::new(field_key, placeholder)
        .frame(row())
        .role("text")
        .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
        .fill(t().surface)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
        .child(body);
    let panel = dialog_surface("skills.install.dialog")
        .role("dialog")
        .label(tr("skills.install_title"))
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
        .child(
            dialog_block(inner, INSTALL_HEAD_H)
                .child(dialog_title(&tr("skills.install_title"), inner))
                .child(fixed_label(
                    &fit_text(&tr("skills.install_detail"), FS_SMALL, inner, false),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        )
        .child(dialog_block(inner, 56.0).child(field).child(fixed_label(
            &fit_text(&tr("skills.install_hint"), FS_CAPTION, inner, false),
            FS_CAPTION,
            dim(),
            LINE_H_SMALL,
        )))
        .children(error.map(|(line, _)| line))
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                .gap(SPACE_MD)
                .justify(Justify::End)
                .align(Align::Center)
                .child(footer_button(
                    state,
                    "skills.install.cancel",
                    &tr("skills.install_cancel"),
                    ButtonVariant::Outline,
                    true,
                    |s: &mut State| s.skills_install_close(),
                ))
                .child(footer_button(
                    state,
                    "skills.install.confirm",
                    &confirm,
                    ButtonVariant::Primary,
                    !fetching,
                    |s: &mut State| s.skills_install_submit(),
                )),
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

pub(super) fn import_preview_dialog(
    state: &State,
    preview: &crate::state::SkillImportPreview,
    width: f32,
    height: f32,
) -> El {
    const WARNINGS_SHOWN: usize = 5;
    let dialog_w = 600.0_f32.min(width - 48.0);
    let inner = dialog_w - 2.0 * DIALOG_PAD - 2.0;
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
    let warnings_h = warnings.len() as f32 * (LINE_H_SMALL + SPACE_XS);
    let dialog_h = (440.0 + warnings_h).min(height - 32.0);
    // Border, padding, title, footer and the two block gaps frame the review text.
    let content_h =
        dialog_h - (2.0 + 2.0 * DIALOG_PAD + DIALOG_TITLE_LINE + 32.0 + 2.0 * DIALOG_GAP);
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
    let mut files = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(7.0 * LINE_H_SMALL + 6.0 * SPACE_XS),
        )
        .gap(SPACE_XS);
    for file in preview.files.iter().take(6) {
        let flag = if file.executable {
            tr("skills.import_flag_executable")
        } else if file.script {
            tr("skills.import_flag_script")
        } else {
            String::new()
        };
        files = files.child(fixed_label(
            &fit_text(&format!("{}{flag}", file.path), FS_CAPTION, inner, false),
            FS_CAPTION,
            if file.executable || file.script {
                yellow()
            } else {
                muted()
            },
            LINE_H_SMALL,
        ));
    }
    if preview.files.len() > 6 {
        files = files.child(fixed_label(
            &tr_args(
                "skills.import_more",
                &[("n", Arg::Usize(preview.files.len() - 6))],
            ),
            FS_CAPTION,
            dim(),
            LINE_H_SMALL,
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
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
        .child(dialog_title(&title, inner));
    let content = dialog_block(inner, content_h.max(0.0))
        .clip()
        .child(fixed_label(
            &fit_text(&source, FS_CAPTION, inner, false),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(
            &fit_text(
                &format!("{}: {}", tr("skills.import_freshness"), freshness),
                FS_CAPTION,
                inner,
                false,
            ),
            FS_CAPTION,
            dim(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(
            &fit_text(&scripts, FS_CAPTION, inner, false),
            FS_CAPTION,
            yellow(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(
            &fit_text(&executables, FS_CAPTION, inner, false),
            FS_CAPTION,
            yellow(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(
            &fit_text(&secrets, FS_CAPTION, inner, false),
            FS_CAPTION,
            yellow(),
            LINE_H_SMALL,
        ))
        .child(fixed_label(
            &fit_text(&attention, FS_SMALL, inner, false),
            FS_SMALL,
            if replaced.is_empty() {
                muted()
            } else {
                yellow()
            },
            LINE_H_SMALL,
        ))
        .children(warnings.iter().map(|text| {
            fixed_label(
                &fit_text(text, FS_CAPTION, inner, false),
                FS_CAPTION,
                yellow(),
                LINE_H_SMALL,
            )
        }))
        .child(files);
    let panel = panel.child(content).child(
        row()
            .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
            .gap(SPACE_MD)
            .justify(Justify::End)
            .align(Align::Center)
            .child(footer_button(
                state,
                "skills.import.cancel",
                &tr("skills.install_cancel"),
                ButtonVariant::Outline,
                true,
                |s: &mut State| s.skills_import_cancel(),
            ))
            .child(footer_button(
                state,
                "skills.import.trust",
                &tr("skills.import_trust"),
                ButtonVariant::Primary,
                true,
                |s: &mut State| {
                    s.skills_import_trust();
                },
            )),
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

pub(super) fn share_dialog(state: &State, width: f32, height: f32) -> El {
    let path = state
        .skills_share_path_open()
        .unwrap_or_default()
        .to_owned();
    let dialog_w = 460.0_f32.min(width - 48.0);
    let dialog_h = 2.0 * DIALOG_PAD + INSTALL_HEAD_H + CONTROL + CONTROL_LARGE + 2.0 * DIALOG_GAP;
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let inner = dialog_w - 2.0 * DIALOG_PAD - 2.0;
    let panel = dialog_surface("skills.share.dialog")
        .role("dialog")
        .label(tr("skills.share_title"))
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
        .child(
            dialog_block(inner, INSTALL_HEAD_H)
                .child(dialog_title(&tr("skills.share_title"), inner))
                .child(fixed_label(
                    &fit_text(&tr("skills.share_detail"), FS_SMALL, inner, false),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        )
        .child(
            row()
                .key("skills.share.path")
                .size(Size::Fixed(inner), Size::Fixed(CONTROL))
                .fill(t().surface)
                .border(t().border_raised, 1.0)
                .radius(RADIUS_MD)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&path, FS_SMALL, inner - 16.0, false),
                    FS_SMALL,
                    fg_text(),
                    LINE_H_SMALL,
                )),
        )
        .child(
            row()
                .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
                .justify(Justify::End)
                .align(Align::Center)
                .child(footer_button(
                    state,
                    "skills.share.close",
                    &tr("skills.share_close"),
                    ButtonVariant::Outline,
                    true,
                    |s: &mut State| s.skills_close_share(),
                )),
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
