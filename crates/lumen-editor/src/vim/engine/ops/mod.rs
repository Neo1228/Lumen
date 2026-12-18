//! Operators: spans of text (`spans`), their actions (`operators`) and paste helpers (`paste`).

mod operators;
mod paste;
mod spans;

pub(super) use paste::{paste_content, shape_of_visual};
pub(super) use spans::{
    Span, indent_of, reselect_shape, span_for, visual_bounds, visual_spans, word_end_here,
    word_for_operator,
};
