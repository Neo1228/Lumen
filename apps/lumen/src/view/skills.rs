//! Skills page: skills and custom slash commands from `.claude`, `.agents` and `.lumen` in the
//! user home and the workspace, with enable/disable, open file and template creation.

use crate::icons::{self, AppIcon};
use crate::state::{
    FileFinding, FindingKind, LoadMode, ReviewLineKind, SkillEntry, SkillFreshness, SkillKind,
    SkillReview, SkillScope, SkillTab, State, format_context_tokens,
};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{pill_button, pill_button_capped, pill_width};
use crate::view::prelude::*;
use crate::view::settings::select;
use crate::view::text::{fit_text, mono_width, text_width_px, text_width_px_weight, wrap_to_width};
use crate::view::theme::{
    ALPHA_SOFT, FS_BODY, FS_SMALL, FS_TINY, LINE_H_SMALL, RADIUS_MD, accent, cyan, dim, divider,
    edges, fg_text, green, muted, red, yellow,
};
use crate::view::theme::{ICON_MD, RADIUS_LG};
use crate::view::widgets::controls::{
    Button, ButtonSize, ButtonSpec, ButtonVariant, DIALOG_GAP, DIALOG_PAD, DIALOG_TITLE_LINE,
    DIALOG_TITLE_PX, OVERFLOW_W, footer_button, row_overflow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, modal_overlay, scrim,
    spacer,
};
use lumen_i18n::Arg;

mod dialogs;
mod list;
mod review;
pub(in crate::view) use dialogs::skills_overlay;
pub(super) use list::skills_body;
use review::{cost_label, finding_label, kind_column_width, kind_label, review_block};

const SEARCH_H: f32 = 32.0;
const TOOLBAR_H: f32 = 34.0;
const ROW_H: f32 = 62.0;
const GAP: f32 = 8.0;
