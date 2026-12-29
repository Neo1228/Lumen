//! Source-control rows.

use super::Category::Global;
use super::{ActionDef, bindable};

pub(super) static REVIEW: &[ActionDef] = &[bindable(
    "sourceControl.sendReviewNotes",
    "Send review notes to agent",
    Global,
    &[],
    &[],
)];
