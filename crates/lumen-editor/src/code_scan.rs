//! Line-to-line lexical state (open block comments and multi-line strings) and indent guide
//! positions. Both are pure scans, cheap enough to run for every frame.

/// What is still open at the end of a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Carry {
    #[default]
    None,
    /// `/* ...`
    Block,
    /// `<!-- ...`
    Html,
    /// A triple-quoted string opened with this quote.
    Triple(char),
    /// A template or raw string opened with a backtick.
    Backtick,
}

impl Carry {
    /// The text that closes this state, and whether it is a comment.
    #[must_use]
    pub fn closer(self) -> Option<(&'static str, bool)> {
        match self {
            Self::None => None,
            Self::Block => Some(("*/", true)),
            Self::Html => Some(("-->", true)),
            Self::Triple('\'') => Some(("\x27\x27\x27", false)),
            Self::Triple(_) => Some(("\"\"\"", false)),
            Self::Backtick => Some(("`", false)),
        }
    }
}

/// The constructs of a file type that can span lines.
#[derive(Clone, Copy, Debug, Default)]
pub struct Syntax {
    block: bool,
    html: bool,
    triple: bool,
    backtick: bool,
    slash_line: bool,
    hash_line: bool,
}

impl Syntax {
    /// Pick the syntax from the extension of `path`.
    #[must_use]
    pub fn of(path: &str) -> Self {
        let ext = path
            .rsplit_once('.')
            .map_or("", |(_, e)| e)
            .to_ascii_lowercase();
        let mut syntax = Self::default();
        match ext.as_str() {
            "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" | "java" | "kt" | "kts" | "swift"
            | "cs" | "scala" | "dart" | "proto" | "php" => {
                syntax.block = true;
                syntax.slash_line = true;
            }
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "go" => {
                syntax.block = true;
                syntax.slash_line = true;
                syntax.backtick = true;
            }
            "css" | "scss" | "less" | "sql" => syntax.block = true,
            "py" | "pyw" | "toml" => {
                syntax.triple = true;
                syntax.hash_line = true;
            }
            "html" | "htm" | "xml" | "svg" | "md" | "vue" | "svelte" => syntax.html = true,
            _ => {}
        }
        syntax
    }

    /// The state after `line`, given the state it started in.
    #[must_use]
    pub fn advance(self, mut carry: Carry, line: &str) -> Carry {
        // A very long line is shown without colours, so it is not read for them either.
        if lumen_core::textfield::code::is_long_line(line) {
            return carry;
        }
        let mut rest = line;
        loop {
            if let Some((closer, _)) = carry.closer() {
                let Some(at) = rest.find(closer) else {
                    return carry;
                };
                rest = &rest[at + closer.len()..];
                carry = Carry::None;
            }
            let Some(c) = rest.chars().next() else {
                return carry;
            };
            if self.block && rest.starts_with("/*") {
                carry = Carry::Block;
                rest = &rest[2..];
            } else if self.html && rest.starts_with("<!--") {
                carry = Carry::Html;
                rest = &rest[4..];
            } else if (self.slash_line && rest.starts_with("//")) || (self.hash_line && c == '#') {
                return carry;
            } else if self.triple
                && (rest.starts_with("\"\"\"") || rest.starts_with("\x27\x27\x27"))
            {
                carry = Carry::Triple(c);
                rest = &rest[3..];
            } else if self.backtick && c == '`' {
                carry = Carry::Backtick;
                rest = &rest[1..];
            } else if c == '"' || c == '\'' {
                // A quote without a partner (a lifetime, an apostrophe) is plain text.
                rest = &rest[quoted_len(rest, c).unwrap_or(1)..];
            } else {
                rest = &rest[c.len_utf8()..];
            }
        }
    }
}

/// Byte length of the string starting at `text`, when it closes on this line.
fn quoted_len(text: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return Some(at + 1);
        }
    }
    None
}

fn indent_of(line: &str) -> Option<usize> {
    let indent = line.chars().take_while(|c| matches!(c, ' ' | '\t')).count();
    (indent < line.chars().count()).then_some(indent)
}

/// Characters per indent level, guessed from the first lines of a file.
#[must_use]
pub fn indent_unit(lines: &[String]) -> usize {
    let head = || lines.iter().take(400);
    if head().any(|l| l.starts_with('\t')) {
        return 1;
    }
    head()
        .filter_map(|l| indent_of(l))
        .filter(|n| *n >= 2)
        .min()
        .map_or(4, |n| n.min(8))
}

/// Character columns of the indent guides of line `index`. A blank line takes the guides both
/// of its nearest non-blank neighbours share.
#[must_use]
pub fn indent_guides(lines: &[String], index: usize, unit: usize) -> Vec<usize> {
    let depth = lines
        .get(index)
        .and_then(|l| indent_of(l))
        .unwrap_or_else(|| {
            let above = lines[..index.min(lines.len())]
                .iter()
                .rev()
                .take(100)
                .find_map(|l| indent_of(l));
            let below = lines
                .iter()
                .skip(index + 1)
                .take(100)
                .find_map(|l| indent_of(l));
            above.unwrap_or(0).min(below.unwrap_or(0))
        });
    (0..depth).step_by(unit.max(1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_comments_and_strings_carry_across_lines() {
        let rust = Syntax::of("a.rs");
        assert_eq!(rust.advance(Carry::None, "a /* b"), Carry::Block);
        assert_eq!(rust.advance(Carry::Block, "c */ d"), Carry::None);
        assert_eq!(rust.advance(Carry::None, "\"/*\" // /*"), Carry::None);
        assert_eq!(rust.advance(Carry::None, "fn f<'a>() /*"), Carry::Block);
        let py = Syntax::of("a.py");
        assert_eq!(py.advance(Carry::None, "x = \"\"\"doc"), Carry::Triple('"'));
        assert_eq!(py.advance(Carry::Triple('"'), "end\"\"\""), Carry::None);
    }

    #[test]
    fn indent_guides_follow_depth_and_bridge_blank_lines() {
        let lines: Vec<String> = ["a {", "    b {", "", "        c", "    }"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(indent_unit(&lines), 4);
        assert_eq!(indent_guides(&lines, 3, 4), [0, 4]);
        assert_eq!(indent_guides(&lines, 2, 4), [0]);
        assert!(indent_guides(&lines, 0, 4).is_empty());
    }
}
