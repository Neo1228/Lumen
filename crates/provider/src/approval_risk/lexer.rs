//! Splitting a shell line into its simple commands, the way the risk checks read it.

/// One simple command of a shell line.
#[derive(Default)]
pub(super) struct Command {
    pub(super) words: Vec<String>,
    /// Reads the output of the command before it.
    pub(super) piped: bool,
    /// Scripts of its `$(...)`, backtick and `<(...)` substitutions.
    pub(super) substitutions: Vec<String>,
    /// Files its output is sent to, which are also among the words.
    pub(super) writes: Vec<String>,
}

#[derive(Default)]
struct Lexer {
    commands: Vec<Command>,
    current: Command,
    word: String,
    in_word: bool,
    /// The word has an unquoted `{`, so the shell may spell it out as several.
    braced: bool,
    /// The next word is where a `>` sends the output.
    redirected: bool,
}

impl Lexer {
    fn push(&mut self, ch: char) {
        self.word.push(ch);
        self.in_word = true;
    }

    fn end_word(&mut self) {
        let braced = std::mem::take(&mut self.braced);
        if std::mem::take(&mut self.in_word) {
            let word = std::mem::take(&mut self.word);
            if std::mem::take(&mut self.redirected) {
                self.current.writes.push(word.clone());
            }
            if braced {
                expand_braces(word, &mut self.current.words, &mut MAX_BRACE_STEPS.clone());
            } else {
                self.current.words.push(word);
            }
        }
    }

    fn end_command(&mut self, next_is_piped: bool) {
        self.end_word();
        self.redirected = false;
        let next = Command {
            piped: next_is_piped,
            ..Command::default()
        };
        let done = std::mem::replace(&mut self.current, next);
        if !done.words.is_empty() || !done.substitutions.is_empty() {
            self.commands.push(done);
        }
    }

    /// Keep the scripts `text` substitutes, without running it as one.
    fn substitutions_of(&mut self, text: &str) {
        for command in lex(text) {
            self.current.substitutions.extend(command.substitutions);
        }
    }

    /// Keep a substitution both as text of the word and as a script to read.
    fn substitution(&mut self, open: &str, inner: String, close: char) {
        self.word.push_str(open);
        self.word.push_str(&inner);
        self.word.push(close);
        self.in_word = true;
        self.current.substitutions.push(inner);
    }
}

/// Text up to the `)` that closes an already opened `(`, skipping quoted parentheses.
fn balanced(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    let mut depth = 1usize;
    let mut quote = None;
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            (None | Some('"'), '\\') => {
                out.push(ch);
                out.extend(chars.next());
                continue;
            }
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(ch),
            (None, '(') => depth += 1,
            (None, ')') => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            (None, _) => {}
        }
        out.push(ch);
    }
    out
}

/// Most brace lists one word is expanded through.
const MAX_BRACE_STEPS: usize = 64;

/// `word` as bash and zsh spell out its comma lists: `{rm,-rf}` is two words.
fn expand_braces(word: String, out: &mut Vec<String>, steps: &mut usize) {
    let mut open = Vec::new();
    let mut list = None;
    for (at, ch) in word.char_indices() {
        match ch {
            '{' => open.push((at, Vec::new())),
            ',' => {
                if let Some((_, commas)) = open.last_mut() {
                    commas.push(at);
                }
            }
            '}' => {
                if let Some((start, commas)) = open.pop()
                    && !commas.is_empty()
                    && !word[..start].ends_with('$')
                {
                    list = Some((start, commas, at));
                    break;
                }
            }
            _ => {}
        }
    }
    let Some((start, commas, end)) = list.filter(|_| *steps > 0) else {
        if !word.is_empty() {
            out.push(word);
        }
        return;
    };
    *steps -= 1;
    let mut from = start + 1;
    for to in commas.into_iter().chain([end]) {
        let next = format!("{}{}{}", &word[..start], &word[from..to], &word[end + 1..]);
        expand_braces(next, out, steps);
        from = to + 1;
    }
}

