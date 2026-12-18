//! Parsing and compiling Vim patterns (`:help pattern`): magic levels into a small tree.

/// Longest pattern accepted.
pub(super) const MAX_PATTERN: usize = 2_000;
/// Deepest nesting of groups the parser follows.
const MAX_DEPTH: usize = 60;

pub(super) type Test = fn(char) -> bool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cmp {
    Eq,
    Less,
    Greater,
}

#[derive(Clone, Debug)]
pub(super) enum Item {
    Ch(char),
    Range(char, char),
    Test(Test),
}

/// `[abc]`, `\s`, `\_s`: a set of characters; `nl` adds the line break.
#[derive(Clone, Debug)]
pub(super) struct Set {
    pub(super) items: Vec<Item>,
    pub(super) negate: bool,
    pub(super) nl: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Node {
    Lit(char),
    /// `.`
    Any,
    /// `\_.`
    AnyNl,
    /// `\n`
    Nl,
    Set(Set),
    Bol,
    Eol,
    WordStart,
    WordEnd,
    FileStart,
    FileEnd,
    /// `\zs`
    SetStart,
    /// `\ze`
    SetEnd,
    Line(Cmp, usize),
    Col(Cmp, usize),
    VCol(Cmp, usize),
    Group(Box<Node>, Option<usize>),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    /// `a\&b`: every part but the last must match at the same place, the last one is the match.
    And(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
    Look {
        node: Box<Node>,
        ahead: bool,
        negate: bool,
    },
    Atomic(Box<Node>),
    Backref(usize),
    /// `\%[abc]`
    Optional(Vec<Node>),
    /// Never matches (the forms that need the cursor or marks).
    Never,
    Empty,
}

/// One match: the span and the capture groups (`groups[0]` is `\1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Match {
    pub start: usize,
    pub end: usize,
    /// Where the scan that found this match began (it is before `start` with `\zs`).
    pub scan: usize,
    pub groups: Vec<Option<(usize, usize)>>,
}

/// A compiled pattern.
#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    pub(super) root: Node,
    pub(super) ignore_case: bool,
    /// The pattern holds `\zs`: a match may start after the place its scan began.
    pub(super) has_zs: bool,
}

// ---- tokens ------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Lit(char),
    /// A pattern operator or special atom, by its magic-form name: `( ) | + = ? { @ & < > % ~ * . [ ^ $`.
    Op(char),
    /// A letter after a backslash (`\s`, `\n`, `\1`, `\zs`).
    Esc(char),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Magic {
    Very,
    Plain,
    Less,
    Literal,
}

pub(super) struct Parser<'a> {
    pub(super) chars: Vec<char>,
    pub(super) at: usize,
    pub(super) magic: Magic,
    /// Capture groups opened so far.
    pub(super) groups: usize,
    /// Result of `\c` (Some(true)) or `\C` (Some(false)).
    pub(super) case: Option<bool>,
    pub(super) last_replacement: &'a str,
    pub(super) depth: usize,
}

