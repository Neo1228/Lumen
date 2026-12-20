//! TerminalBrowser: scenes for `lumen --scene <name>`.
//!
//! Only the TerminalBrowser owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[];
