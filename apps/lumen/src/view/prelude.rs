//! Names nearly every view module needs (`proj-prelude-module`): the Lumen element builders,
//! the app `State` and the theme accessor. Anything rarer is imported explicitly where used.

pub(super) use lumen_framework::{Align, Color, Edges, El, Justify, Size, col, row};

pub(super) use super::theme::t;
pub(super) use super::widgets::ElExt;
pub(super) use crate::state::State;
