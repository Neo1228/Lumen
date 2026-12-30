//! Forge pages: the Tasks list (GitHub/GitLab/Linear/Jira issues and pull requests) and the
//! pull/merge request page (description, comments, checks, merge with confirmation).

use crate::icons::{self, AppIcon};
use crate::state::PrTab;
use crate::state::{AutoMerge, MergeButton, MergeTone, PrEditScope, PrLifecycle, ReviewKind};
use crate::theme_tokens::mix_alpha;
use crate::view::forge_checks::check_tone;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::fit_path::fit_middle;
use crate::view::inspector::fit_path::text_width;
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::RADIUS_CARD;
use crate::view::theme::{
    FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, SPACE_MD, accent, canvas, divider,
    edges, fg_text, green, muted, over, readable_ink, red, t, yellow,
};
use crate::view::theme::{FS_MD, ICON_LG, ICON_MD, ICON_SM, RADIUS_XS};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    blank, fixed_label_semibold, hairline, icon_button, is_hovered, loading_row, spacer,
};
use lumen_i18n::Arg;
use lumen_integrations::forge::MergeMethod;

mod checks;
mod conversation;
mod details;
mod pr_page;

use checks::{check_row, checks_card_summary};
use conversation::conversation_left;
pub(super) use conversation::short_stamp;
use details::pr_detail_sections;
pub(super) use pr_page::{header_button, pr_page};

pub(super) const LINE_H: f32 = 18.0;

pub(super) fn line(text: impl Into<String>, size: f32, color: Color, height: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(height))
}

pub(super) fn heading_row(key: &str, title: &str, width: f32) -> El {
    row()
        .key(key.to_owned())
        .heading(2)
        .label(title.to_owned())
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(fixed_label_semibold(title, FS_LABEL, fg_text(), 18.0))
}

pub(super) use crate::view::widgets::feedback::error_box;

/// The full title and meta line of a task row, for the hover tooltip of a cut row.
pub(super) fn row_tooltip(state: &State, key: &str) -> Option<String> {
    let index = |marker: &str| -> Option<usize> {
        key.split_once(marker)
            .and_then(|(_, tail)| tail.parse::<usize>().ok())
    };
    if let Some(i) = index("tasks.item.") {
        let task = state.forge_tasks().visible_tasks().into_iter().nth(i)?;
        return Some(format!("{} {}", task.id, task.title).trim().to_owned());
    }
    if key.ends_with("pr.merge") || key.ends_with("pr.method") {
        let detail = state.forge_pr().detail.as_ref()?;
        let decision = crate::state::merge_decision(detail);
        let tip = match decision.merge {
            MergeButton::Enabled => "ready",
            MergeButton::Warn(tip) | MergeButton::Disabled(tip) => tip,
        };
        return Some(tr(&format!("forge.pr.merge.tip.{tip}")));
    }
    if key.ends_with("pr.auto") {
        let detail = state.forge_pr().detail.as_ref()?;
        return Some(match crate::state::merge_decision(detail).auto {
            AutoMerge::Armed(_) => tr("forge.pr.auto_merge.tip_armed"),
            AutoMerge::Disabled(why) => tr(&format!("forge.pr.auto_merge.tip_{why}")),
            _ => tr("forge.pr.auto_merge.tip_enable"),
        });
    }
    let i = index("pr.check.").or_else(|| index("checks.item."))?;
    let name = if key.contains("pr.check.") {
        state.forge_pr().checks.get(i)?.name.clone()
    } else {
        state.forge_checks().items.get(i)?.name.clone()
    };
    Some(name)
}
