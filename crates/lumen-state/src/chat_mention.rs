//! Composer `@` file mention popup: while the caret sits in an `@token`, the workspace file index
//! is ranked with the Quick Open fuzzy scorer and the best rows are offered. Up/Down select,
//! Tab/Enter insert `@path `, Escape dismisses until the token changes.

use std::cell::RefCell;

use lumen_input::KeyInput;

use crate::State;

/// Rows offered at once.
pub const MENTION_ROWS: usize = 8;

/// One file the popup offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionRow {
    /// Workspace-relative path inserted after `@`.
    pub path: String,
    /// Last path segment.
    pub name: String,
    /// Parent folder (empty for a root file).
    pub dir: String,
}

#[derive(Debug, Default)]
pub(crate) struct MentionPopupState {
    selected: usize,
    /// Token (start offset, text) that Escape dismissed.
    dismissed: Option<(usize, String)>,
    /// Query the selection belongs to; a new query resets the selection.
    last_query: Option<String>,
    /// Rows for (query, indexed path count, recent count).
    cache: RefCell<Option<(MentionCacheKey, Vec<MentionRow>)>>,
}

/// Cache key: (query, indexed path count, recent count).
type MentionCacheKey = (String, usize, usize);

/// The `@token` around byte offset `caret`: `(start, end, query)` where `query` is the text between
/// the `@` and the caret. The `@` must start the text or follow whitespace or an opening bracket.
#[must_use]
pub fn mention_token_at(text: &str, caret: usize) -> Option<(usize, usize, String)> {
    let caret = caret.min(text.len());
    if !text.is_char_boundary(caret) {
        return None;
    }
    let before = &text[..caret];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, ch)| !ch.is_whitespace())
        .last()
        .map(|(at, _)| at)?;
    if !text[start..].starts_with('@') {
        return None;
    }
    let preceded_ok = start == 0
        || text[..start]
            .chars()
            .next_back()
            .is_some_and(|prev| prev.is_whitespace() || matches!(prev, '`' | '(' | '[' | '{'));
    if !preceded_ok {
        return None;
    }
    let end = text[caret..]
        .find(char::is_whitespace)
        .map_or(text.len(), |at| caret + at);
    Some((start, end, text[start + 1..caret].to_owned()))
}

impl State {
    pub(crate) fn mention_token(&self) -> Option<(usize, usize, String)> {
        if !self.composer.preedit.is_empty() || self.chats.searching {
            return None;
        }
        let token = mention_token_at(&self.composer.draft, self.composer.cursor)?;
        if let Some((at, text)) = &self.composer.mention_popup.dismissed
            && *at == token.0
            && *text == self.composer.draft[token.0..token.1]
        {
            return None;
        }
        Some(token)
    }

    /// Whether an `@token` is active (even when no row matches it yet).
    #[must_use]
    pub fn mention_popup_active(&self) -> bool {
        self.mention_token().is_some()
    }

    /// The text typed after the `@` (up to the caret), empty without a token.
    #[must_use]
    pub fn mention_query(&self) -> String {
        self.mention_token()
            .map(|(_, _, query)| query)
            .unwrap_or_default()
    }

    /// True while an `@token` is being typed but the workspace index is still being built.
    #[must_use]
    pub fn mention_popup_loading(&self) -> bool {
        self.mention_token().is_some() && !self.mention_index_ready()
    }

    fn mention_index_ready(&self) -> bool {
        if self.active_remote_chat().is_some() {
            return self.remote_mention_paths(&self.mention_query()).is_some();
        }
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        self.palette.quick_root.as_deref() == Some(root.as_path())
    }

    /// Files matching the `@token` at the caret, best first (empty when there is no token, the
    /// popup was dismissed or the index is not ready).
    #[must_use]
    pub fn mention_popup_rows(&self) -> Vec<MentionRow> {
        let Some((_, _, query)) = self.mention_token() else {
            return Vec::new();
        };
        if !self.mention_index_ready() {
            return Vec::new();
        }
        if self.active_remote_chat().is_some() {
            return self
                .remote_mention_paths(&query)
                .unwrap_or_default()
                .iter()
                .filter(|path| !path.chars().any(char::is_whitespace))
                .take(MENTION_ROWS)
                .map(|path| {
                    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                    MentionRow {
                        name: name.to_owned(),
                        dir: dir.to_owned(),
                        path: path.clone(),
                    }
                })
                .collect();
        }
        let key = (
            query.clone(),
            self.palette.quick_index.tracked.len() + self.palette.quick_index.ignored.len(),
            self.ws.recent_files.len(),
        );
        if let Some((cached, rows)) = &*self.composer.mention_popup.cache.borrow()
            && *cached == key
        {
            return rows.clone();
        }
        let rows: Vec<MentionRow> = lumen_workspace::quick::rank(
            &self.palette.quick_index,
            &query,
            &self.ws.recent_files,
            MENTION_ROWS * 4,
        )
        .into_iter()
        // A path with whitespace cannot be written as one `@token`.
        .filter(|path| !path.chars().any(char::is_whitespace))
        .take(MENTION_ROWS)
        .map(|path| {
            let (dir, name) = path
                .rsplit_once('/')
                .map_or(("", path.as_str()), |(dir, name)| (dir, name));
            MentionRow {
                name: name.to_owned(),
                dir: dir.to_owned(),
                path: path.clone(),
            }
        })
        .collect();
        *self.composer.mention_popup.cache.borrow_mut() = Some((key, rows.clone()));
        rows
    }

