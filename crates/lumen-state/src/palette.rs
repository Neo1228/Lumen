//! Command palette, quick-open picker and jump picker.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_provider::{Effort, HarnessMode};

use lumen_core::dock::{PRIMARY_GROUP, SplitAxis};
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::tabs::TabKind;

use crate::State;
use crate::files::is_ignored_entry;
use crate::settings::{SETTINGS_ALIASES, SettingsPane};
use crate::status::StatusKind;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea, PickerKind};
use lumen_keymap::table::ACTIONS;

mod commands;
mod jump;
mod quick_open;
mod symbols;
pub use commands::PaletteCommand;
pub(super) use quick_open::QuickJob;
pub(crate) use quick_open::quick_scan;
pub(super) use symbols::QuickSymbolJob;
