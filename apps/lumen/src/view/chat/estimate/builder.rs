//! Scans message text into a `Shape`, mirroring the markdown block builders.

use super::*;
use crate::view::theme::{
    CONTROL, FS_BODY as BODY, FS_SMALL as LABEL, FS_SMALL as SMALL, SPACE_3XL, SPACE_LG, SPACE_MD,
    SPACE_XS,
};

#[derive(Default)]
pub(super) struct Builder {
    pub(super) fixed: f32,
    pub(super) user_blank: f32,
    pub(super) runs: Vec<Run>,
    pub(super) codes: Vec<Code>,
    pub(super) tables: Vec<Table>,
    /// Trailing margin of the last block (margins collapse into the next block's top).
    pub(super) margin: Option<f32>,
}

impl Builder {
    pub(super) fn run(&mut self, ink: Ink, lane: Lane, inset: f32, line_h: f32) {
        self.runs.push(Run {
            ink,
            lane,
            inset,
            line_h,
        });
    }

    pub(super) fn user(&mut self, text: &str, images: usize) {
        // Bubble: its padding, 16 px under it (the hover row adds its own); an attachment
        // chip row adds its own height above.
        self.fixed += 2.0 * SPACE_LG + 16.0;
        if images > 0 {
            self.fixed += crate::view::chat::messages::ATTACH_ROW_H;
        }
        let body = crate::view::chat::messages::message_body(text);
        if crate::view::chat::messages::reply_quote(text).is_some() {
            // Reply chip line and its bottom margin.
            self.fixed += crate::view::chat::messages::QUOTE_H;
        }
        let mut any = false;
        for line in body.lines() {
            any = true;
            if line.trim().is_empty() {
                self.fixed += LINE_H;
                self.user_blank += LINE_H;
            } else {
                self.run(ink(line, BODY), Lane::Bubble, 0.0, LINE_H);
            }
        }
        if !any {
            self.fixed += LINE_H;
        }
    }

    pub(super) fn note(&mut self, text: &str) {
        self.fixed += 16.0;
        let mut any = false;
        for line in text.lines() {
            any = true;
            if line.trim().is_empty() {
                self.fixed += LINE_H;
            } else {
                // Notes print `*` and `` ` `` literally; the difference is a glyph or two.
                self.run(ink(line, LABEL), Lane::Note, 0.0, LINE_H);
            }
        }
        if !any {
            self.fixed += LINE_H;
        }
    }

    pub(super) fn assistant(&mut self, msg: &Msg, expanded: bool, streaming: bool) {
        let folded = crate::view::chat::messages::worked_fold(msg, streaming).is_some();
        if folded {
            self.fixed += META_TOGGLE_H;
        }
        let shown = !folded || expanded;
        let has_label = msg.thought_secs.is_some() || streaming;
        if shown && (has_label || !msg.thought.is_empty()) {
            self.fixed += META_TOGGLE_H;
            if expanded && !msg.thought.trim().is_empty() {
                self.fixed += SPACE_XS + SPACE_MD;
                for line in msg.thought.trim().lines() {
                    if line.trim().is_empty() {
                        self.fixed += LINE_H;
                    } else {
                        self.run(ink(line, BODY), Lane::Thought, 0.0, LINE_H);
                    }
                }
            }
        }
        if shown && !msg.tools.is_empty() {
            self.fixed += META_TOGGLE_H;
            if expanded {
                self.fixed += crate::view::chat::subagents::estimated_rows_height(&msg.tools);
            } else if streaming {
                self.fixed += crate::view::chat::subagents::estimated_running_height(&msg.tools);
            }
            // The gap under the tool group (`messages`), open or closed.
            self.fixed += 8.0;
        }
        self.fixed += crate::view::chat::messages::DECISION_H * msg.decisions.len() as f32;
        if msg.text.trim().is_empty() && streaming {
            self.fixed += CONTROL;
        } else {
            self.markdown(&msg.text);
        }
        self.fixed += SPACE_3XL;
    }

    /// The 12px top margin a block adds after the previous block's trailing margin.
    pub(super) fn top_margin(&mut self) {
        let before = self.margin.unwrap_or(0.0);
        if before < 12.0 {
            self.fixed += 12.0 - before;
        }
    }

