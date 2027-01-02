//! Check rows and the checks card summary.

use super::*;
use crate::view::theme::{
    CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, SPACE_MD, green, muted, red, yellow,
};

pub(super) fn checks_card_summary(
    checks: &[lumen_integrations::forge::CheckItem],
) -> (String, Color) {
    let mut failing = 0usize;
    let mut running = 0usize;
    for check in checks {
        let tone = check_tone(check);
        match tone {
            crate::view::forge_checks::CheckTone::Passed => {}
            crate::view::forge_checks::CheckTone::Failed => failing += 1,
            _ => running += 1,
        }
    }
    if failing > 0 {
        (tr("git.forge.pr.checks_failing"), red())
    } else if running > 0 {
        (tr("git.forge.pr.checks_running"), yellow())
    } else {
        (tr("git.forge.pr.checks_passing"), green())
    }
}

pub(super) fn check_row(
    state: &State,
    index: usize,
    check: &lumen_integrations::forge::CheckItem,
    width: f32,
    key_prefix: &str,
) -> El {
    let tone = check_tone(check);
    let label = tone.label();
    let label_w = text_width(&label, FS_CAPTION, false).ceil();
    let failed = tone == crate::view::forge_checks::CheckTone::Failed;
    let fix_w = if failed { 24.0 } else { 0.0 };
    let name_w = (width - 12.0 - 14.0 - 8.0 - 8.0 - label_w - fix_w).max(60.0);
    let mut item = row()
        .key(format!("{key_prefix}pr.check.{index}"))
        .role("listitem")
        .label(format!("{} · {}", check.name, label))
        .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(El::icon(icons::svg(tone.icon()), ICON_MD, tone.color()))
        .child(
            El::text(
                fit_middle(&check.name, FS_SMALL, name_w, true),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .fit_content()
            .height(Size::Fixed(16.0)),
        )
        .child(spacer())
        .child(line(label, FS_CAPTION, tone.color(), 16.0));
    if failed {
        item = item.child(
            icon_button(
                state,
                AppIcon::Sparkles,
                &format!("{key_prefix}pr.check.fix.{index}"),
                &tr("review_loop.check.fix"),
                ICON_MD,
                muted(),
            )
            .on_press(move |s: &mut State| s.ask_agent_about_pr_check(index)),
        );
    }
    item
}
