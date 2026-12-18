//! Registers (`:help registers`): unnamed `"`, yank `0`, delete history `1`-`9`, small delete `-`,
//! named `a`-`z` (`A`-`Z` append), black hole `_`, read-only `. : /`, and the system clipboard
//! `+` / `*` through the [`super::VimHost`] seam.

use std::collections::HashMap;

use super::VimHost;

/// How a register's text pastes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Char,
    /// Whole lines; the text always ends in `\n`.
    Line,
    /// A rectangle; the text holds one row per line (no final `\n`).
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reg {
    pub text: String,
    pub kind: Kind,
}

impl Reg {
    pub fn chars(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: Kind::Char,
        }
    }

    pub fn lines(text: impl Into<String>) -> Self {
        let mut text = text.into();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        Self {
            text,
            kind: Kind::Line,
        }
    }

    /// A clipboard text: one that ends in a line break pastes as lines (Vim's own rule).
    pub fn from_clipboard(text: String) -> Self {
        if text.ends_with('\n') {
            Self {
                text,
                kind: Kind::Line,
            }
        } else {
            Self::chars(text)
        }
    }

    /// What goes on the system clipboard: lines keep their final break.
    fn clipboard_text(&self) -> String {
        match self.kind {
            Kind::Block => format!("{}\n", self.text),
            _ => self.text.clone(),
        }
    }
}

/// All registers of one editor.
#[derive(Clone, Debug, Default)]
pub struct Registers {
    slots: HashMap<char, Reg>,
    /// The register the unnamed `"` currently points to.
    unnamed: Option<char>,
}

impl Registers {
    /// Whether `name` is a register a command may name.
    pub const fn is_valid(name: char) -> bool {
        name.is_ascii_alphanumeric()
            || matches!(name, '"' | '-' | '_' | '+' | '*' | '.' | ':' | '/')
    }

    /// Yank into `target` (unnamed when `None`), and register 0 for plain yanks.
    pub fn yank(
        &mut self,
        target: Option<char>,
        content: Reg,
        host: &mut dyn VimHost,
        unnamed_plus: bool,
    ) {
        match target {
            Some('_') => {}
            None | Some('"') => {
                self.slots.insert('0', content.clone());
                self.unnamed = Some('0');
                if unnamed_plus {
                    host.write_clipboard(&content.clipboard_text());
                }
            }
            Some(name) => self.write_named(name, content, host),
        }
    }

    /// Record deleted text. A named target gets it too; unnamed deletes shift `1`-`9` when they
    /// span lines (or `force_numbered`), else fill `-` (`:help quote_number`).
    pub fn delete(
        &mut self,
        target: Option<char>,
        content: Reg,
        force_numbered: bool,
        host: &mut dyn VimHost,
        unnamed_plus: bool,
    ) {
        if target == Some('_') {
            return;
        }
        let multi_line = content.kind != Kind::Char || content.text.contains('\n');
        let named = target.filter(|name| *name != '"');
        if let Some(name) = named {
            self.write_named(name, content.clone(), host);
        }
        // A delete into a named register reaches register 1 as well, small or not.
        if multi_line || force_numbered || named.is_some() {
            for slot in ('1'..='8').rev() {
                if let Some(older) = self.slots.get(&slot).cloned() {
                    self.slots.insert(char::from(slot as u8 + 1), older);
                }
            }
            self.slots.insert('1', content.clone());
            // Appending to a register keeps the unnamed register pointing at it.
            if !named.is_some_and(|name| name.is_ascii_uppercase()) {
                self.unnamed = Some('1');
            }
        } else {
            self.slots.insert('-', content.clone());
            self.unnamed = Some('-');
        }
        if unnamed_plus && target.is_none() {
            host.write_clipboard(&content.clipboard_text());
        }
    }

    fn write_named(&mut self, name: char, content: Reg, host: &mut dyn VimHost) {
        if name == '+' || name == '*' {
            host.write_clipboard(&content.clipboard_text());
            self.slots.insert('+', content);
            self.unnamed = Some('+');
            return;
        }
        if name.is_ascii_uppercase() {
            let lower = name.to_ascii_lowercase();
            let merged = match self.slots.remove(&lower) {
                Some(mut old) => {
                    if content.kind == Kind::Line && old.kind == Kind::Char {
                        old.text.push('\n');
                        old.kind = Kind::Line;
                    }
                    old.text.push_str(&content.text);
                    if old.kind == Kind::Line && content.kind == Kind::Char {
                        // Characters appended to lines form a line of their own.
                        old.text.push('\n');
                    }
                    old
                }
                None => content,
            };
            self.slots.insert(lower, merged);
            self.unnamed = Some(lower);
        } else if name.is_ascii_alphanumeric() || name == '-' {
            self.slots.insert(name, content);
            self.unnamed = Some(name);
        }
    }