impl Parser<'_> {
    fn peek_char(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// Whether `c` written without a backslash is an operator at the current magic level.
    fn special_plain(&self, c: char) -> bool {
        match self.magic {
            Magic::Very => "()|+?={@&<>%~*.[^$".contains(c),
            Magic::Plain => "*.[~^$".contains(c),
            Magic::Less => "^$".contains(c),
            Magic::Literal => false,
        }
    }

    fn peek(&mut self) -> Option<Tok> {
        let (at, magic) = (self.at, self.magic);
        let token = self.token();
        self.at = at;
        self.magic = magic;
        token
    }

    /// Read the next token, resolving the magic level.
    fn token(&mut self) -> Option<Tok> {
        let c = self.peek_char()?;
        self.at += 1;
        if c != '\\' {
            return Some(if self.special_plain(c) {
                Tok::Op(c)
            } else {
                Tok::Lit(c)
            });
        }
        let Some(n) = self.peek_char() else {
            return Some(Tok::Lit('\\'));
        };
        self.at += 1;
        if n.is_ascii_alphanumeric() || n == '_' {
            return Some(Tok::Esc(n));
        }
        if "()|+?={@&<>%~*.[^$".contains(n) {
            // An operator that is plain at this level is literal with a backslash, and the other
            // way round.
            let plain_special = self.special_plain(n);
            if matches!(n, '^' | '$') && !plain_special {
                return Some(Tok::Lit(n));
            }
            return Some(if plain_special {
                Tok::Lit(n)
            } else {
                Tok::Op(n)
            });
        }
        Some(Tok::Lit(n))
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub(super) fn is_keyword(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_file(c: char) -> bool {
    c.is_ascii_alphanumeric() || "/.-_+,#$%~=".contains(c) || (c as u32) > 255
}

fn is_print(c: char) -> bool {
    !c.is_control()
}

/// `\s`-family letters and their test; `upper` forms negate.
fn class_for(letter: char) -> Option<(Test, bool)> {
    let (test, negate): (Test, bool) = match letter {
        'i' => (is_ident, false),
        'I' => (|c| is_ident(c) && !c.is_ascii_digit(), false),
        'k' => (is_keyword, false),
        'K' => (|c| is_keyword(c) && !c.is_ascii_digit(), false),
        'f' => (is_file, false),
        'F' => (|c| is_file(c) && !c.is_ascii_digit(), false),
        'p' => (is_print, false),
        'P' => (|c| is_print(c) && !c.is_ascii_digit(), false),
        's' => (|c| c == ' ' || c == '\t', false),
        'S' => (|c| c == ' ' || c == '\t', true),
        'd' => (|c| c.is_ascii_digit(), false),
        'D' => (|c| c.is_ascii_digit(), true),
        'x' => (|c| c.is_ascii_hexdigit(), false),
        'X' => (|c| c.is_ascii_hexdigit(), true),
        'o' => (|c| ('0'..='7').contains(&c), false),
        'O' => (|c| ('0'..='7').contains(&c), true),
        'w' => (is_word, false),
        'W' => (is_word, true),
        'h' => (|c| c.is_ascii_alphabetic() || c == '_', false),
        'H' => (|c| c.is_ascii_alphabetic() || c == '_', true),
        'a' => (|c| c.is_ascii_alphabetic(), false),
        'A' => (|c| c.is_ascii_alphabetic(), true),
        'l' => (|c| c.is_ascii_lowercase(), false),
        'L' => (|c| c.is_ascii_lowercase(), true),
        'u' => (|c| c.is_ascii_uppercase(), false),
        'U' => (|c| c.is_ascii_uppercase(), true),
        _ => return None,
    };
    Some((test, negate))
}

fn posix_class(name: &str) -> Option<Test> {
    Some(match name {
        "alpha" => char::is_alphabetic,
        "digit" => |c| c.is_ascii_digit(),
        "alnum" => char::is_alphanumeric,
        "lower" => char::is_lowercase,
        "upper" => char::is_uppercase,
        "space" => |c| c.is_whitespace() && c != '\n',
        "blank" => |c| c == ' ' || c == '\t',
        "punct" => |c| c.is_ascii_punctuation(),
        "xdigit" => |c| c.is_ascii_hexdigit(),
        "cntrl" => char::is_control,
        "print" => |c| !c.is_control(),
        "graph" => |c| !c.is_control() && !c.is_whitespace(),
        "return" => |c| c == '\r',
        "tab" => |c| c == '\t',
        "escape" => |c| c == '\u{1b}',
        "backspace" => |c| c == '\u{8}',
        "ident" => is_ident,
        "keyword" => is_keyword,
        "fname" => is_file,
        _ => return None,
    })
}

// ---- parser ------------------------------------------------------------------------------------

impl Parser<'_> {
    pub(super) fn parse_alt(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.parse_and()?];
        while self.peek() == Some(Tok::Op('|')) {
            self.token();
            branches.push(self.parse_and()?);
        }
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            Node::Alt(branches)
        })
    }

    fn parse_and(&mut self) -> Result<Node, String> {
        let mut parts = vec![self.parse_concat()?];
        while self.peek() == Some(Tok::Op('&')) {
            self.token();
            parts.push(self.parse_concat()?);
        }
        Ok(if parts.len() == 1 {
            parts.remove(0)
        } else {
            Node::And(parts)
        })
    }

    fn parse_concat(&mut self) -> Result<Node, String> {
        let mut nodes = Vec::new();
        let mut first = true;
        loop {
            match self.peek() {
                None | Some(Tok::Op('|' | '&')) => break,
                Some(Tok::Op(')')) if self.depth > 0 => break,
                _ => {}
            }
            let Some(atom) = self.parse_piece(first)? else {
                continue;
            };
            first = false;
            nodes.push(atom);
        }
        Ok(match nodes.len() {
            0 => Node::Empty,
            1 => nodes.remove(0),
            _ => Node::Seq(nodes),
        })
    }

    /// Number after a `\{`, `\%23l`, `\@123<=`: digits.
    fn number(&mut self) -> Option<usize> {
        let start = self.at;
        while self.peek_char().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let text: String = self.chars[start..self.at].iter().collect();
        text.parse().ok()
    }

    fn parse_piece(&mut self, first: bool) -> Result<Option<Node>, String> {
        let Some(atom) = self.parse_atom(first)? else {
            return Ok(None);
        };
        let mut node = atom;
        // Multis follow the atom.
        while let Some(tok) = self.peek() {
            let (min, max, greedy) = match tok {
                Tok::Op('*') => {
                    self.token();
                    (0, None, true)
                }
                Tok::Op('+') => {
                    self.token();
                    (1, None, true)
                }
                Tok::Op('=' | '?') => {
                    self.token();
                    (0, Some(1), true)
                }
                Tok::Op('{') => {
                    self.token();
                    let lazy = self.peek_char() == Some('-');
                    if lazy {
                        self.at += 1;
                    }
                    let low = self.number();
                    let (min, max) = if self.peek_char() == Some(',') {
                        self.at += 1;
                        let high = self.number();
                        (low.unwrap_or(0), high)
                    } else {
                        match low {
                            Some(n) => (n, Some(n)),
                            None => (0, None),
                        }
                    };
                    // The closing brace may carry a backslash.
                    if self.peek_char() == Some('\\') {
                        self.at += 1;
                    }
                    if self.peek_char() != Some('}') {
                        return Err("E554: Syntax error in \\{...}".into());
                    }
                    self.at += 1;
                    let (min, max) = match max {
                        Some(max) if max < min => (max, Some(min)),
                        other => (min, other),
                    };
                    (min, max, !lazy)
                }
                Tok::Op('@') => {
                    self.token();
                    let _limit = self.number();
                    let (ahead, negate, atomic) = match self.peek_char() {
                        Some('=') => (true, false, false),
                        Some('!') => (true, true, false),
                        Some('>') => (true, false, true),
                        Some('<') => {
                            self.at += 1;
                            match self.peek_char() {
                                Some('=') => (false, false, false),
                                Some('!') => (false, true, false),
                                _ => return Err("E59: Invalid character after \\@".into()),
                            }
                        }
                        _ => return Err("E59: Invalid character after \\@".into()),
                    };
                    self.at += 1;
                    node = if atomic {
                        Node::Atomic(Box::new(node))
                    } else {
                        Node::Look {
                            node: Box::new(node),
                            ahead,
                            negate,
                        }
                    };
                    continue;
                }
                _ => break,
            };
            node = Node::Repeat {
                node: Box::new(node),
                min,
                max,
                greedy,
            };
        }
        Ok(Some(node))
    }

    fn parse_group(&mut self, capture: bool) -> Result<Node, String> {
        if self.depth >= MAX_DEPTH {
            return Err("E339: Pattern too long".into());
        }
        let index = if capture {
            self.groups += 1;
            if self.groups > 9 {
                return Err("E51: Too many \\(".into());
            }
            Some(self.groups)
        } else {
            None
        };
        self.depth += 1;
        let inner = self.parse_alt()?;
        self.depth -= 1;
        match self.token() {
            Some(Tok::Op(')')) => Ok(Node::Group(Box::new(inner), index)),
            _ => Err(if capture {
                "E54: Unmatched \\(".into()
            } else {
                "E53: Unmatched \\%(".into()
            }),
        }
    }

    /// An atom, or `None` when the token only changed the parser (`\v`, `\c`).
    fn parse_atom(&mut self, first: bool) -> Result<Option<Node>, String> {
        let Some(tok) = self.token() else {
            return Ok(None);
        };
        let node = match tok {
            Tok::Lit(c) => Node::Lit(c),
            Tok::Op('.') => Node::Any,
            Tok::Op('~') => {
                // The last replacement string, as literal text.
                let seq: Vec<Node> = self.last_replacement.chars().map(Node::Lit).collect();
                Node::Seq(seq)
            }
            Tok::Op('^') => {
                if first || matches!(self.magic, Magic::Very) {
                    Node::Bol
                } else {
                    Node::Lit('^')
                }
            }
            Tok::Op('$') => {
                let at_end = matches!(
                    self.peek(),
                    None | Some(Tok::Op('|' | '&' | ')') | Tok::Esc('n'))
                );
                if at_end || matches!(self.magic, Magic::Very) {
                    Node::Eol
                } else {
                    Node::Lit('$')
                }
            }
            Tok::Op('<') => Node::WordStart,
            Tok::Op('>') => Node::WordEnd,
            Tok::Op('(') => self.parse_group(true)?,
            Tok::Op('[') => self.parse_class(false)?,
            Tok::Op('%') => return self.parse_percent().map(Some),
            Tok::Op(')') => return Err("E55: Unmatched \\)".into()),
            Tok::Op('*') if first => Node::Lit('*'),
            Tok::Op(c @ ('+' | '=' | '?' | '{' | '@')) => {
                return Err(format!("E64: {c} follows nothing"));
            }
            Tok::Op(c) => Node::Lit(c),
            Tok::Esc(c) => match c {
                'n' => Node::Nl,
                't' => Node::Lit('\t'),
                'e' => Node::Lit('\u{1b}'),
                'r' => Node::Lit('\r'),
                'b' => Node::Lit('\u{8}'),
                '1'..='9' => Node::Backref(c as usize - '0' as usize),
                'z' => match self.peek_char() {
                    Some('s') => {
                        self.at += 1;
                        Node::SetStart
                    }
                    Some('e') => {
                        self.at += 1;
                        Node::SetEnd
                    }
                    _ => return Err("E68: Invalid character after \\z".into()),
                },
                'c' => {
                    self.case = Some(true);
                    return Ok(None);
                }
                'C' => {
                    self.case = Some(false);
                    return Ok(None);
                }
                'Z' => return Ok(None),
                'v' => {
                    self.magic = Magic::Very;
                    return Ok(None);
                }
                'm' => {
                    self.magic = Magic::Plain;
                    return Ok(None);
                }
                'M' => {
                    self.magic = Magic::Less;
                    return Ok(None);
                }
                'V' => {
                    self.magic = Magic::Literal;
                    return Ok(None);
                }
                '_' => return self.parse_underscore().map(Some),
                other => match class_for(other) {
                    Some((test, negate)) => Node::Set(Set {
                        items: vec![Item::Test(test)],
                        negate,
                        nl: false,
                    }),
                    None => Node::Lit(other),
                },
            },
        };
        Ok(Some(node))
    }

    /// After `\_`: `\_.`, `\_^`, `\_$`, `\_[...]` and `\_s`.
    fn parse_underscore(&mut self) -> Result<Node, String> {
        let Some(c) = self.peek_char() else {
            return Err("E63: Invalid use of \\_".into());
        };
        self.at += 1;
        match c {
            '.' => Ok(Node::AnyNl),
            '^' => Ok(Node::Bol),
            '$' => Ok(Node::Eol),
            '[' => self.parse_class(true),
            letter => match class_for(letter) {
                Some((test, negate)) => Ok(Node::Set(Set {
                    items: vec![Item::Test(test)],
                    negate,
                    nl: true,
                })),
                None => Err("E63: Invalid use of \\_".into()),
            },
        }
    }

    /// After `\%`: `\%(`, `\%^`, `\%$`, `\%[`, `\%23l`, `\%d123`, `\%V`.
    fn parse_percent(&mut self) -> Result<Node, String> {
        let Some(c) = self.peek_char() else {
            return Err("E71: Invalid character after \\%".into());
        };
        self.at += 1;
        match c {
            '(' => self.parse_group(false),
            '^' => Ok(Node::FileStart),
            '$' => Ok(Node::FileEnd),
            'V' | '#' => Ok(Node::Never),
            '[' => {
                let mut parts = Vec::new();
                loop {
                    match self.peek_char() {
                        Some(']') => {
                            self.at += 1;
                            break;
                        }
                        None => return Err("E69: Missing ] after \\%[".into()),
                        Some(_) => {
                            let Some(atom) = self.parse_atom(false)? else {
                                continue;
                            };
                            parts.push(atom);
                        }
                    }
                }
                Ok(Node::Optional(parts))
            }
            'd' | 'x' | 'u' | 'U' | 'o' => {
                let (radix, max) = match c {
                    'd' => (10, 10),
                    'o' => (8, 4),
                    'x' => (16, 2),
                    'u' => (16, 4),
                    _ => (16, 8),
                };
                let start = self.at;
                while self.at - start < max && self.peek_char().is_some_and(|d| d.is_digit(radix)) {
                    self.at += 1;
                }
                let text: String = self.chars[start..self.at].iter().collect();
                u32::from_str_radix(&text, radix)
                    .ok()
                    .and_then(char::from_u32)
                    .map(Node::Lit)
                    .ok_or_else(|| "E678: Invalid character after \\%[dxouU]".to_owned())
            }
            '\'' => {
                self.at += 1;
                Ok(Node::Never)
            }
            '<' | '>' | '.' | '0'..='9' => {
                // `\%23l`, `\%<23l`, `\%>23c`, `\%.l`
                let mut cmp = Cmp::Eq;
                let mut lead = c;
                if lead == '<' || lead == '>' {
                    cmp = if lead == '<' { Cmp::Less } else { Cmp::Greater };
                    if self.peek_char() == Some('\'') {
                        self.at += 2;
                        return Ok(Node::Never);
                    }
                    lead = self.peek_char().unwrap_or('0');
                    if lead != '.' {
                        // The digits start here.
                    } else {
                        self.at += 1;
                    }
                } else if lead.is_ascii_digit() {
                    self.at -= 1;
                }
                if lead == '.' {
                    // The cursor's line or column: unknown to a pattern.
                    self.at += 1;
                    return Ok(Node::Never);
                }
                let n = self.number().ok_or("E71: Invalid character after \\%")?;
                match self.peek_char() {
                    Some('l') => {
                        self.at += 1;
                        Ok(Node::Line(cmp, n))
                    }
                    Some('c') => {
                        self.at += 1;
                        Ok(Node::Col(cmp, n))
                    }
                    Some('v') => {
                        self.at += 1;
                        Ok(Node::VCol(cmp, n))
                    }
                    _ => Err("E71: Invalid character after \\%".into()),
                }
            }
            _ => Err("E71: Invalid character after \\%".into()),
        }
    }

    /// The inside of `[...]`, after the `[`. Without a closing `]` the `[` is a plain character.
    fn parse_class(&mut self, nl: bool) -> Result<Node, String> {
        let open_at = self.at;
        let mut items = Vec::new();
        let mut negate = false;
        let mut nl = nl;
        if self.peek_char() == Some('^') {
            negate = true;
            self.at += 1;
        }
        let mut first = true;
        loop {
            let Some(c) = self.peek_char() else {
                // No closing bracket: `[` is literal.
                self.at = open_at;
                return Ok(Node::Lit('['));
            };
            self.at += 1;
            if c == ']' && !first {
                break;
            }
            first = false;
            let mut ch = c;
            if c == '[' && self.peek_char() == Some(':') {
                let rest: String = self.chars[self.at + 1..].iter().collect();
                if let Some(end) = rest.find(":]")
                    && let Some(test) = posix_class(&rest[..end])
                {
                    items.push(Item::Test(test));
                    self.at += 1 + rest[..end].chars().count() + 2;
                    continue;
                }
            }
            if c == '\\' {
                let Some(next) = self.peek_char() else {
                    self.at = open_at;
                    return Ok(Node::Lit('['));
                };
                self.at += 1;
                ch = match next {
                    'e' => '\u{1b}',
                    't' => '\t',
                    'r' => '\r',
                    'b' => '\u{8}',
                    'n' => {
                        nl = true;
                        continue;
                    }
                    'd' | 'o' | 'x' | 'u' | 'U' => {
                        let (radix, max) = match next {
                            'd' => (10, 10),
                            'o' => (8, 4),
                            'x' => (16, 2),
                            'u' => (16, 4),
                            _ => (16, 8),
                        };
                        let start = self.at;
                        while self.at - start < max
                            && self.peek_char().is_some_and(|d| d.is_digit(radix))
                        {
                            self.at += 1;
                        }
                        let text: String = self.chars[start..self.at].iter().collect();
                        match u32::from_str_radix(&text, radix)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            Some(decoded) => decoded,
                            None => next,
                        }
                    }
                    '\\' | ']' | '^' | '-' => next,
                    other => {
                        // An unknown escape keeps its backslash as a character.
                        items.push(Item::Ch('\\'));
                        other
                    }
                };
            }
            if self.peek_char() == Some('-')
                && self.chars.get(self.at + 1).is_some_and(|n| *n != ']')
            {
                self.at += 1;
                let mut high = self.peek_char().unwrap_or(ch);
                self.at += 1;
                if high == '\\' {
                    high = self.peek_char().unwrap_or('\\');
                    self.at += 1;
                }
                if high < ch {
                    return Err("E944: Reverse range in character class".into());
                }
                items.push(Item::Range(ch, high));
            } else {
                items.push(Item::Ch(ch));
            }
        }
        Ok(Node::Set(Set { items, negate, nl }))
    }
}
