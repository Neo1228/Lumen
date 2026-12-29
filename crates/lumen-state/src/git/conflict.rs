//! The markers-aware conflict view of the Source Control tab: the conflict blocks of one working
//! tree file (ours, optional base, theirs) with the actions that accept either side or both in
//! place. Resolving the last block stages the file.

use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};

use lumen_core::jobs::Job;

/// Height of the conflict view header.
pub const CONFLICT_HEAD_H: f32 = 64.0;
/// Height of one code row inside a block or as context.
pub const CONFLICT_LINE_H: f32 = 20.0;
/// Padding of a conflict card.
const CARD_PAD: f32 = 8.0;
/// Header of a side inside the card.
const SIDE_HEAD_H: f32 = 16.0;
/// Actions row of a conflict card.
const ACTIONS_H: f32 = 26.0;

/// Which side of a conflict replaces the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    Ours,
    Theirs,
    Both,
}

impl ConflictChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ours => "Accept Ours",
            Self::Theirs => "Accept Theirs",
            Self::Both => "Accept Both",
        }
    }
}

/// One conflict block of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictBlock {
    pub ours_label: String,
    pub theirs_label: String,
    pub base_label: Option<String>,
    pub ours: Vec<String>,
    pub base: Option<Vec<String>>,
    pub theirs: Vec<String>,
    /// Line range of the whole block in [`ConflictView::lines`] (markers included).
    pub start: usize,
    pub end: usize,
}

impl ConflictBlock {
    /// Height of the card the block is drawn as.
    pub fn height(&self) -> f32 {
        let sides = 2 + usize::from(self.base.is_some());
        let code = (self.ours.len() + self.theirs.len()) + self.base.as_ref().map_or(0, Vec::len);
        // Outer margin, card padding, title row + gap, each side's head + gap, code rows, actions.
        4.0 + CARD_PAD * 2.0
            + 18.0
            + 4.0
            + sides as f32 * (SIDE_HEAD_H + 4.0)
            + code as f32 * CONFLICT_LINE_H
            + ACTIONS_H
    }

    /// The lines that replace the block when `choice` is accepted.
    pub fn replacement(&self, choice: ConflictChoice) -> Vec<String> {
        match choice {
            ConflictChoice::Ours => self.ours.clone(),
            ConflictChoice::Theirs => self.theirs.clone(),
            ConflictChoice::Both => {
                let mut lines = self.ours.clone();
                lines.extend(self.theirs.iter().cloned());
                lines
            }
        }
    }
}

/// A file parsed for conflict markers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ParsedConflict {
    pub lines: Vec<String>,
    pub blocks: Vec<ConflictBlock>,
    pub trailing_newline: bool,
}

impl ParsedConflict {
    /// Text of the file with `\n` line endings.
    pub(crate) fn content(&self) -> String {
        let mut out = self.lines.join("\n");
        if self.trailing_newline && !self.lines.is_empty() {
            out.push('\n');
        }
        out
    }
}

fn marker(line: &str, prefix: &str) -> Option<String> {
    line.starts_with(prefix)
        .then(|| line[prefix.len()..].trim().to_owned())
}

