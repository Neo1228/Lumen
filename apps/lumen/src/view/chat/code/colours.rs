//! Tree-sitter colours for what is on screen: code blocks (still streaming or not), the
//! read-only viewer and diffs. Small texts are parsed where they are asked for; large ones on a
//! worker, and until it answers the last colours stay (a line without any is coloured by the
//! line tokenizer).

use super::languages::{identifier_color, is_control_keyword, syntax_lang};
use crate::state::{DiffView, LineKind};
use crate::view::theme::{
    code_cmt, code_control, code_fn, code_kw, code_num, code_str, code_text, code_type,
};
use lumen_core::textlines::TextLines;
use lumen_editor::structural::Grammar;
use lumen_editor::syntax_colour::{Highlighter, LineColours, MAX_BYTES, Run, Token, grammar_for};
use lumen_framework::Color;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::LocalKey;

/// Most bytes (or work units) dealt with on the interface thread at once.
const SYNC_BYTES: usize = 32 * 1024;
/// Streamed blocks, viewer files and diffs whose colours are kept.
const KEPT: usize = 24;

/// Colours by line; `None` for a line the tokenizer still colours.
pub(in crate::view) type Table = Rc<Vec<Option<LineColours>>>;

/// A value that a worker may still be computing.
enum Later<T> {
    Here(T),
    Away(Receiver<T>),
}

fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Later<T> {
    let (sender, receiver) = mpsc::channel();
    lumen_core::jobs::spawn_counted(move || {
        // The receiver goes away with its slot; the result is then not wanted.
        let _ = sender.send(work());
        lumen_framework::wake();
    });
    Later::Away(receiver)
}

/// Take what the worker sent. `false` while there is nothing yet.
fn arrived<T>(later: &mut Later<T>) -> bool {
    let Later::Away(receiver) = later else {
        return true;
    };
    match receiver.try_recv() {
        Ok(value) => {
            *later = Later::Here(value);
            true
        }
        Err(TryRecvError::Empty | TryRecvError::Disconnected) => false,
    }
}

/// One text that may grow: a fenced block of a reply.
struct Stream {
    grammar: Grammar,
    text: String,
    highlighter: Later<Option<Box<Highlighter>>>,
    table: Table,
}

thread_local! {
    static STREAMS: RefCell<Vec<Stream>> = const { RefCell::new(Vec::new()) };
    static FILES: Cache<Arc<TextLines>> = const { RefCell::new(Vec::new()) };
    static DIFFS: Cache<String> = const { RefCell::new(Vec::new()) };
}

/// A [`Table`] before it is shared: what a worker can send.
type Lines = Vec<Option<LineColours>>;

/// Whole texts coloured once, newest last.
type Cache<K> = RefCell<Vec<(K, Colouring)>>;

/// A whole text's colours, or the worker computing them.
enum Colouring {
    Done(Table),
    Running(Later<Lines>),
}

/// Colours of a fenced block tagged `lang` holding `source`; `live` while it still streams.
/// `None` for a language or size that stays on the tokenizer.
pub(in crate::view) fn block(lang: &str, source: &str, live: bool) -> Option<Table> {
    let grammar = grammar_for(lang)?;
    // The rows show hidden characters spelled out, so that is the text to read.
    let text = &*lumen_core::visible::reveal(source);
    if text.is_empty() || text.len() > MAX_BYTES {
        return None;
    }
    STREAMS.with_borrow_mut(|streams| {
        let known = streams
            .iter()
            .enumerate()
            .filter(|(_, s)| s.grammar == grammar && text.starts_with(&s.text))
            .max_by_key(|(_, s)| s.text.len())
            .map(|(at, _)| at);
        let mut stream = match known {
            Some(at) => streams.remove(at),
            None => Stream {
                grammar,
                text: String::new(),
                highlighter: Later::Here(Highlighter::new(grammar).map(Box::new)),
                table: Table::default(),
            },
        };
        text.clone_into(&mut stream.text);
        advance(&mut stream, live);
        let table = Rc::clone(&stream.table);
        if streams.len() >= KEPT {
            streams.remove(0);
        }
        streams.push(stream);
        Some(table)
    })
}