    /// Store read-only registers: last inserted text `.`, last command `:`, last search `/`.
    pub fn set_special(&mut self, name: char, text: &str) {
        self.slots.insert(name, Reg::chars(text));
    }

    /// Contents of `name` (unnamed when `None` or `"`). `+`/`*` read the system clipboard.
    pub fn get(
        &self,
        name: Option<char>,
        host: &mut dyn VimHost,
        unnamed_plus: bool,
    ) -> Option<Reg> {
        match name {
            Some('_') => None,
            Some('+' | '*') => host.read_clipboard().map(Reg::from_clipboard),
            None | Some('"') => {
                if unnamed_plus && let Some(text) = host.read_clipboard() {
                    let from_clipboard = Reg::from_clipboard(text);
                    // Our own yank round-trips unchanged; anything else came from outside.
                    return Some(from_clipboard);
                }
                self.slots.get(&self.unnamed.unwrap_or('0')).cloned()
            }
            Some(name) => self.slots.get(&name.to_ascii_lowercase()).cloned(),
        }
    }

    /// Text the unnamed register points to.
    pub fn unnamed_text(&self) -> Option<&str> {
        self.slots
            .get(&self.unnamed.unwrap_or('0'))
            .map(|reg| reg.text.as_str())
    }

    /// Text of a register for `:registers`-style display and macro playback.
    pub fn text(&self, name: char) -> Option<&str> {
        self.slots
            .get(&name.to_ascii_lowercase())
            .map(|reg| reg.text.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        clipboard: Option<String>,
    }

    impl VimHost for Host {
        fn read_clipboard(&mut self) -> Option<String> {
            self.clipboard.clone()
        }
        fn write_clipboard(&mut self, text: &str) -> bool {
            self.clipboard = Some(text.to_owned());
            true
        }
    }

    #[test]
    fn small_deletes_go_to_the_dash_register_and_line_deletes_shift_the_numbered_ones() {
        let mut regs = Registers::default();
        let mut host = Host::default();
        regs.yank(None, Reg::chars("yanked"), &mut host, false);
        regs.delete(None, Reg::chars("small"), false, &mut host, false);
        assert_eq!(regs.text('-'), Some("small"));
        assert_eq!(
            regs.text('0'),
            Some("yanked"),
            "a delete leaves register 0 alone"
        );
        regs.delete(None, Reg::lines("one"), false, &mut host, false);
        regs.delete(None, Reg::lines("two"), false, &mut host, false);
        assert_eq!(regs.text('1'), Some("two\n"));
        assert_eq!(regs.text('2'), Some("one\n"));
        assert_eq!(
            regs.get(None, &mut host, false).map(|r| r.text),
            Some("two\n".into())
        );
    }

    #[test]
    fn named_registers_append_when_uppercase_and_black_hole_discards() {
        let mut regs = Registers::default();
        let mut host = Host::default();
        regs.yank(Some('a'), Reg::chars("foo"), &mut host, false);
        regs.yank(Some('A'), Reg::chars("bar"), &mut host, false);
        assert_eq!(regs.text('a'), Some("foobar"));
        regs.yank(Some('A'), Reg::lines("line"), &mut host, false);
        assert_eq!(
            regs.text('a'),
            Some("foobar\nline\n"),
            "appending lines to chars makes it linewise"
        );
        regs.delete(Some('_'), Reg::lines("gone"), false, &mut host, false);
        assert_eq!(regs.text('1'), None);
        assert_eq!(regs.get(Some('_'), &mut host, false), None);
    }

    #[test]
    fn plus_register_and_unnamedplus_go_through_the_clipboard_seam() {
        let mut regs = Registers::default();
        let mut host = Host::default();
        regs.yank(Some('+'), Reg::chars("to clipboard"), &mut host, false);
        assert_eq!(host.clipboard.as_deref(), Some("to clipboard"));
        host.clipboard = Some("from outside\n".into());
        let got = regs.get(Some('+'), &mut host, false);
        assert_eq!(
            got,
            Some(Reg {
                text: "from outside\n".into(),
                kind: Kind::Line
            })
        );
        regs.yank(None, Reg::lines("x"), &mut host, true);
        assert_eq!(
            host.clipboard.as_deref(),
            Some("x\n"),
            "unnamedplus copies every yank"
        );
        assert!(Registers::is_valid('+') && !Registers::is_valid('!'));
    }
}