/// Parse `content`, recognising `<<<<<<<`, `|||||||` (diff3 base), `=======` and `>>>>>>>`.
pub(crate) fn parse_conflict_markers(content: &str) -> ParsedConflict {
    let trailing_newline = content.ends_with('\n');
    let mut lines: Vec<String> = content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect();
    if trailing_newline {
        lines.pop();
    }
    if content.is_empty() {
        lines.clear();
    }
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(ours_label) = marker(&lines[i], "<<<<<<<") else {
            i += 1;
            continue;
        };
        // Find the separator (`=======`) and an optional base marker (`|||||||`) between them.
        let mut base_at = None;
        let mut sep_at = None;
        let mut end_at = None;
        for (k, line) in lines.iter().enumerate().skip(i + 1) {
            if marker(line, "|||||||").is_some() && base_at.is_none() && sep_at.is_none() {
                base_at = Some(k);
            } else if marker(line, "=======").is_some() && sep_at.is_none() {
                sep_at = Some(k);
            } else if marker(line, ">>>>>>>").is_some() {
                end_at = Some(k);
                break;
            } else if marker(line, "<<<<<<<").is_some() {
                break;
            }
        }
        let (Some(sep), Some(end)) = (sep_at, end_at) else {
            // Unclosed markers are kept as plain text rather than losing lines.
            i += 1;
            continue;
        };
        let mut base_label = None;
        let mut base = None;
        let ours_end = base_at.unwrap_or(sep);
        if let Some(at) = base_at
            && at < sep
        {
            base_label = marker(&lines[at], "|||||||");
            base = Some(lines[at + 1..sep].to_vec());
        }
        let ours = lines[i + 1..ours_end].to_vec();
        let theirs = lines[sep + 1..end].to_vec();
        blocks.push(ConflictBlock {
            ours_label,
            theirs_label: marker(&lines[end], ">>>>>>>").unwrap_or_default(),
            base_label,
            ours,
            base,
            theirs,
            start: i,
            end: end + 1,
        });
        i = end + 1;
    }
    ParsedConflict {
        lines,
        blocks,
        trailing_newline,
    }
}

/// A row of the conflict view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictRow {
    /// One context line of [`ConflictView::lines`].
    Line(usize),
    /// The card of [`ConflictView::blocks`].
    Block(usize),
}

/// Where a conflict view is in reading its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictLoad {
    Loading,
    Ready,
    /// Every block was resolved and the file staged.
    Resolved,
    Failed(String),
}

/// Why a conflict file could not be read or resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConflictError {
    /// Reading the working-tree file failed.
    Read(PathBuf, String),
    /// The chosen block no longer exists.
    Gone,
    /// Writing the resolved file failed.
    Write(PathBuf, String),
}

impl std::fmt::Display for ConflictError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(path, err) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.cannot_read",
                &[("path", &path.display()), ("err", &err)],
            )),
            Self::Gone => f.write_str(&lumen_i18n::tr(
                "korean.msg.that_conflict_block_is_no_longer_in_the",
            )),
            Self::Write(path, err) => f.write_str(&lumen_i18n::tr_with(
                "korean.msg.cannot_write_3",
                &[("path", &path.display()), ("err", &err)],
            )),
        }
    }
}

impl std::error::Error for ConflictError {}

pub(crate) struct ConflictJob {
    pub(crate) job: Job<Result<ParsedConflict, ConflictError>>,
}

/// The conflict view open in the Source Control tab.
pub struct ConflictView {
    pub path: String,
    pub load: ConflictLoad,
    pub lines: Vec<String>,
    pub blocks: Vec<ConflictBlock>,
    pub trailing_newline: bool,
    pub rows: Vec<ConflictRow>,
    pub(crate) offsets: Vec<f32>,
    pub scroll: f32,
    pub(crate) view_h: Cell<f32>,
    pub(crate) job: Option<ConflictJob>,
    /// A resolution command is running.
    /// A resolution command is running.
    pub resolving: bool,
}

impl std::fmt::Debug for ConflictView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConflictView")
            .field("path", &self.path)
            .field("load", &self.load)
            .field("blocks", &self.blocks.len())
            .finish_non_exhaustive()
    }
}

