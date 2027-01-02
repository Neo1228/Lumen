//! The question a stopped commit, push or pull request asks: where the secret scanner found
//! something (never the secret itself), Cancel and one way on.

use crate::state::{SecretStop, StopKind};
use crate::theme_tokens::SPACE_XS;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::fit_middle;
use crate::view::prelude::*;
use crate::view::shell::dialog_kit;
use crate::view::text::wrap_to_width;
use crate::view::theme::{FS_BODY, LINE_H_BODY, fg_text, muted};
use crate::view::widgets::controls::{
    ButtonVariant, DIALOG_TITLE_LINE, DIALOG_TITLE_PX, DialogButton,
};
use lumen_i18n::Arg;

/// Findings listed before "and N more".
const LISTED: usize = 6;

pub(super) fn stop_overlay(state: &State, stop: &SecretStop, width: f32, height: f32) -> El {
    let (title_key, go_key) = match stop.kind() {
        StopKind::Commit => ("git.secrets.title.commit", "git.secrets.go.commit"),
        StopKind::Push => ("git.secrets.title.push", "git.secrets.go.push"),
        StopKind::PullRequest => ("git.secrets.title.pr", "git.secrets.go.pr"),
        StopKind::PullRequestEdit => ("git.secrets.title.pr_edit", "git.secrets.go.pr_edit"),
    };
    let title = tr(title_key);
    let dialog_w = crate::view::widgets::frame::DialogWidth::Confirm.fit(width);
    let inner = dialog_w - 2.0 * dialog_kit::PAD - 2.0;
    let line_h = LINE_H_BODY;

    let titles = wrap_to_width(&title, DIALOG_TITLE_PX, inner, false);
    let body = wrap_to_width(&tr("git.secrets.body"), FS_BODY, inner, false);
    let found = stop.lines();
    let mut rows: Vec<String> = found
        .iter()
        .take(LISTED)
        // The end of a path says which file it is.
        .map(|line| fit_middle(line, FS_BODY, inner, false))
        .collect();
    if found.len() > LISTED {
        rows.push(tr_args(
            "git.secrets.more",
            &[("n", Arg::Usize(found.len() - LISTED))],
        ));
    }

    let text_block = |lines: &[String], color: Color, gap: f32| {
        let height = lines.len() as f32 * line_h + gap * lines.len().saturating_sub(1) as f32;
        let mut block = col().gap(gap).size(Size::Fixed(inner), Size::Fixed(height));
        for line in lines {
            block = block.child(
                El::text(line.clone(), FS_BODY, color)
                    .size(Size::Fixed(inner), Size::Fixed(line_h)),
            );
        }
        (block, height)
    };
    let (title_el, title_h) = {
        let mut block = col();
        for line in &titles {
            block = block.child(
                El::text(line.clone(), DIALOG_TITLE_PX, fg_text())
                    .semibold()
                    .size(Size::Fixed(inner), Size::Fixed(DIALOG_TITLE_LINE)),
            );
        }
        let height = titles.len() as f32 * DIALOG_TITLE_LINE;
        (
            block
                .key("frame.title")
                .size(Size::Fixed(inner), Size::Fixed(height)),
            height,
        )
    };
    let (list, list_h) = text_block(&rows, fg_text(), SPACE_XS);
    let (help, help_h) = text_block(&body, muted(), 0.0);
    let cancel = DialogButton::new(
        "scm.secrets.cancel",
        &tr("scm.cancel"),
        ButtonVariant::Primary,
    )
    .on_press(|s: &mut State| s.secret_stop_cancel())
    .build(state);
    let go = DialogButton::new("scm.secrets.go", &tr(go_key), ButtonVariant::Danger)
        .on_press(|s: &mut State| s.secret_stop_proceed())
        .build(state);
    let (footer, footer_h) = dialog_kit::footer(vec![cancel, go], inner);
    let height_blocks = [title_h, list_h, help_h, footer_h];
    let dialog_h = dialog_kit::panel_height(&height_blocks);
    let panel = dialog_kit::stacked("scm.secrets.dialog", vec![title_el, list, help, footer]);
    dialog_kit::frame(
        "scm.secrets.scrim",
        &title,
        panel,
        (dialog_w, dialog_h),
        (width, height),
        |s| s.secret_stop_cancel(),
    )
}