fn advance(stream: &mut Stream, live: bool) {
    let was_away = matches!(stream.highlighter, Later::Away(_));
    if !arrived(&mut stream.highlighter) {
        return;
    }
    let Later::Here(Some(highlighter)) = &mut stream.highlighter else {
        return;
    };
    if was_away {
        stream.table = Rc::new(highlighter.table());
    }
    if !highlighter.needs_parse(&stream.text, live) {
        return;
    }
    if highlighter.pending_cost(&stream.text) <= SYNC_BYTES {
        highlighter.update(&stream.text, live);
        stream.table = Rc::new(highlighter.table());
    } else if let Later::Here(Some(mut highlighter)) =
        std::mem::replace(&mut stream.highlighter, Later::Here(None))
    {
        let text = stream.text.clone();
        stream.highlighter = away(move || {
            highlighter.update(&text, live);
            Some(highlighter)
        });
    }
}

/// Colours of the file open in the read-only viewer.
pub(in crate::view) fn file(lang: &str, lines: &Arc<TextLines>) -> Option<Table> {
    let grammar = grammar_for(lang)?;
    let size = lines.text().len();
    if size > MAX_BYTES {
        return None;
    }
    kept(
        &FILES,
        |key| Arc::ptr_eq(key, lines),
        || Arc::clone(lines),
        size,
        || {
            let lines = Arc::clone(lines);
            move || whole(grammar, lines.text())
        },
    )
}

/// Colours of the lines of `diff`, each side of each hunk read as a text of its own.
pub(in crate::view) fn diff(diff: &DiffView) -> Option<Table> {
    let size = diff.raw.len();
    if size > MAX_BYTES {
        return None;
    }
    kept(
        &DIFFS,
        |raw| *raw == diff.raw,
        || diff.raw.clone(),
        size,
        || {
            let sides = sides(diff);
            let count = diff.lines.len();
            move || {
                let mut out: Lines = vec![None; count];
                for (grammar, text, targets) in sides {
                    for (colours, target) in whole(grammar, &text).into_iter().zip(targets) {
                        if let Some(slot) = target.and_then(|at| out.get_mut(at)) {
                            *slot = colours;
                        }
                    }
                }
                out
            }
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

fn whole(grammar: Grammar, text: &str) -> Lines {
    let Some(mut highlighter) = Highlighter::new(grammar) else {
        return Vec::new();
    };
    highlighter.update(text, false);
    highlighter.table()
}

/// The table for the entry `is` picks, computing it (on a worker when `size` is large) the
/// first time. `None` while the worker runs.
fn kept<K, W: FnOnce() -> Lines + Send + 'static>(
    cache: &'static LocalKey<Cache<K>>,
    is: impl Fn(&K) -> bool,
    key: impl FnOnce() -> K,
    size: usize,
    work: impl FnOnce() -> W,
) -> Option<Table> {
    cache.with_borrow_mut(|entries| {
        let at = match entries.iter().position(|(k, _)| is(k)) {
            Some(at) => at,
            None => {
                if entries.len() >= KEPT {
                    entries.remove(0);
                }
                let work = work();
                let colouring = if size <= SYNC_BYTES {
                    Colouring::Done(Rc::new(work()))
                } else {
                    Colouring::Running(away(work))
                };
                entries.push((key(), colouring));
                entries.len() - 1
            }
        };
        let (_, colouring) = entries.get_mut(at)?;
        if let Colouring::Running(later) = colouring
            && arrived(later)
            && let Later::Here(lines) = later
        {
            *colouring = Colouring::Done(Rc::new(std::mem::take(lines)));
        }
        match colouring {
            Colouring::Done(table) => Some(Rc::clone(table)),
            Colouring::Running(_) => None,
        }
    })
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
