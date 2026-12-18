//! Find / replace in the open file, go to line, and the bar they share (Cmd+F, Cmd+Opt+F, Cmd+L).

use std::cell::RefCell;
use std::ops::Range;

use lumen_input::{Chord, ChordKey, KeyInput};

use lumen_editor::search::{FindOptions, Finder, MAX_HIGHLIGHTS};

use super::*;
use crate::State;
use crate::status::StatusMessage;

/// Which bar is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    Find,
    Replace,
    GotoLine,
    /// New name for a language-server rename.
    Rename,
}

impl BarKind {
    fn searches(self) -> bool {
        matches!(self, Self::Find | Self::Replace)
    }
}

/// Which input of the bar takes typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarField {
    Query,
    Replacement,
}

/// The find / replace / go-to-line bar above the editor text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorBar {
    pub kind: BarKind,
    pub focus: BarField,
    pub query: String,
    pub replacement: String,
    pub goto: String,
    pub options: FindOptions,
    /// A query the engine rejected (regex syntax, too complex).
    pub error: Option<String>,
}

/// What the view needs of the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarView {
    pub bar: EditorBar,
    /// 1-based index of the current match and the number of matches (`capped` when truncated).
    pub current: Option<usize>,
    pub total: usize,
    pub capped: bool,
}

/// Matches of the active pattern in the current text, kept until the text or the pattern moves.
#[derive(Debug, Default)]
pub(crate) struct MatchCache {
    key: String,
    rev: u64,
    pub(crate) ranges: Vec<Range<usize>>,
    pub(crate) capped: bool,
    pub(crate) error: Option<String>,
}

pub(crate) type SharedMatches = RefCell<MatchCache>;

/// What the bar's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    Next,
    Previous,
    Replace,
    ReplaceAll,
    ToggleCase,
    ToggleWord,
    ToggleRegex,
    FocusQuery,
    FocusReplacement,
    Close,
}

/// What the cache highlights: the find bar's query, or Vim's own search.
enum MatchSpec {
    /// (cache key, builder) for the bar's query.
    Bar(String, Box<dyn Fn() -> Result<Finder, String>>),
    /// (cache key) for Vim's pattern, matched by the engine so `\v` and `\zs` work.
    Vim(String),
}

impl State {
    /// A press on one of the bar's controls.
    pub fn bar_action(&mut self, action: BarAction) {
        match action {
            BarAction::Next => self.find_step(true),
            BarAction::Previous => self.find_step(false),
            BarAction::Replace => self.replace_current(),
            BarAction::ReplaceAll => self.replace_all_matches(),
            BarAction::ToggleCase | BarAction::ToggleWord | BarAction::ToggleRegex => {
                if let Some(bar) = self.tools.bar.as_mut() {
                    match action {
                        BarAction::ToggleCase => {
                            bar.options.case_sensitive = !bar.options.case_sensitive
                        }
                        BarAction::ToggleWord => bar.options.whole_word = !bar.options.whole_word,
                        _ => bar.options.regex = !bar.options.regex,
                    }
                }
                self.refresh_bar_matches();
                self.after_query_change();
            }
            BarAction::FocusQuery | BarAction::FocusReplacement => {
                if let Some(bar) = self.tools.bar.as_mut() {
                    bar.focus = if action == BarAction::FocusQuery {
                        BarField::Query
                    } else {
                        BarField::Replacement
                    };
                }
            }
            BarAction::Close => {
                self.close_bar();
                self.status = StatusMessage::info("Editing");
            }
        }
    }

    /// Open the find, replace, go-to-line or rename bar (the editor's header buttons).
    pub fn open_editor_bar(&mut self, kind: BarKind) {
        if kind == BarKind::Rename {
            self.lsp_rename_command("");
        } else {
            self.open_bar(kind);
        }
    }

