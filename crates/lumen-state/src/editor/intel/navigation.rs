//! Language-server requests and caret navigation: hover, definition, rename and location jumps.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use lumen_editor::lsp::{Kind, ServerCaps, position_to_offset};

use super::super::*;
use super::helpers::jump_status;
use super::model::HoverPopup;
use crate::State;
use crate::common::same_file;
use crate::editor::NavPoint;
use crate::status::StatusMessage;

/// Jump positions kept for Navigate Back.
const NAV_HISTORY_MAX: usize = 100;

impl State {
    pub(crate) fn lsp_caps(&self) -> Option<&ServerCaps> {
        self.code
            .tools
            .lsp
            .as_ref()
            .filter(|s| s.is_ready())
            .and(self.code.tools.lsp_caps.as_ref())
    }

    /// The editor file when the server can do `what`; otherwise the reason goes to the status.
    pub(crate) fn lsp_require(
        &mut self,
        what: &str,
        supported: impl Fn(&ServerCaps) -> bool,
    ) -> Option<PathBuf> {
        let what = &crate::i18n::tr_source(what);
        let Some(path) = self.editor_abs_path() else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.open_a_file_in_the_editor_first"));
            return None;
        };
        if self.code.tools.lsp.is_none() {
            self.lsp_open_editor_as(true);
        }
        if self.code.tools.lsp.is_none() {
            self.status =
                StatusMessage::from(self.code.tools.lsp_note.clone().unwrap_or_else(|| {
                    crate::i18n::tr_args(
                        "state.msg.no_language_server_is_running_for_what",
                        &[(
                            "what",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                        )],
                    )
                }));
            return None;
        }
        let Some(caps) = self.lsp_caps() else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.the_language_server_is_still_starting_try_what_again_in_a_moment",
                &[(
                    "what",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                )],
            ));
            return None;
        };
        if !supported(caps) {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.the_language_server_does_not_support_what",
                &[(
                    "what",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                )],
            ));
            return None;
        }
        Some(path)
    }

    pub(crate) fn rev_token(&self) -> u64 {
        self.code.tools.text_rev
    }

    // ---- hover ---------------------------------------------------------------------------------

    pub(crate) fn lsp_hover(&mut self) {
        let Some(path) = self.lsp_require("hover", |c| c.hover) else {
            return;
        };
        let (offset, token) = (
            self.code.editor.as_ref().map_or(0, |e| e.cursor),
            self.rev_token(),
        );
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::Hover, &path, offset, Value::Null, token);
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.hover"));
    }

    pub fn editor_hover(&self) -> Option<&HoverPopup> {
        self.code.tools.hover.as_ref()
    }

    // ---- definition ----------------------------------------------------------------------------

    pub(crate) fn lsp_definition(&mut self) {
        let offset = self.code.editor.as_ref().map_or(0, |e| e.cursor);
        self.lsp_definition_at(offset);
    }

    pub(crate) fn lsp_definition_at(&mut self, offset: usize) {
        let Some(path) = self.lsp_require("go to definition", |c| c.definition) else {
            return;
        };
        let token = self.rev_token();
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::Definition, &path, offset, Value::Null, token);
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.looking_up_definition"));
    }

    /// Put the caret on `line`/`character` of `path`, opening the file when it is another one.
    /// `what` names the jump in the status line (`definition`).
    pub(crate) fn open_location(
        &mut self,
        path: &Path,
        line: u32,
        character: u32,
        what: Option<&str>,
    ) {
        let enc = self.code.tools.lsp_encoding;
        let status = jump_status(what, line as usize + 1);
        self.note_navigation_point();
        let here = self.editor_abs_path();
        if here.as_ref().is_some_and(|p| same_file(p, path)) {
            let Some(editor) = self.code.editor.as_ref() else {
                return;
            };
            let at = position_to_offset(&editor.text, line, character, enc);
            self.set_caret(at);
            self.status = StatusMessage::from(status);
            return;
        }
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return;
        };
        let Ok(real) = lumen_common::paths::canonicalize(path) else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.not_found_on_disk_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(path.display()))),
                )],
            ));
            return;
        };
        let Ok(relative) = real.strip_prefix(&root) else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.outside_the_workspace_arg0_arg1",
                &[
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(real.display()))),
                    ),
                    (
                        "arg1",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(line + 1))),
                    ),
                ],
            ));
            return;
        };
        let relative = crate::util::relative_text(relative);
        self.code.tools.reenter_edit = self.code.edit_mode;
        self.code.tools.goto_after_open = Some((line, character));
        self.open_file(&format!("{relative}#L{}", line + 1));
        self.status = StatusMessage::from(status);
    }

    /// The caret position a jump leaves, when an editor is open.
    fn navigation_point(&self) -> Option<NavPoint> {
        let editor = self.code.editor.as_ref()?;
        let viewer = self.preview.viewer.as_ref()?;
        Some(NavPoint {
            path: viewer.path.clone(),
            offset: editor.cursor,
        })
    }

    /// Remember where a jump starts so Navigate Back can return; a new jump drops the forward trail.
    pub(crate) fn note_navigation_point(&mut self) {
        let Some(point) = self.navigation_point() else {
            return;
        };
        if self.code.tools.nav_back.last() != Some(&point) {
            self.code.tools.nav_back.push(point);
            if self.code.tools.nav_back.len() > NAV_HISTORY_MAX {
                self.code.tools.nav_back.remove(0);
            }
        }
        self.code.tools.nav_forward.clear();
    }

    /// Return to the caret position before the last jump (or step forward again).
    pub fn editor_navigate(&mut self, forward: bool) {
        let target = if forward {
            self.code.tools.nav_forward.pop()
        } else {
            self.code.tools.nav_back.pop()
        };
        let Some(target) = target else {
            self.status = StatusMessage::info(crate::i18n::tr(if forward {
                "state.msg.nothing_to_navigate_forward_to"
            } else {
                "state.msg.nothing_to_navigate_back_to"
            }));
            return;
        };
        if let Some(here) = self.navigation_point() {
            let trail = if forward {
                &mut self.code.tools.nav_back
            } else {
                &mut self.code.tools.nav_forward
            };
            trail.push(here);
        }
        let same = self
            .preview
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path == target.path);
        if same && self.code.editor.is_some() {
            self.set_caret(target.offset);
            return;
        }
        self.code.tools.reenter_edit = self.code.edit_mode;
        self.code.tools.nav_offset_after_open = Some(target.offset);
        self.open_file(&target.path);
    }

    /// A file opened because of a jump: back into edit mode with the caret on the target.
    pub(crate) fn after_file_shown(&mut self) {
        if !std::mem::take(&mut self.code.tools.reenter_edit) {
            self.code.tools.goto_after_open = None;
            self.code.tools.nav_offset_after_open = None;
            return;
        }
        let target = self.code.tools.goto_after_open.take();
        let offset = self.code.tools.nav_offset_after_open.take();
        self.enter_edit_mode();
        if let Some(offset) = offset {
            self.set_caret(offset);
            return;
        }
        if let (Some((line, character)), Some(editor)) = (target, self.code.editor.as_ref()) {
            let at =
                position_to_offset(&editor.text, line, character, self.code.tools.lsp_encoding);
            self.set_caret(at);
        }
    }

    /// Select `from..to` with the caret at its end, in whichever editing mode is active.
    pub(crate) fn select_range(&mut self, from: usize, to: usize) {
        if self.code.vim_mode {
            if let Some(editor) = self.code.editor.as_mut() {
                let end = to.min(editor.text.len());
                editor.anchor = Some(from.min(end));
                editor.cursor = end;
            }
            self.sync_editor_view(false);
            self.ensure_editor_caret_visible();
        } else {
            self.edit_buffer(|field| field.select(from..to));
        }
    }

    /// Move the caret in whichever editing mode is active.
    pub(crate) fn set_caret(&mut self, at: usize) {
        if self.code.vim_mode {
            if let Some(editor) = self.code.editor.as_mut() {
                editor.cursor = at.min(editor.text.len());
                editor.anchor = None;
            }
            self.sync_editor_view(false);
            self.ensure_editor_caret_visible();
        } else {
            self.edit_buffer(|field| field.move_to(at, false));
        }
    }

    // ---- rename --------------------------------------------------------------------------------

    pub(crate) fn lsp_rename_command(&mut self, new_name: &str) {
        if new_name.is_empty() {
            if let Some(path) = self.lsp_require("rename", |c| c.rename.is_some()) {
                self.open_bar(BarKind::Rename);
                // Ask the server whether the symbol can be renamed (and what it is called); the
                // bar is already open and is fixed up or closed when the answer comes.
                if self.lsp_caps().and_then(|c| c.rename) == Some(true) {
                    let (offset, token) = (
                        self.code.editor.as_ref().map_or(0, |e| e.cursor),
                        self.rev_token(),
                    );
                    if let Some(session) = self.code.tools.lsp.as_mut() {
                        session.request(Kind::PrepareRename, &path, offset, Value::Null, token);
                    }
                }
            }
            return;
        }
        self.lsp_rename(new_name);
    }

    pub(crate) fn lsp_rename(&mut self, new_name: &str) {
        let Some(path) = self.lsp_require("rename", |c| c.rename.is_some()) else {
            return;
        };
        let name = new_name.trim();
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.rename_needs_a_name_without_spaces",
            ));
            return;
        }
        let (offset, token) = (
            self.code.editor.as_ref().map_or(0, |e| e.cursor),
            self.rev_token(),
        );
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::Rename, &path, offset, json!(name), token);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.renaming_to_name",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
            )],
        ));
    }

    /// The server's verdict on the symbol under the caret, after the rename bar opened.
    pub(super) fn finish_prepare_rename(&mut self, current: bool, result: Result<Value, String>) {
        let rename_bar_open = self
            .code
            .tools
            .bar
            .as_ref()
            .is_some_and(|bar| bar.kind == BarKind::Rename);
        if !current || !rename_bar_open {
            return;
        }
        match result {
            Ok(Value::Null) => {
                self.close_bar();
                self.status =
                    StatusMessage::info(crate::i18n::tr("state.msg.nothing_to_rename_here"));
            }
            Ok(value) => {
                // `{range, placeholder}`, a bare range, or `{defaultBehavior: true}`.
                let placeholder = value
                    .get("placeholder")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| {
                        let range = value.get("range").unwrap_or(&value);
                        let start = range.get("start")?;
                        let end = range.get("end")?;
                        let editor = self.code.editor.as_ref()?;
                        let at = |p: &Value| -> Option<usize> {
                            Some(position_to_offset(
                                &editor.text,
                                u32::try_from(p.get("line")?.as_u64()?).ok()?,
                                u32::try_from(p.get("character")?.as_u64()?).ok()?,
                                self.code.tools.lsp_encoding,
                            ))
                        };
                        editor.text.get(at(start)?..at(end)?).map(str::to_owned)
                    });
                let prefill = self.word_at_caret();
                if let (Some(name), Some(bar)) = (placeholder, self.code.tools.bar.as_mut())
                    && bar.query == prefill
                    && !name.is_empty()
                    && !name.contains('\n')
                {
                    bar.query = name;
                }
            }
            Err(err) if lumen_editor::lsp::is_transient_error(&err) => {}
            Err(err) => {
                self.close_bar();
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.cannot_rename_here_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }
}
