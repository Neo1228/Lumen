//! How large a file the editor takes, and which parts it turns off above what size. Each figure
//! comes from what opening, one keystroke and one frame cost with that part on.

/// Above this size the language server, code folding, the symbol outline and the rendered
/// previews are off: each reads, sends or lays out the whole text after an edit.
pub const LARGE_FILE_BYTES: usize = 2 * 1024 * 1024;

/// Largest file the editor opens. At 128 MB a keystroke and its frame take about 20 ms on an
/// Apple M3 Pro, and the editor holds about four times the file in memory; a larger file is
/// shown read-only.
pub const EDIT_MAX_BYTES: usize = 128 * 1024 * 1024;