    pub(crate) fn open_bar(&mut self, kind: BarKind) {
        if self.editor.is_none() {
            return;
        }
        let selected = self.editor.as_ref().and_then(|editor| {
            let anchor = editor.anchor?;
            let (a, b) = (anchor.min(editor.cursor), anchor.max(editor.cursor));
            let picked = editor.text.get(a..b)?;
            (!picked.contains('\n') && !picked.is_empty()).then(|| picked.to_owned())
        });
        let previous = self.tools.bar.take();
        let mut bar = previous.unwrap_or_else(|| EditorBar {
            kind,
            focus: BarField::Query,
            query: self.tools.last_query.clone(),
            replacement: self.tools.last_replacement.clone(),
            goto: String::new(),
            options: self.tools.last_find_options,
            error: None,
        });
        bar.kind = kind;
        bar.focus = BarField::Query;
        if let Some(selected) = selected.filter(|_| kind.searches()) {
            bar.query = selected;
        }
        if kind == BarKind::Rename {
            bar.query = self.word_at_caret();
        }
        bar.goto.clear();
        self.tools.bar = Some(bar);
        self.refresh_bar_matches();
        self.status = StatusMessage::from(match kind {
            BarKind::Find => "Find · Enter next · Shift+Enter previous · Esc closes".to_owned(),
            BarKind::Replace => format!(
                "Replace · Enter replaces · {}+Enter replaces all",
                crate::os::mod_name()
            ),
            BarKind::GotoLine => "Go to line · type a number, Enter jumps".to_owned(),
            BarKind::Rename => "Rename symbol · type the new name, Enter applies".to_owned(),
        });
    }

    /// The identifier under (or just before) the caret.
    pub(crate) fn word_at_caret(&self) -> String {
        let Some(editor) = self.editor.as_ref() else {
            return String::new();
        };
        let text = &editor.text;
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut start = editor.cursor.min(text.len());
        while let Some(prev) = text[..start].chars().next_back().filter(|c| word(*c)) {
            start -= prev.len_utf8();
        }
        let mut end = editor.cursor.min(text.len());
        while let Some(next) = text[end..].chars().next().filter(|c| word(*c)) {
            end += next.len_utf8();
        }
        text[start..end].to_owned()
    }

    pub(crate) fn close_bar(&mut self) {
        if let Some(bar) = self.tools.bar.take() {
            self.tools.last_query = bar.query;
            self.tools.last_replacement = bar.replacement;
            self.tools.last_find_options = bar.options;
        }
        self.tools.matches.replace(MatchCache::default());
    }

    pub fn editor_bar(&self) -> Option<BarView> {
        let bar = self.tools.bar.clone()?;
        let (current, total, capped) = if !bar.kind.searches() {
            (None, 0, false)
        } else {
            let cache = self.matches();
            let cursor = self.editor.as_ref().map_or(0, |e| e.cursor);
            let anchor = self.editor.as_ref().and_then(|e| e.anchor);
            let selected_start = anchor.map(|a| a.min(cursor)).unwrap_or(cursor);
            let current = cache
                .ranges
                .iter()
                .position(|r| r.start == selected_start && anchor.is_some())
                .map(|i| i + 1);
            (current, cache.ranges.len(), cache.capped)
        };
        Some(BarView {
            bar,
            current,
            total,
            capped,
        })
    }

