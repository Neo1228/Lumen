//! One drawn piece of a diff line: its colours and the words the change touched.

use super::rows::Ctx;
use super::*;
use crate::view::theme::{RADIUS_SM, dim, inspector_surface};

impl Ctx<'_> {
    /// The tree-sitter colours of `chunk`, which starts at column `start` of `line`.
    fn pieces(
        &self,
        line: usize,
        lang: &str,
        chunk: &str,
        start: usize,
    ) -> Option<Vec<(String, Color)>> {
        let colours = self.colours.as_ref()?.get(line)?.as_ref()?;
        let text = &self.diff.lines[line].text;
        let at = text
            .char_indices()
            .nth(start)
            .map_or(text.len(), |(at, _)| at);
        // A chunk with hidden characters is drawn spelled out, by the tokenizer.
        let same = text.get(at..)?.starts_with(chunk) && !lumen_core::visible::has_hidden(chunk);
        same.then(|| code::segments(lang, chunk, at, colours))
    }

    /// One drawn piece of a line starting at column `start`, with its changed words marked.
    pub(super) fn chunk(
        &self,
        line: usize,
        chunk: &str,
        start: usize,
        carry: Carry,
        width: f32,
    ) -> El {
        let kind = self.diff.lines[line].kind;
        if kind == LineKind::Meta {
            let text = El::mono(lumen_core::visible::reveal(chunk), FS_CAPTION, dim())
                .italic()
                .size(Size::Fixed(width), Size::Fixed(LINE_H));
            return self.in_row(text, width);
        }
        let filtered = !self.diff.filter_admits(line);
        let lang = file_lang(self.diff.line_path(line));
        let pieces = self.pieces(line, lang, chunk, start);
        let edges = pieces
            .as_deref()
            .map(|pieces| code::code_segment_boundaries(pieces, CODE_SIZE));
        let mut el = match pieces {
            Some(pieces) => code::code_segments_el(pieces, CODE_SIZE, LINE_H),
            None => code_line_el_carried(chunk, lang, carry, CODE_SIZE, LINE_H),
        }
        .size(Size::Fixed(width), Size::Fixed(LINE_H));
        let color = if kind == LineKind::Added {
            self.added()
        } else {
            self.removed()
        };
        let len = chunk.chars().count();
        for range in self.diff.intra.get(&line).into_iter().flatten() {
            let (a, b) = (range.start.max(start), range.end.min(start + len));
            if a >= b {
                continue;
            }
            let x = |col: usize| {
                if let Some(edge) = edges.as_ref().and_then(|e| e.get(col - start)) {
                    return *edge;
                }
                let upto: String = chunk.chars().take(col - start).collect();
                if upto.is_empty() {
                    0.0
                } else {
                    code_line_width(&upto, lang, CODE_SIZE)
                }
            };
            let left = x(a);
            el = el.child(
                row()
                    .size(
                        Size::Fixed((x(b) - left).max(2.0)),
                        Size::Fixed(LINE_H - 2.0),
                    )
                    .radius(RADIUS_SM)
                    .fill(mix_alpha(color, 30.0, 255))
                    .absolute(left, 1.0),
            );
        }
        if filtered {
            // Left in place for context, faded so the chosen author's lines stand out.
            el = el.child(
                row()
                    .size(Size::Fixed(width), Size::Fixed(LINE_H))
                    .fill(mix_alpha(inspector_surface(), 65.0, 255))
                    .absolute(0.0, 0.0),
            );
        }
        self.in_row(el, width)
    }
}
