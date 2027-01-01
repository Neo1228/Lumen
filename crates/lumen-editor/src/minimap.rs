//! Minimap model: a document compressed into horizontal bars, one per group of lines, and the
//! viewport window drawn over them. Pure data so the geometry is testable without a view.

use lumen_core::textlines::LineSource;
/// Columns a bar of full width stands for.
const FULL_WIDTH_COLUMNS: usize = 100;

/// What a bar stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    /// Source text.
    Code,
    /// A whole-line comment.
    Comment,
}

/// One bar of the minimap: a run of source lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapBar {
    /// First line of the group (0-based).
    pub line: usize,
    /// Lines the bar stands for.
    pub span: usize,
    /// Left offset as a fraction of the minimap width (indentation).
    pub offset: f32,
    /// Length as a fraction of the minimap width.
    pub length: f32,
    pub kind: BarKind,
}

fn is_comment(trimmed: &str) -> bool {
    trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("--")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
}

/// Compress `lines` into at most `max_bars` bars. Blank groups produce no bar.
#[must_use]
pub fn bars<L: LineSource + ?Sized>(lines: &L, max_bars: usize) -> Vec<MinimapBar> {
    let max_bars = max_bars.max(1);
    let total = lines.count();
    let group = total.div_ceil(max_bars).max(1);
    let mut out = Vec::with_capacity(total.div_ceil(group));
    for (index, first) in (0..total).step_by(group).enumerate() {
        let chunk = lines.span(first..first + group);
        let chunk_len = chunk.len();
        let mut longest = 0usize;
        let mut indent = usize::MAX;
        let mut code = false;
        for text in chunk {
            let trimmed = text.trim_start();
            if trimmed.is_empty() {
                continue;
            }
            let lead = text.chars().count() - trimmed.chars().count();
            indent = indent.min(lead);
            longest = longest.max(text.trim_end().chars().count());
            code |= !is_comment(trimmed);
        }
        if indent == usize::MAX {
            continue;
        }
        let end = longest.min(FULL_WIDTH_COLUMNS);
        let start = indent.min(end.saturating_sub(1));
        out.push(MinimapBar {
            line: index * group,
            span: chunk_len,
            offset: start as f32 / FULL_WIDTH_COLUMNS as f32,
            length: ((end - start).max(1)) as f32 / FULL_WIDTH_COLUMNS as f32,
            kind: if code {
                BarKind::Code
            } else {
                BarKind::Comment
            },
        });
    }
    out
}

/// The viewport window over the minimap: top and height as fractions of its height.
#[must_use]
pub fn viewport(total_rows: usize, first_row: usize, visible_rows: usize) -> (f32, f32) {
    if total_rows == 0 {
        return (0.0, 1.0);
    }
    let total = total_rows as f32;
    let height = (visible_rows as f32 / total).clamp(0.02, 1.0);
    let top = (first_row as f32 / total).clamp(0.0, 1.0 - height);
    (top, height)
}

/// The line a click at `fraction` (0..1) of the minimap height points at.
#[must_use]
pub fn line_at(total_lines: usize, fraction: f32) -> usize {
    if total_lines == 0 {
        return 0;
    }
    let f = fraction.clamp(0.0, 1.0);
    ((f * total_lines as f32) as usize).min(total_lines - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_files_get_one_bar_per_line_and_skip_blanks() {
        let lines = ["fn main() {", "", "    run();", "}"];
        let bars = bars(&lines, 100);
        assert_eq!(bars.len(), 3);
        assert_eq!(bars[1].line, 2);
        assert!(bars[1].offset > 0.0, "indentation moves the bar right");
    }

    #[test]
    fn long_files_are_grouped_into_the_bar_budget() {
        let lines: Vec<String> = (0..1000).map(|n| format!("line {n}")).collect();
        let bars = bars(&lines, 100);
        assert_eq!(bars.len(), 100);
        assert_eq!(bars[1].line, 10);
        assert_eq!(bars[1].span, 10);
    }

    #[test]
    fn comments_are_told_apart_and_long_lines_cap_at_full_width() {
        let long = "x".repeat(400);
        let lines = ["// note".to_owned(), long];
        let bars = bars(&lines, 10);
        assert_eq!(bars[0].kind, BarKind::Comment);
        assert_eq!(bars[1].kind, BarKind::Code);
        assert!((bars[1].length - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_viewport_window_stays_inside_the_map() {
        assert_eq!(viewport(100, 0, 10), (0.0, 0.1));
        let (top, height) = viewport(100, 95, 10);
        assert!((top + height - 1.0).abs() < 1e-6);
        assert_eq!(viewport(0, 0, 10), (0.0, 1.0));
    }

    #[test]
    fn clicks_map_to_lines() {
        assert_eq!(line_at(200, 0.0), 0);
        assert_eq!(line_at(200, 0.5), 100);
        assert_eq!(line_at(200, 2.0), 199);
        assert_eq!(line_at(0, 0.5), 0);
    }
}
