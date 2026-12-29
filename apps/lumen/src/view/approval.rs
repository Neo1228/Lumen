//! The tool-approval card above the composer: kind of request, compact and full layouts, answer buttons.

mod attention;
mod reading;
pub(in crate::view) use attention::who_phrase;
use reading::{DiffRoom, DiffScreen, diff_screen};
pub(in crate::view) use reading::{Excerpt, excerpt, show_all};

use crate::icons::{self, AppIcon};
use crate::state::approval_reading::{
    APPROVAL_PREVIEW_FILES, APPROVAL_PREVIEW_LINES, DiffPart, approval_file_name, approval_rows,
    approval_shown_text, approval_unseen_rows,
};
use crate::theme_tokens::mix_alpha;
use crate::view::agent_cards::{
    AgentCardKind, agent_card_kind, plan_card, plan_metrics, question_card, question_metrics,
};
use crate::view::approval_context::{ContextBlock, context_block};
use crate::view::approval_reply::{
    Answer, Look, answer, answer_keyed, answer_shortened, cancel_note, footer_height, reply_footer,
};
use crate::view::composer::composer_row_height;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::diff_preview;
use crate::view::inspector::fit_path::fit_middle;
use crate::view::prelude::*;
use crate::view::queue_panel::{SHORT_WINDOW_H, queue_panel_height, turn_line_height};
use crate::view::text::file_lang;
use crate::view::text::{
    fit_text, humanize_tool, mono_width, text_width_px, text_width_px_weight, wrap_to_width,
};
use crate::view::theme::{
    FS_BODY, FS_MICRO, FS_SMALL, FS_TINY, RADIUS_LG, dim, edges, fg_body, fg_text, muted,
};
use crate::view::todo_panel::todo_panel_height;
use crate::view::user_input_card;
use crate::view::widgets::chip::{Chip, ChipTone};
use crate::view::widgets::controls::{ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    ScrollThumb, TextButtonTone, blank, fixed_label, fixed_label_medium, fixed_label_semibold,
    is_hovered, scroll_thumb, sized_label, text_button, text_button_metrics, thumb_len,
};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;
use lumen_provider::{
    ApprovalDecision, ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk,
    PreviewLine,
};
use lumen_state::{ApprovalSummary, Undo};

mod compact;
mod footer;
mod kind;
mod metrics;
mod preview;
use compact::{approval_card_compact, approval_card_full, names_tool};
use footer::{FOREIGN_ROW_H, FOREIGN_ROWS_MAX, always_text, unseen_answer};
pub(super) use footer::{approval_cancel, approval_row, stop_run_width};
pub(super) use kind::{ApprovalKind, shield_icon};
use kind::{
    badge_in_header, badge_width, card_context, kind_of, summary_of, undo_badge, undo_words,
};
pub(super) use metrics::{ApprovalMetrics, approval_card_height, approval_metrics, footer_spec};
use metrics::{PART_ROWS_MIN, card_room, foreign_height, inline_budget};
use preview::{
    PreviewCard, approval_card_preview, inner_width, part_rows, preview_announce, preview_is_cut,
    preview_items, preview_items_h, preview_screen, shown_items,
};

fn first_kind(state: &State) -> Option<ApprovalKind> {
    state
        .visible_approvals()
        .first()
        .map(|item| kind_of(state, item.id, &item.tool, &item.detail))
}

pub(super) fn approval_is_full(state: &State) -> bool {
    first_kind(state).is_some_and(ApprovalKind::is_full)
}
