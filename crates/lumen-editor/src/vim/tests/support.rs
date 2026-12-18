//! Test helpers: a host with an in-memory clipboard and a key-string parser.

use std::collections::BTreeMap;

use super::super::{Buffer, ViewInfo, Vim, VimEvent, VimHost, VimKey};

#[derive(Default)]
pub(super) struct MemHost {
    pub(super) clipboard: Option<String>,
    /// The window, when a test sets one.
    pub(super) view: Option<ViewInfo>,
    /// Characters per screen row; 0 for no wrapping.
    pub(super) wrap: usize,
    /// The files `:read` and `:write` see: path to text.
    pub(super) files: BTreeMap<String, String>,
}

impl VimHost for MemHost {
    fn read_clipboard(&mut self) -> Option<String> {
        self.clipboard.clone()
    }

    fn write_clipboard(&mut self, text: &str) -> bool {
        self.clipboard = Some(text.to_owned());
        true
    }

    fn view(&self) -> ViewInfo {
        self.view.unwrap_or_default()
    }

    fn read_file(&mut self, path: &str) -> Result<String, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| format!("E484: Can't open file {path}"))
    }

    fn write_file(
        &mut self,
        path: &str,
        text: &str,
        append: bool,
        force: bool,
    ) -> Result<String, String> {
        let exists = self.files.contains_key(path);
        if exists && !append && !force {
            return Err("E13: File exists (add ! to override)".into());
        }
        if append && !exists && !force {
            return Err("E212: Can't open file for writing".into());
        }
        let entry = self.files.entry(path.to_owned()).or_default();
        if !append {
            entry.clear();
        }
        entry.push_str(text);
        Ok(format!("\"{path}\" written"))
    }

    fn line_rows(&self, text: &str) -> usize {
        match self.wrap {
            0 => 1,
            width => text.chars().count().div_ceil(width).max(1),
        }
    }
}

/// Parse Vim key notation: plain characters plus `<Esc> <CR> <BS> <Tab> <C-x> <Left> <Right>
/// <Up> <Down> <Del> <Home> <End> <PageUp> <PageDown> <lt>`.
pub(super) fn parse_keys(keys: &str) -> Vec<VimKey> {
    let mut out = Vec::new();
    let chars: Vec<char> = keys.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<'
            && let Some(close) = chars[i..].iter().position(|c| *c == '>')
        {
            let name: String = chars[i + 1..i + close].iter().collect();
            if name == "U" {
                // An undo break for the Vim oracle; the engine closes undo groups itself.
                i += close + 1;
                continue;
            }
            let key = match name.as_str() {
                "Esc" => Some(VimKey::Escape),
                "CR" | "Enter" => Some(VimKey::Enter),
                "BS" => Some(VimKey::Backspace),
                "Tab" => Some(VimKey::Tab),
                "Space" => Some(VimKey::Char(' ')),
                "Left" => Some(VimKey::Left),
                "Right" => Some(VimKey::Right),
                "Up" => Some(VimKey::Up),
                "Down" => Some(VimKey::Down),
                "Del" => Some(VimKey::Delete),
                "Home" => Some(VimKey::Home),
                "End" => Some(VimKey::End),
                "PageUp" => Some(VimKey::PageUp),
                "PageDown" => Some(VimKey::PageDown),
                "lt" => Some(VimKey::Char('<')),
                other if other.len() == 3 && other.starts_with("C-") => {
                    other.chars().nth(2).map(VimKey::Ctrl)
                }
                _ => None,
            };
            if let Some(key) = key {
                out.push(key);
                i += close + 1;
                continue;
            }
        }
        out.push(VimKey::Char(chars[i]));
        i += 1;
    }
    out
}

/// A buffer, an engine configured like the oracle's Vim, and a host.
pub(super) struct Session {
    pub(super) vim: Vim,
    pub(super) buf: Buffer,
    pub(super) host: MemHost,
    pub(super) events: Vec<VimEvent>,
}

impl Session {
    pub(super) fn new(text: &str, line: usize, col: usize) -> Self {
        let mut vim = Vim::new();
        let o = vim.options_mut();
        o.unnamed_plus = false;
        o.hlsearch = false;
        let mut buf = Buffer::new(text, 0);
        let start = buf.offset_of_line(line - 1);
        // Vim's `cursor()` keeps the cursor on a character of the line in Normal mode.
        buf.cursor = (start + col - 1).min(buf.last_char_of_line(start).max(start));
        Self {
            vim,
            buf,
            host: MemHost::default(),
            events: Vec::new(),
        }
    }

    pub(super) fn keys(&mut self, keys: &str) {
        for key in parse_keys(keys) {
            let events = self.vim.key(key, &mut self.buf, &mut self.host);
            for event in &events {
                // A whole-buffer `:w file` is the app's to do; the test app writes the text.
                if let VimEvent::Write {
                    path: Some(path),
                    force,
                } = event
                {
                    let text = self.buf.text.clone();
                    let _ = self.host.write_file(path, &text, false, *force);
                }
            }
            self.events.extend(events);
        }
    }

    pub(super) fn set_register(&mut self, name: char, text: &str) {
        self.vim.set_register(name, text, &mut self.host);
    }

    /// 1-based (line, byte column) of the cursor.
    pub(super) fn cursor(&self) -> (usize, usize) {
        let line = self.buf.line_of(self.buf.cursor);
        (
            line + 1,
            self.buf.cursor - self.buf.line_start(self.buf.cursor) + 1,
        )
    }
}
