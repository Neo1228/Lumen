//! Text-run children of a text value: its characters, lines, boxes and selection.

use accesskit::{Node, NodeId, Rect, Role, TextDirection, TextPosition, TextSelection};
use lumen_ui::{AccessInfo, HitTarget, Scene, TextLine, TextLines};
use unicode_segmentation::UnicodeSegmentation;

use super::nodes::{is_text_input, mask, scaled};
use super::text::{character_lengths, run_position, split_runs, word_starts};
use super::tree::{AccessTree, Built};

/// One run: its bytes of the value and, when the app reported it, its line box.
struct Run<'a> {
    range: std::ops::Range<usize>,
    line: Option<&'a TextLine>,
}

/// The runs of `value`: the reported lines, else one per line break.
fn runs<'a>(value: &str, text: Option<&'a TextLines>) -> Vec<Run<'a>> {
    let reported = text.map_or(&[][..], |text| &text.lines);
    if reported.is_empty() {
        return split_runs(value)
            .into_iter()
            .map(|range| Run { range, line: None })
            .collect();
    }
    let mut out = Vec::with_capacity(reported.len());
    for line in reported {
        let Some(part) = value.get(line.range.clone()) else {
            continue;
        };
        let mut pieces = split_runs(part);
        // The empty run after a final break is the next line's to report.
        if pieces.len() > 1 && pieces.last().is_some_and(std::ops::Range::is_empty) {
            pieces.pop();
        }
        out.extend(pieces.into_iter().map(|piece| Run {
            range: line.range.start + piece.start..line.range.start + piece.end,
            line: Some(line),
        }));
    }
    out
}

/// Width of each grapheme of `text` in the face of `face`, logical px.
fn advances(face: &TextLines, text: &str) -> Vec<f32> {
    text.graphemes(true)
        .map(|cluster| {
            if cluster.ends_with('\n') {
                0.0
            } else {
                width(face, cluster)
            }
        })
        .collect()
}

fn width(face: &TextLines, text: &str) -> f32 {
    match &face.family {
        Some(family) => {
            lumen_input::measure_text_family(text, face.font_size, face.mono, 400, family)
        }
        None => lumen_input::measure_text(text, face.font_size, face.mono, false),
    }
}

/// Box and per-character positions of the run at `range` on `line`.
fn place(
    run: &mut Node,
    value: &str,
    range: &std::ops::Range<usize>,
    line: &TextLine,
    face: &TextLines,
    origin: lumen_ui::Rect,
    scale: f32,
) {
    let before = value.get(line.range.start..range.start).unwrap_or_default();
    let start = origin.x + line.x + advances(face, before).iter().sum::<f32>();
    let widths = advances(face, &value[range.clone()]);
    let height = if line.h > 0.0 { line.h } else { origin.h };
    run.set_bounds(scaled(
        lumen_ui::Rect::new(start, origin.y + line.y, widths.iter().sum(), height),
        scale,
    ));
    let mut at = 0.0;
    let positions: Vec<f32> = widths
        .iter()
        .map(|advance| {
            let here = at;
            at += advance * scale;
            here
        })
        .collect();
    // A cluster too long for one length byte is listed as scalars; positions
    // would no longer match the characters, so they are left out.
    if positions.len() == character_lengths(&value[range.clone()]).len() {
        run.set_text_direction(TextDirection::LeftToRight);
        run.set_character_positions(positions);
        run.set_character_widths(widths.iter().map(|w| w * scale).collect::<Vec<_>>());
    }
}

/// For an element with a text value that is a text input: the text-run children
/// that carry characters and the selection, pushed to `out`. Returns their ids.
pub(super) fn push_text_runs(
    tree: &mut AccessTree,
    scene: &Scene,
    hit: &HitTarget,
    key: &str,
    scale: f32,
    node: &mut Node,
    out: &mut Vec<Built>,
) -> Vec<NodeId> {
    let Some(access) = hit.access.as_deref() else {
        return Vec::new();
    };
    let AccessInfo {
        value: Some(value),
        selection,
        text_lines,
        ..
    } = access
    else {
        return Vec::new();
    };
    if !is_text_input(node.role()) {
        return Vec::new();
    }
    let password = node.role() == Role::PasswordInput;
    let runs = runs(value, text_lines.as_ref());
    if runs.is_empty() {
        return Vec::new();
    }
    let ids: Vec<NodeId> = (0..runs.len()).map(|i| tree.id_for_run(key, i)).collect();
    let whole = scaled(hit.rect, scale);
    let band = (whole.y1 - whole.y0) / runs.len() as f64;
    for (index, Run { range, line }) in runs.iter().enumerate() {
        let text = &value[range.clone()];
        let shown;
        let text = if password {
            shown = mask(text);
            shown.as_str()
        } else {
            text
        };
        let mut run = Node::new(Role::TextRun);
        let placed = line.zip(text_lines.as_ref()).filter(|_| !password);
        if let Some((line, face)) = placed {
            let origin = match &line.anchor {
                Some(anchor) => scene
                    .hits
                    .iter()
                    .find(|other| other.key.as_deref() == Some(anchor.as_str()))
                    .map_or(hit.rect, |other| other.rect),
                None => hit.rect,
            };
            place(&mut run, value, range, line, face, origin, scale);
        } else {
            // No line boxes: one band of the field per run keeps the runs
            // inside the field and in line order.
            run.set_bounds(Rect {
                x0: whole.x0,
                y0: whole.y0 + band * index as f64,
                x1: whole.x1,
                y1: whole.y0 + band * (index + 1) as f64,
            });
        }
        run.set_value(text);
        run.set_character_lengths(character_lengths(text));
        if let Some(starts) = word_starts(text) {
            run.set_word_starts(starts);
        }
        out.push(Built {
            id: ids[index],
            node: run,
            own: Vec::new(),
        });
    }
    if let Some((anchor, focus)) = *selection {
        let ranges: Vec<_> = runs.into_iter().map(|run| run.range).collect();
        let at = |offset: usize| {
            let (run, character_index) = run_position(value, &ranges, offset);
            TextPosition {
                node: ids[run],
                character_index,
            }
        };
        node.set_text_selection(TextSelection {
            anchor: at(anchor),
            focus: at(focus),
        });
    }
    ids
}