    /// Matches of whatever should be highlighted now: the bar's query, else Vim's search.
    pub(crate) fn matches(&self) -> std::cell::Ref<'_, MatchCache> {
        let rev = self.tools.text_rev;
        let spec: Option<MatchSpec> = match (&self.tools.bar, self.vim_mode) {
            (Some(bar), _) if bar.kind.searches() && !bar.query.is_empty() => {
                let (query, options) = (bar.query.clone(), bar.options);
                Some(MatchSpec::Bar(
                    format!("bar\u{0}{query}\u{0}{options:?}"),
                    Box::new(move || Finder::new(&query, options).map_err(|e| e.to_string())),
                ))
            }
            (None, true) => self
                .tools
                .vim
                .highlight_pattern()
                .map(|(pattern, ic, scs)| {
                    MatchSpec::Vim(format!("vim\u{0}{pattern}\u{0}{ic}{scs}"))
                }),
            _ => None,
        };
        {
            let mut cache = self.tools.matches.borrow_mut();
            match (&spec, self.editor.as_ref()) {
                (Some(MatchSpec::Bar(key, build)), Some(editor)) => {
                    if cache.key != *key || cache.rev != rev {
                        *cache = match build() {
                            Ok(finder) => {
                                let ranges = finder.ranges(&editor.text);
                                MatchCache {
                                    key: key.clone(),
                                    rev,
                                    capped: ranges.len() >= MAX_HIGHLIGHTS,
                                    ranges,
                                    error: None,
                                }
                            }
                            Err(error) => MatchCache {
                                key: key.clone(),
                                rev,
                                error: Some(error),
                                ..MatchCache::default()
                            },
                        };
                    }
                }
                (Some(MatchSpec::Vim(key)), Some(editor)) => {
                    if cache.key != *key || cache.rev != rev {
                        let found = self
                            .tools
                            .vim
                            .highlight_ranges(&editor.text, MAX_HIGHLIGHTS);
                        *cache = MatchCache {
                            key: key.clone(),
                            rev,
                            capped: found
                                .as_ref()
                                .is_some_and(|ranges| ranges.len() >= MAX_HIGHLIGHTS),
                            ranges: found.unwrap_or_default(),
                            error: None,
                        };
                    }
                }
                _ => {
                    if !cache.key.is_empty() {
                        *cache = MatchCache::default();
                    }
                }
            }
        }
        self.tools.matches.borrow()
    }

    fn refresh_bar_matches(&mut self) {
        let error = self.matches().error.clone();
        if let Some(bar) = self.tools.bar.as_mut() {
            bar.error = error;
        }
    }

    /// Select match number `index` (0-based) and scroll to it.
    fn select_match(&mut self, range: Range<usize>) {
        if self.vim_mode {
            // Vim has no selection model outside Visual mode: put the cursor on the match.
            if let Some(editor) = self.editor.as_mut() {
                editor.cursor = range.start;
                editor.anchor = Some(range.end);
            }
            self.sync_editor_view(false);
            self.ensure_editor_caret_visible();
            return;
        }
        self.edit_buffer(|field| field.select(range));
    }

    /// Next (or previous) match from the caret, wrapping.
    pub(crate) fn find_step(&mut self, forward: bool) {
        let Some(bar) = self.tools.bar.as_ref() else {
            return;
        };
        let query = bar.query.clone();
        let options = bar.options;
        if query.is_empty() {
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let Ok(finder) = Finder::new(&query, options) else {
            return;
        };
        let selection = editor
            .anchor
            .map(|a| (a.min(editor.cursor), a.max(editor.cursor)));
        let found = if forward {
            let from = selection.map_or(editor.cursor, |(_, end)| end);
            // A zero-width match must not stick: start one character on.
            finder.next(&editor.text, from)
        } else {
            let before = selection.map_or(editor.cursor, |(start, _)| start);
            finder.previous(&editor.text, before)
        };
        match found {
            Some((found, wrapped)) => {
                self.select_match(found.range());
                self.status = StatusMessage::from(if wrapped {
                    format!("Find · wrapped around · {}", self.match_position_text())
                } else {
                    format!("Find · {}", self.match_position_text())
                });
            }
            None => self.status = StatusMessage::info(format!("Find · no match for {query}")),
        }
    }

    fn match_position_text(&self) -> String {
        match self.editor_bar() {
            Some(view) => match view.current {
                Some(current) => format!(
                    "{current} of {}{}",
                    view.total,
                    if view.capped { "+" } else { "" }
                ),
                None => format!("{} matches", view.total),
            },
            None => String::new(),
        }
    }

    /// Replace the selected match (or move to the next one when nothing is selected).
    pub(crate) fn replace_current(&mut self) {
        let Some(bar) = self.tools.bar.clone() else {
            return;
        };
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let Ok(finder) = Finder::new(&bar.query, bar.options) else {
            return;
        };
        let Some(anchor) = editor.anchor else {
            self.find_step(true);
            return;
        };
        let (start, end) = (anchor.min(editor.cursor), anchor.max(editor.cursor));
        // Re-run the match at the selection so `$1` fills from the right captures.
        let text = &editor.text;
        let replacement = match finder.regex().find_at(text, start) {
            Ok(Some(found)) if found.start == start && found.end == end => {
                finder.regex().expand(text, &found, &bar.replacement)
            }
            _ => {
                self.find_step(true);
                return;
            }
        };
        self.replace_range(start..end, &replacement);
        self.find_step(true);
        self.status = StatusMessage::success("Replaced · ".to_owned() + &self.status);
    }

    /// Replace every match; one undo step.
    pub(crate) fn replace_all_matches(&mut self) {
        let Some(bar) = self.tools.bar.clone() else {
            return;
        };
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let Ok(finder) = Finder::new(&bar.query, bar.options) else {
            return;
        };
        let (new_text, count) =
            finder.replace_within(&editor.text, 0..editor.text.len(), &bar.replacement);
        if count == 0 {
            self.status = StatusMessage::info(format!("Replace · no match for {}", bar.query));
            return;
        }
        let len = editor.text.len();
        self.replace_range(0..len, &new_text);
        self.status = StatusMessage::success(format!(
            "Replaced {count} match{}",
            if count == 1 { "" } else { "es" }
        ));
    }

    /// Replace `range` of the buffer with `with` as one undoable step, in either editing mode.
    pub(crate) fn replace_range(&mut self, range: Range<usize>, with: &str) {
        if self.vim_mode {
            let cursor = range.start + with.len();
            self.vim_external_edit(|buf| {
                buf.replace(range, with);
                buf.cursor = cursor;
            });
        } else {
            self.edit_buffer(|field| {
                field.select(range);
                field.paste(with)
            });
        }
    }

    pub(super) fn goto_line(&mut self, text: &str) {
        let (line_part, col_part) = text.split_once(':').unwrap_or((text, ""));
        let Ok(line) = line_part.trim().parse::<usize>() else {
            self.status = StatusMessage::info(format!("Go to line: `{text}` is not a line number"));
            return;
        };
        let col = col_part.trim().parse::<usize>().unwrap_or(1).max(1);
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let total = editor.text.matches('\n').count() + usize::from(!editor.text.ends_with('\n'));
        let line = line.clamp(1, total.max(1));
        let mut start = 0;
        for _ in 1..line {
            start = editor.text[start..]
                .find('\n')
                .map_or(start, |i| start + i + 1);
        }
        let at = boundary::at_column(&editor.text, start, col - 1);
        if self.vim_mode {
            if let Some(editor) = self.editor.as_mut() {
                editor.cursor = at;
            }
            self.sync_editor_view(false);
            self.ensure_editor_caret_visible();
        } else {
            self.edit_buffer(|field| field.move_to(at, false));
        }
        self.status = StatusMessage::info(format!("Line {line} of {total}"));
    }

    /// Keys while the bar is open. Returns whether the key was consumed.
    pub(super) fn bar_key(&mut self, key: &KeyInput) -> bool {
        let Some(bar) = self.tools.bar.as_mut() else {
            return false;
        };
        let kind = bar.kind;
        match key {
            KeyInput::Escape => {
                self.close_bar();
                self.status = StatusMessage::info("Editing");
            }
            KeyInput::Text(text) => {
                let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                match (kind, bar.focus) {
                    (BarKind::GotoLine, _) => {
                        if clean.chars().all(|c| c.is_ascii_digit() || c == ':') {
                            bar.goto.push_str(&clean);
                        }
                    }
                    (_, BarField::Query) => bar.query.push_str(&clean),
                    (_, BarField::Replacement) => bar.replacement.push_str(&clean),
                }
                if kind.searches() {
                    self.refresh_bar_matches();
                    self.after_query_change();
                }
            }
            KeyInput::Backspace => {
                let target = match (kind, bar.focus) {
                    (BarKind::GotoLine, _) => &mut bar.goto,
                    (_, BarField::Query) => &mut bar.query,
                    (_, BarField::Replacement) => &mut bar.replacement,
                };
                let cut = boundary::prev(target, target.len());
                target.truncate(cut);
                if kind.searches() {
                    self.refresh_bar_matches();
                    self.after_query_change();
                }
            }
            KeyInput::Tab | KeyInput::BackTab if kind == BarKind::Replace => {
                bar.focus = match bar.focus {
                    BarField::Query => BarField::Replacement,
                    BarField::Replacement => BarField::Query,
                };
            }
            KeyInput::Enter => match (kind, bar.focus) {
                (BarKind::GotoLine, _) => {
                    let target = std::mem::take(&mut bar.goto);
                    self.close_bar();
                    self.goto_line(&target);
                }
                (BarKind::Rename, _) => {
                    let name = std::mem::take(&mut bar.query);
                    self.close_bar();
                    self.lsp_rename(&name);
                }
                (BarKind::Replace, BarField::Replacement) => self.replace_current(),
                _ => self.find_step(true),
            },
            KeyInput::Newline => self.find_step(false),
            KeyInput::Down => self.find_step(true),
            KeyInput::Up => self.find_step(false),
            KeyInput::Left | KeyInput::Right | KeyInput::Home | KeyInput::End => {}
            // Clipboard, undo and the rest act on the buffer behind the bar.
            _ => return false,
        }
        true
    }

    /// While typing a query the first match from the caret is shown.
    fn after_query_change(&mut self) {
        let Some(bar) = self.tools.bar.as_ref() else {
            return;
        };
        if !bar.kind.searches() || bar.query.is_empty() {
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let start = editor
            .anchor
            .map_or(editor.cursor, |a| a.min(editor.cursor));
        let Ok(finder) = Finder::new(&bar.query, bar.options) else {
            return;
        };
        if let Some((found, _)) = finder.next(&editor.text, start) {
            self.select_match(found.range());
        }
        self.status = StatusMessage::info(format!("Find · {}", self.match_position_text()));
    }

    /// Chords for find, replace and go-to-line. Returns whether the chord was consumed.
    pub(super) fn find_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        let ChordKey::Char(ch) = chord.key else {
            if chord.key == ChordKey::Enter && mods.cmd && self.tools.bar.is_some() {
                self.replace_all_matches();
                return true;
            }
            return false;
        };
        if !mods.cmd {
            return false;
        }
        match (ch, mods.shift, mods.alt) {
            ('f', false, false) => self.open_bar(BarKind::Find),
            ('f', false, true) => self.open_bar(BarKind::Replace),
            ('l', false, false) => self.open_bar(BarKind::GotoLine),
            ('g', shift, false)
                if self.tools.bar.is_some() || !self.tools.last_query.is_empty() =>
            {
                if self.tools.bar.is_none() {
                    self.open_bar(BarKind::Find);
                }
                self.find_step(!shift);
            }
            ('c' | 'w' | 'r', false, true) if self.tools.bar.is_some() => {
                if let Some(bar) = self.tools.bar.as_mut() {
                    match ch {
                        'c' => bar.options.case_sensitive = !bar.options.case_sensitive,
                        'w' => bar.options.whole_word = !bar.options.whole_word,
                        _ => bar.options.regex = !bar.options.regex,
                    }
                }
                self.refresh_bar_matches();
                self.after_query_change();
            }
            _ => return false,
        }
        true
    }
}