impl ConflictView {
    pub(crate) fn new(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            load: ConflictLoad::Loading,
            lines: Vec::new(),
            blocks: Vec::new(),
            trailing_newline: true,
            rows: Vec::new(),
            offsets: vec![0.0],
            scroll: 0.0,
            view_h: Cell::new(0.0),
            job: None,
            resolving: false,
        }
    }

    pub fn content_h(&self) -> f32 {
        self.offsets.last().copied().unwrap_or(0.0)
    }

    pub fn report_view_h(&self, view_h: f32) {
        if view_h.is_finite() && view_h > 0.0 {
            self.view_h.set(view_h);
        }
    }

    pub fn row_top(&self, index: usize) -> f32 {
        self.offsets.get(index).copied().unwrap_or(0.0)
    }

    pub fn row_height(&self, index: usize) -> f32 {
        self.row_top(index + 1) - self.row_top(index)
    }

    pub fn window(&self, top: f32, height: f32) -> Range<usize> {
        if self.rows.is_empty() {
            return 0..0;
        }
        let first = self
            .offsets
            .partition_point(|&y| y <= top)
            .saturating_sub(1);
        let last = self.offsets.partition_point(|&y| y < top + height);
        first.min(self.rows.len())..last.min(self.rows.len())
    }

    pub(crate) fn scroll_by(&mut self, dy: f32) {
        let max = (self.content_h() - self.view_h.get()).max(0.0);
        self.scroll = (self.scroll + dy).clamp(0.0, max);
    }

    pub(crate) fn install(&mut self, parsed: ParsedConflict) {
        self.lines = parsed.lines;
        self.blocks = parsed.blocks;
        self.trailing_newline = parsed.trailing_newline;
        self.rebuild();
    }

    pub(crate) fn rebuild(&mut self) {
        let mut rows = Vec::with_capacity(self.lines.len());
        let mut i = 0;
        let mut block = 0;
        while i < self.lines.len() {
            if let Some(b) = self.blocks.get(block).filter(|b| b.start == i) {
                rows.push(ConflictRow::Block(block));
                i = b.end.max(i + 1);
                block += 1;
            } else {
                rows.push(ConflictRow::Line(i));
                i += 1;
            }
        }
        // A block whose start was skipped (malformed old data) still gets a card.
        while block < self.blocks.len() {
            rows.push(ConflictRow::Block(block));
            block += 1;
        }
        self.rows = rows;
        let mut offsets = Vec::with_capacity(self.rows.len() + 1);
        let mut y = 0.0;
        offsets.push(y);
        for row in &self.rows {
            y += match row {
                ConflictRow::Line(_) => CONFLICT_LINE_H,
                ConflictRow::Block(index) => self
                    .blocks
                    .get(*index)
                    .map_or(CONFLICT_LINE_H, ConflictBlock::height),
            };
            offsets.push(y);
        }
        self.offsets = offsets;
        let max = (self.content_h() - self.view_h.get()).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// The file with one block replaced, written off the UI thread.
    pub(crate) fn resolve(
        path: &Path,
        block: usize,
        choice: ConflictChoice,
        seen: Option<&ConflictBlock>,
    ) -> Result<ParsedConflict, ConflictError> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| ConflictError::Read(path.to_path_buf(), e.to_string()))?;
        let mut parsed = parse_conflict_markers(&content);
        let same = |other: &ConflictBlock| {
            seen.is_none_or(|seen| {
                (&seen.ours, &seen.base, &seen.theirs) == (&other.ours, &other.base, &other.theirs)
            })
        };
        // The file may have changed since it was shown: act on the block that was shown.
        let Some(target) = parsed.blocks.get(block).filter(|b| same(b)).cloned() else {
            return Err(ConflictError::Gone);
        };
        parsed
            .lines
            .splice(target.start..target.end, target.replacement(choice));
        // A CRLF checkout (the Windows default) keeps its line endings.
        let mut text = parsed.content();
        if content.contains("\r\n") {
            text = text.replace('\n', "\r\n");
        }
        lumen_core::fsutil::write_atomic(path, text)
            .map_err(|e| ConflictError::Write(path.to_path_buf(), e.to_string()))?;
        Ok(parse_conflict_markers(&parsed.content()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFLICTED: &str = "top\n<<<<<<< HEAD\nours one\nours two\n||||||| base\nbase one\n=======\ntheirs one\n>>>>>>> feature\ntail\n";

    #[test]
    fn parses_ours_base_theirs_and_labels() {
        let parsed = parse_conflict_markers(CONFLICTED);
        assert_eq!(parsed.lines.len(), 10);
        assert_eq!(parsed.blocks.len(), 1);
        let block = &parsed.blocks[0];
        assert_eq!(block.ours_label, "HEAD");
        assert_eq!(block.theirs_label, "feature");
        assert_eq!(block.base_label.as_deref(), Some("base"));
        assert_eq!(block.ours, ["ours one", "ours two"]);
        assert_eq!(block.base.as_deref(), Some(&["base one".to_owned()][..]));
        assert_eq!(block.theirs, ["theirs one"]);
        assert_eq!((block.start, block.end), (1, 9));
        assert!(parsed.trailing_newline);
    }

    #[test]
    fn replacement_picks_the_side_and_keeps_the_rest() {
        let parsed = parse_conflict_markers(CONFLICTED);
        let mut ours = parsed.clone();
        let block = &ours.blocks[0].clone();
        ours.lines.splice(
            block.start..block.end,
            block.replacement(ConflictChoice::Ours),
        );
        assert_eq!(ours.content(), "top\nours one\nours two\ntail\n");
        let mut both = parsed.clone();
        both.lines.splice(
            block.start..block.end,
            block.replacement(ConflictChoice::Both),
        );
        // Accepting both ended the conflict.
        let reparsed = parse_conflict_markers(&both.content());
        assert!(reparsed.blocks.is_empty());
    }

    #[test]
    fn rows_place_blocks_between_context_lines() {
        let parsed = parse_conflict_markers(CONFLICTED);
        let mut view = ConflictView::new("f.txt");
        view.install(parsed);
        assert_eq!(view.rows.len(), 3);
        assert!(matches!(view.rows[0], ConflictRow::Line(0)));
        assert!(matches!(view.rows[1], ConflictRow::Block(0)));
        assert!(matches!(view.rows[2], ConflictRow::Line(9)));
        let total: f32 = (0..view.rows.len()).map(|i| view.row_height(i)).sum();
        assert!((total - view.content_h()).abs() < 0.01);
    }

    #[test]
    fn unclosed_markers_stay_as_text() {
        let parsed = parse_conflict_markers("a\n<<<<<<< HEAD\nkept\n");
        assert!(parsed.blocks.is_empty());
        assert_eq!(parsed.lines.len(), 3);
    }

    #[test]
    fn resolves_only_the_chosen_block() {
        let dir = std::env::temp_dir().join(format!(
            "lumen-conflict-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() % 1_000_000)
        ));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("mkdir: {e}"));
        let file = dir.join("f.txt");
        std::fs::write(
            &file,
            "a\n<<<<<<< HEAD\none\n=======\ntwo\n>>>>>>> side\nmid\n<<<<<<< HEAD\nthree\n=======\nfour\n>>>>>>> side\nend\n",
        )
        .unwrap_or_else(|e| panic!("write: {e}"));
        let parsed = ConflictView::resolve(&file, 1, ConflictChoice::Both, None)
            .unwrap_or_else(|e| panic!("resolve block 1: {e}"));
        assert_eq!(parsed.blocks.len(), 1);
        assert_eq!(parsed.blocks[0].ours, ["one"]);
        assert!(parsed.content().contains("three\nfour"));
        let parsed = ConflictView::resolve(&file, 0, ConflictChoice::Theirs, None)
            .unwrap_or_else(|e| panic!("resolve block 0: {e}"));
        assert!(parsed.blocks.is_empty());
        assert_eq!(parsed.content(), "a\ntwo\nmid\nthree\nfour\nend\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_block_that_changed_since_it_was_shown_is_not_resolved() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-conflict", "stale");
        let file = dir.join("f.txt");
        let shown = "<<<<<<< HEAD\none\n=======\ntwo\n>>>>>>> side\n";
        let seen = parse_conflict_markers(shown).blocks.remove(0);
        let now = "<<<<<<< HEAD\nreworked\n=======\ntwo\n>>>>>>> side\n";
        std::fs::write(&file, now).unwrap();
        assert_eq!(
            ConflictView::resolve(&file, 0, ConflictChoice::Theirs, Some(&seen)),
            Err(ConflictError::Gone)
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), now);
    }

    #[test]
    fn resolving_keeps_crlf_line_endings() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-conflict", "crlf");
        let file = dir.join("f.txt");
        std::fs::write(
            &file,
            "a\r\n<<<<<<< HEAD\r\none\r\n=======\r\ntwo\r\n>>>>>>> side\r\n",
        )
        .unwrap();
        ConflictView::resolve(&file, 0, ConflictChoice::Theirs, None).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"a\r\ntwo\r\n");
    }
}