    pub(super) fn markdown(&mut self, text: &str) {
        let lines: Vec<&str> = text.lines().collect();
        let mut at = 0;
        while at < lines.len() {
            let trimmed = lines[at].trim_end();
            at += 1;
            if let Some(rest) = trimmed.strip_prefix("```") {
                let header = !rest.trim().is_empty();
                let lang = rest.trim();
                let mut source = String::new();
                let (mut rows, mut widest) = (0_u32, 0.0_f32);
                while at < lines.len() {
                    let code_line = lines[at];
                    at += 1;
                    if code_line.trim_start().starts_with("```") {
                        break;
                    }
                    // As `parse_blocks` joins them (the key hashes this text).
                    if !source.is_empty() {
                        source.push('\n');
                    }
                    source.push_str(code_line);
                    rows += 1;
                    widest = widest.max(mono_px(code_line, SMALL));
                }
                self.top_margin();
                // `block_seq` of `build_markdown_items` counts the code blocks only.
                let key = stable_key("code.wrap", &source, lang, self.codes.len());
                self.codes.push(Code {
                    rows: rows.max(1),
                    widest,
                    header,
                    key: key.into(),
                    source: source.into(),
                });
                self.fixed += 12.0;
                self.margin = Some(12.0);
                continue;
            }
            if trimmed.trim().is_empty() {
                continue;
            }
            if trimmed.starts_with('#') {
                let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
                let rest = &trimmed[hashes..];
                let heading = rest.trim();
                if hashes <= 6 && !heading.is_empty() && rest.starts_with(char::is_whitespace) {
                    let (size, line_h) = match hashes {
                        1 => (BODY * 1.285_714_3, (BODY * 1.285_714_3 * 1.25).round()),
                        2 => (BODY * 1.142_857_1, (BODY * 1.142_857_1 * 1.25).round()),
                        3 => (BODY * 1.071_428_6, (BODY * 1.071_428_6 * 1.25).round()),
                        _ => (BODY, LINE_H),
                    };
                    if self.margin.is_some() {
                        self.fixed += 10.0;
                    }
                    let mut heading_ink = ink(heading, size);
                    // Headings are semibold.
                    heading_ink.px *= 1.05;
                    self.run(heading_ink, Lane::Heading, 0.0, line_h);
                    self.fixed += 10.0;
                    self.margin = Some(10.0);
                    continue;
                }
            }
            if let Some(quote) = trimmed.strip_prefix('>') {
                let mut total = ink(quote.trim_start(), BODY);
                while let Some(next) = lines.get(at) {
                    let Some(more) = next.trim_end().strip_prefix('>') else {
                        break;
                    };
                    total.add(ink(more.trim_start(), BODY));
                    total.px += ASCII_13[0];
                    at += 1;
                }
                self.top_margin();
                self.fixed += 8.0 + 12.0;
                self.run(total, Lane::Prose, 14.0, LINE_H);
                self.margin = Some(12.0);
                continue;
            }
            if trimmed.contains('|') && lines.get(at).is_some_and(|next| is_table_separator(next)) {
                let header = split_row(trimmed);
                let cols = header.len().max(1);
                let mut cells = Vec::new();
                push_row(&mut cells, &header, cols);
                at += 1;
                while let Some(next) = lines.get(at) {
                    let row = next.trim_end();
                    if row.trim().is_empty() || !row.contains('|') {
                        break;
                    }
                    push_row(&mut cells, &split_row(row), cols);
                    at += 1;
                }
                self.top_margin();
                self.tables.push(Table {
                    cols,
                    cells,
                    last: Cell2::new(None),
                });
                self.fixed += 12.0;
                self.margin = Some(12.0);
                continue;
            }
            if let Some(first) = bullet_item(trimmed) {
                self.run(ink(first.trim(), BODY), Lane::Prose, 20.0, LINE_H);
                let mut items = 1;
                while let Some(more) = lines.get(at).and_then(|next| bullet_item(next.trim_end())) {
                    self.run(ink(more.trim(), BODY), Lane::Prose, 20.0, LINE_H);
                    items += 1;
                    at += 1;
                }
                self.fixed += 3.0 * (items - 1) as f32 + 10.0;
                self.margin = Some(10.0);
                continue;
            }
            if let Some((digits, first)) = ordered_item(trimmed) {
                let mut found = vec![(digits, first)];
                while let Some(more) = lines.get(at).and_then(|next| ordered_item(next.trim_end()))
                {
                    found.push(more);
                    at += 1;
                }
                let widest = found.iter().map(|(digits, _)| *digits).max().unwrap_or(1);
                // "1." is 12 px (the minimum marker cell); every further digit adds a glyph.
                let marker_w = (6.8 * widest as f32 + 3.5).ceil().max(12.0);
                for (_, item) in &found {
                    self.run(ink(item, BODY), Lane::Prose, marker_w + 8.0, LINE_H);
                }
                self.fixed += 3.0 * (found.len() - 1) as f32 + 10.0;
                self.margin = Some(10.0);
                continue;
            }
            let mut paragraph = ink(trimmed.trim(), BODY);
            while let Some(next) = lines.get(at) {
                let next_trimmed = next.trim_end();
                let starts_table = next_trimmed.contains('|')
                    && lines
                        .get(at + 1)
                        .is_some_and(|after| is_table_separator(after));
                if next_trimmed.trim().is_empty()
                    || starts_table
                    || next_trimmed.starts_with("```")
                    || next_trimmed.trim_start().starts_with('#')
                    || next_trimmed.trim_start().starts_with("- ")
                    || next_trimmed.trim_start().starts_with("* ")
                    || next_trimmed.trim_start().starts_with('>')
                    || ordered_item(next_trimmed).is_some()
                {
                    break;
                }
                paragraph.px += ASCII_13[0];
                paragraph.add(ink(next_trimmed.trim(), BODY));
                at += 1;
            }
            self.run(paragraph, Lane::Prose, 0.0, LINE_H);
            self.fixed += 10.0;
            self.margin = Some(10.0);
        }
    }
}