/// The text of a `$'...'` string, its escapes decoded.
fn ansi_quoted(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => break,
            '\\' => {
                let Some(escape) = chars.next() else { break };
                let mut code = |radix: u32, first: Option<char>, most: usize| {
                    let mut digits: String = first.into_iter().collect();
                    while digits.len() < most
                        && let Some(digit) = chars.next_if(|c| c.is_digit(radix))
                    {
                        digits.push(digit);
                    }
                    u32::from_str_radix(&digits, radix)
                        .ok()
                        .and_then(char::from_u32)
                };
                let decoded = match escape {
                    'x' => code(16, None, 2),
                    'u' => code(16, None, 4),
                    'U' => code(16, None, 8),
                    '0'..='7' => code(8, Some(escape), 3),
                    'n' => Some('\n'),
                    't' => Some('\t'),
                    other => Some(other),
                };
                out.extend(decoded);
            }
            other => out.push(other),
        }
    }
    out
}

pub(super) fn lex(script: &str) -> Vec<Command> {
    let mut lexer = Lexer::default();
    let mut chars = script.chars().peekable();
    let mut double = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(next) => {
                    if double && !matches!(next, '"' | '\\' | '$' | '`') {
                        lexer.push('\\');
                    }
                    lexer.push(next);
                }
            },
            '"' => {
                double = !double;
                lexer.in_word = true;
            }
            '$' if chars.peek() == Some(&'(') => {
                chars.next();
                let inner = balanced(&mut chars);
                if inner.starts_with('(') && inner.ends_with(')') {
                    // `$((...))` is arithmetic: only what it substitutes runs.
                    lexer.push('0');
                    lexer.substitutions_of(&inner);
                } else {
                    lexer.substitution("$(", inner, ')');
                }
            }
            '$' if !double && chars.peek() == Some(&'\'') => {
                chars.next();
                lexer.in_word = true;
                let text = ansi_quoted(&mut chars);
                lexer.word.push_str(&text);
            }
            // `$"..."` is a translated string: the text in quotes.
            '$' if !double && chars.peek() == Some(&'"') => {}
            '`' => {
                let inner: String = chars.by_ref().take_while(|c| *c != '`').collect();
                lexer.substitution("`", inner, '`');
            }
            _ if double => lexer.push(ch),
            '\'' => {
                lexer.in_word = true;
                for quoted in chars.by_ref().take_while(|c| *c != '\'') {
                    lexer.word.push(quoted);
                }
            }
            '#' if !lexer.in_word => while chars.next_if(|c| *c != '\n').is_some() {},
            '|' => {
                let or = chars.next_if_eq(&'|').is_some();
                chars.next_if_eq(&'&');
                lexer.end_command(!or);
            }
            '(' if !lexer.in_word && chars.peek() == Some(&'(') => {
                let inner = balanced(&mut chars);
                if inner.contains(['<', '>', '=', '+', '*']) || inner.contains("--") {
                    lexer.substitutions_of(&inner);
                } else {
                    lexer.current.substitutions.push(inner);
                }
                lexer.end_command(false);
            }
            '\n' | ';' | '&' | '(' | ')' => lexer.end_command(false),
            '<' | '>' => {
                lexer.end_word();
                if chars.next_if_eq(&'(').is_some() {
                    let inner = balanced(&mut chars);
                    lexer.substitution("<(", inner, ')');
                } else {
                    // `>&2` and `>|file` belong to the redirection.
                    while chars
                        .next_if(|c| matches!(c, '>' | '<' | '&' | '|'))
                        .is_some()
                    {}
                    lexer.redirected = ch == '>';
                }
            }
            ch if ch.is_whitespace() => lexer.end_word(),
            '{' => {
                lexer.braced |= !lexer.word.ends_with('$');
                lexer.push('{');
            }
            ch => lexer.push(ch),
        }
    }
    lexer.end_command(false);
    lexer.commands
}
