//! Tree-sitter colours for what is on screen: code blocks (still streaming or not), the
//! read-only viewer and diffs. Only what is drawn asks. Small texts are parsed where they are
//! asked for, within a budget per frame; the rest on a worker, and until it answers the last
//! colours stay (a line without any is coloured by the line tokenizer).

mod store;

use super::languages::{identifier_color, is_control_keyword, syntax_lang};
use crate::state::{DiffView, LineKind};
use crate::view::theme::{
    code_cmt, code_control, code_fn, code_kw, code_num, code_str, code_text, code_type,
};
use lumen_core::textlines::TextLines;
use lumen_editor::structural::Grammar;
use lumen_editor::syntax_colour::{
    Highlighter, Limit, LineColours, MAX_BYTES, Outcome, Run, Token, estimated_work, grammar_for,
};
use lumen_framework::Color;
use std::sync::Arc;
use store::{Key, Lines};

pub(in crate::view) use store::{Table, arrived, begin_frame};
#[cfg(test)]
pub(in crate::view) use store::{doom_next_worker, seen};

/// Colours of a fenced block tagged `lang` holding `source`; `live` while it still streams.
/// `None` for a language or size that stays on the tokenizer, and until there are colours.
pub(in crate::view) fn block(lang: &str, source: &str, live: bool) -> Option<Table> {
    let grammar = grammar_for(lang)?;
    // The rows show hidden characters spelled out, so that is the text to read.
    let text = &*lumen_core::visible::reveal(source);
    if text.is_empty() || text.len() > MAX_BYTES {
        return None;
    }
    store::stream(grammar, text, live)
}

/// Colours of the file open in the read-only viewer.
pub(in crate::view) fn file(lang: &str, lines: &Arc<TextLines>) -> Option<Table> {
    let grammar = grammar_for(lang)?;
    if lines.text().len() > MAX_BYTES {
        return None;
    }
    store::whole(
        |key| matches!(key, Key::File(known) if Arc::ptr_eq(known, lines)),
        || Key::File(Arc::clone(lines)),
        || estimated_work(lines.text()),
        || {
            let lines = Arc::clone(lines);
            Box::new(move |limit| whole(grammar, lines.text(), limit))
        },
    )
}

/// Colours of the lines of `diff`, each side of each hunk read as a text of its own.
pub(in crate::view) fn diff(diff: &DiffView) -> Option<Table> {
    if diff.raw.len() > MAX_BYTES {
        return None;
    }
    store::whole(
        |key| matches!(key, Key::Diff(path, raw) if *path == diff.path && *raw == diff.raw),
        || Key::Diff(diff.path.clone(), diff.raw.clone()),
        || estimated_work(&diff.raw),
        || {
            let sides = sides(diff);
            let count = diff.lines.len();
            Box::new(move |limit| diff_lines(&sides, count, limit))
        },
    )
}

/// One side of one hunk: its text and which diff line each of its lines colours.
type Side = (Grammar, String, Vec<Option<usize>>);

fn sides(diff: &DiffView) -> Vec<Side> {
    let mut out = Vec::new();
    for hunk in &diff.hunks {
        let path = diff.line_path(hunk.first);
        let Some(grammar) = path.rsplit_once('.').and_then(|(_, e)| grammar_for(e)) else {
            continue;
        };
        let (mut old, mut new) = (
            (grammar, String::new(), Vec::new()),
            (grammar, String::new(), Vec::new()),
        );
        let push = |side: &mut Side, text: &str, target: Option<usize>| {
            side.1.push_str(text);
            side.1.push('\n');
            side.2.push(target);
        };
        let end = (hunk.first + hunk.len).min(diff.lines.len());
        for (index, line) in diff.lines.iter().enumerate().take(end).skip(hunk.first) {
            match line.kind {
                LineKind::Removed => push(&mut old, &line.text, Some(index)),
                LineKind::Added => push(&mut new, &line.text, Some(index)),
                LineKind::Context => {
                    push(&mut old, &line.text, None);
                    push(&mut new, &line.text, Some(index));
                }
                LineKind::Meta => {}
            }
        }
        out.extend([old, new]);
    }
    out
}

/// The colours of every side, laid on the diff's own lines. `None` when `limit` passed; it
/// holds for all sides together.
fn diff_lines(sides: &[Side], count: usize, limit: Limit) -> (Option<Lines>, u64) {
    let started = std::time::Instant::now();
    let mut out: Lines = vec![None; count];
    let mut spent = 0;
    for (grammar, text, targets) in sides {
        let left = Limit {
            work: limit.work.saturating_sub(spent),
            time: limit.time.saturating_sub(started.elapsed()),
        };
        let (lines, work) = whole(*grammar, text, left);
        spent += work;
        let Some(lines) = lines else {
            return (None, spent);
        };
        for (colours, target) in lines.into_iter().zip(targets) {
            if let Some(slot) = target.and_then(|at| out.get_mut(at)) {
                *slot = colours;
            }
        }
    }
    (Some(out), spent)
}

/// The colours of one whole text and the work they took.
fn whole(grammar: Grammar, text: &str, limit: Limit) -> (Option<Lines>, u64) {
    let Some(mut highlighter) = Highlighter::new(grammar) else {
        return (None, 0);
    };
    let outcome = highlighter.update(text, false, limit);
    let lines = (outcome != Outcome::Overrun).then(|| highlighter.table());
    (lines, highlighter.work())
}

/// The coloured pieces of `row`, which starts `at` bytes into the line `colours` describe.
/// `lang` is the fence tag or file extension.
pub(in crate::view) fn segments(
    lang: &str,
    row: &str,
    at: usize,
    colours: &LineColours,
) -> Vec<(String, Color)> {
    let lang = syntax_lang(lang);
    let mut out: Vec<(String, Color)> = Vec::new();
    let mut push = |text: &str, color: Color| {
        if text.is_empty() {
            return;
        }
        match out.last_mut() {
            Some((last, c)) if *c == color => last.push_str(text),
            _ => out.push((text.to_owned(), color)),
        }
    };
    let mut done = 0;
    for run in colours.0.iter() {
        let start = (run.start as usize).saturating_sub(at).min(row.len());
        let end = (run.end as usize).saturating_sub(at).min(row.len());
        if start >= end || start < done {
            continue;
        }
        let (Some(before), Some(text)) = (row.get(done..start), row.get(start..end)) else {
            continue;
        };
        push(before, code_text());
        push(text, color_of(&lang, *run, text));
        done = end;
    }
    push(row.get(done..).unwrap_or(""), code_text());
    out
}

fn color_of(lang: &str, run: Run, text: &str) -> Color {
    match run.token {
        Token::Plain => code_text(),
        Token::Comment => code_cmt(),
        Token::Str => code_str(),
        Token::Number => code_num(),
        Token::Keyword if is_control_keyword(lang, text) => code_control(),
        Token::Keyword | Token::Tag => code_kw(),
        Token::Identifier => identifier_color(lang, text),
        Token::Function => code_fn(),
        Token::Type => code_type(),
    }
}