    /// Selected row index (clamped to the current rows).
    #[must_use]
    pub fn mention_popup_selected(&self) -> usize {
        let len = self.mention_popup_rows().len();
        self.composer
            .mention_popup
            .selected
            .min(len.saturating_sub(1))
    }

    /// Insert row `index` in place of the token at the caret.
    pub fn mention_popup_accept(&mut self, index: usize) {
        let Some((start, end, _)) = self.mention_token() else {
            return;
        };
        let Some(row) = self.mention_popup_rows().get(index).cloned() else {
            return;
        };
        let insert = format!("@{} ", row.path);
        // A space that already follows the token is reused.
        let end = if self.composer.draft[end..].starts_with(' ') {
            end + 1
        } else {
            end
        };
        self.edit_draft(|field| {
            field.select(start..end);
            field.insert(&insert);
        });
        self.composer.mention_popup.selected = 0;
        self.composer.mention_popup.last_query = None;
        self.focus_composer();
    }

    /// Keys while the popup lists rows: Up/Down select, Tab/Enter accept, Escape dismiss.
    pub(crate) fn mention_popup_key(&mut self, key: &KeyInput) -> bool {
        let len = self.mention_popup_rows().len();
        if len == 0 {
            // The loading panel is still a popup: Escape dismisses its token.
            if matches!(key, KeyInput::Escape)
                && let Some((start, end, _)) = self.mention_token()
            {
                self.composer.mention_popup.dismissed =
                    Some((start, self.composer.draft[start..end].to_owned()));
                self.composer.mention_popup.selected = 0;
                return true;
            }
            return false;
        }
        let current = self.composer.mention_popup.selected.min(len - 1);
        match key {
            KeyInput::Up => {
                self.composer.mention_popup.selected =
                    if current == 0 { len - 1 } else { current - 1 };
                true
            }
            KeyInput::Down => {
                self.composer.mention_popup.selected = (current + 1) % len;
                true
            }
            KeyInput::Tab | KeyInput::Enter => {
                self.mention_popup_accept(current);
                true
            }
            KeyInput::Escape => {
                if let Some((start, end, _)) = self.mention_token() {
                    self.composer.mention_popup.dismissed =
                        Some((start, self.composer.draft[start..end].to_owned()));
                }
                self.composer.mention_popup.selected = 0;
                true
            }
            _ => false,
        }
    }

    /// Tick step: start the workspace index when an `@token` needs it, and reset the selection when
    /// the query changed. True when the view should repaint.
    pub(crate) fn poll_mention_popup(&mut self) -> bool {
        let Some((_, _, query)) = self.mention_token() else {
            if self.composer.mention_popup.last_query.take().is_some() {
                self.composer.mention_popup.selected = 0;
                return true;
            }
            return false;
        };
        let mut changed = false;
        if self.composer.mention_popup.last_query.as_deref() != Some(query.as_str()) {
            self.composer.mention_popup.last_query = Some(query);
            self.composer.mention_popup.selected = 0;
            changed = true;
        }
        if !self.mention_index_ready() {
            let root = lumen_common::paths::canonicalize(&self.ws.cwd)
                .unwrap_or_else(|_| self.ws.cwd.clone());
            self.start_quick_job(&root, false);
            changed = true;
        }
        changed
    }
}

impl State {
    fn scene_mention_files(&mut self, draft: &str, files: &[&str]) {
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        self.palette.quick_index.tracked = files.iter().map(|file| (*file).to_string()).collect();
        self.palette.quick_index.ignored.clear();
        self.palette.quick_root = Some(root);
        self.composer.draft = draft.into();
        self.composer.caret_to_end();
        self.composer.mention_popup.selected = 0;
    }

    /// Scene: very long file names and deep folders, many rows.
    pub(crate) fn scene_mention_popup_long(&mut self) {
        self.scene_mention_files(
            "see @re",
            &[
                "crates/lumen-integrations/src/forge/release_engineering_checklist_for_every_platform.rs",
                "docs/development/release-notes-for-the-cross-platform-installer-rework.md",
                "README.md",
                "src/a/very/deeply/nested/folder/structure/that/goes/on/forever/readme_extra_long_file_name.txt",
                "crates/lumen-state/src/recent_files_with_an_extremely_long_module_name_here.rs",
                "re.rs",
            ],
        );
        self.composer.mention_popup.selected = 1;
    }

    /// Scene: Korean file names.
    pub(crate) fn scene_mention_popup_ko(&mut self) {
        self.set_language(crate::Lang::Ko);
        self.scene_mention_files(
            "@문서",
            &[
                "문서/아키텍처-결정-기록-요약-초안-버전-이십사-번째-검토본.md",
                "문서/설치.md",
                "docs/문서-목록.md",
            ],
        );
    }
}
