//! What a language server adds to the editor: hover, go to definition, completion, rename,
//! formatting on save, and the problems list.

mod completion;
mod formatting;
mod helpers;
mod model;
mod navigation;
mod problems;
mod responses;

pub(super) use self::helpers::line_col_of;
pub use self::model::{COMPLETION_ROWS, CompletionRow, CompletionView, HoverPopup, ProblemRow};
pub(crate) use self::model::{CompletionState, FormatWait, LspLoad};
pub(super) use crate::common::same_file;
