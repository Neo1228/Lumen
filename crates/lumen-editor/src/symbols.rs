//! In-file symbol outline: a language-aware scan of a buffer's lines for Go to Symbol and the
//! breadcrumb trail. The language server is the richer source when one is connected; this
//! scanner is the fallback and needs no server, reading the same language names the syntax
//! highlighter uses.

use lumen_core::textlines::LineSource;

/// What a symbol in the outline is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Method,
    Struct,
    Class,
    Enum,
    Interface,
    Trait,
    Module,
    Constant,
    Variable,
    Type,
    Heading,
    Key,
    Block,
}

impl SymbolKind {
    /// Short word shown beside the name in the symbol list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Method => "method",
            Self::Struct => "struct",
            Self::Class => "class",
            Self::Enum => "enum",
            Self::Interface => "interface",
            Self::Trait => "trait",
            Self::Module => "mod",
            Self::Constant => "const",
            Self::Variable => "var",
            Self::Type => "type",
            Self::Heading => "heading",
            Self::Key => "key",
            Self::Block => "block",
        }
    }

    /// Single character drawn in the picker glyph column.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Function | Self::Method => "ƒ",
            Self::Struct => "S",
            Self::Class => "C",
            Self::Enum => "E",
            Self::Interface | Self::Trait => "I",
            Self::Module => "M",
            Self::Constant => "c",
            Self::Variable => "v",
            Self::Type => "T",
            Self::Heading => "#",
            Self::Key => "k",
            Self::Block => "{}",
        }
    }
}

/// One symbol of a file, placed on a zero-based line and character column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: usize,
    pub column: usize,
    /// Enclosing symbol name, when the scanner saw an obvious container.
    pub container: String,
    /// Heading level (1 to 6) for Markdown headings, zero otherwise.
    pub level: usize,
}

fn leading_trimmed(line: &str) -> (usize, &str) {
    let trimmed = line.trim_start();
    (line.len() - trimmed.len(), trimmed)
}

fn identifier_prefix(text: &str) -> &str {
    let end = text
        .char_indices()
        .find(|(_, ch)| {
            !(ch.is_alphanumeric() || *ch == '_' || *ch == '$' || *ch == '-' || *ch == '.')
        })
        .map_or(text.len(), |(at, _)| at);
    &text[..end]
}

fn strip_modifiers(mut text: &str) -> &str {
    loop {
        let before = text;
        for prefix in [
            "pub(crate) ",
            "pub(super) ",
            "pub ",
            "private ",
            "protected ",
            "public ",
            "export default ",
            "export ",
            "declare ",
            "abstract ",
            "async ",
            "unsafe ",
            "extern \"C\" ",
            "default ",
            "static ",
            "inline ",
            "open ",
            "data ",
            "sealed ",
        ] {
            if let Some(rest) = text.strip_prefix(prefix) {
                text = rest.trim_start();
            }
        }
        if text == before {
            return text;
        }
    }
}

/// Language family used by the scanner; `Other` still recognises brace blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Rust,
    Python,
    Script,
    Brace,
    Go,
    Java,
    Markdown,
    Json,
    Other,
}

fn family(lang: &str) -> Family {
    match lang.to_ascii_lowercase().as_str() {
        "rs" | "rust" => Family::Rust,
        "py" | "pyw" | "python" | "rb" | "ruby" => Family::Python,
        "js" | "jsx" | "mjs" | "cjs" | "javascript" | "ts" | "tsx" | "mts" | "cts"
        | "typescript" | "php" | "lua" | "ex" | "exs" | "elixir" => Family::Script,
        "go" => Family::Go,
        "java" | "kt" | "kts" | "kotlin" | "cs" | "csharp" | "swift" | "c" | "h" | "cpp" | "cc"
        | "cxx" | "hpp" | "hh" | "hxx" | "scala" => Family::Java,
        "md" | "markdown" | "rst" | "adoc" => Family::Markdown,
        "json" | "jsonc" | "json5" => Family::Json,
        "toml" | "ini" | "cfg" | "conf" | "properties" | "yaml" | "yml" => Family::Brace,
        _ => Family::Other,
    }
}

fn name_after<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    Some(split_name(text, keyword)?.0)
}

/// The identifier after `keyword`, and what follows it. Any amount of space may separate them.
fn split_name<'a>(text: &'a str, keyword: &str) -> Option<(&'a str, &'a str)> {
    let rest = text.strip_prefix(keyword)?;
    let rest = rest.trim_start();
    let end = rest
        .char_indices()
        .find(|(_, ch)| !is_name_char(*ch))
        .map_or(rest.len(), |(at, _)| at);
    (end > 0).then(|| rest.split_at(end))
}

fn is_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// The character column of `name` in `line`, whose text past `indent` bytes is `trimmed`: its
/// first occurrence that is not part of a longer word (`f` in `fn f` is not the `f` of `fn`).
fn name_column(line: &str, indent: usize, trimmed: &str, name: &str) -> usize {
    let at = trimmed
        .match_indices(name)
        .find(|(at, _)| {
            !trimmed[..*at].chars().next_back().is_some_and(is_name_char)
                && !trimmed[at + name.len()..]
                    .chars()
                    .next()
                    .is_some_and(is_name_char)
        })
        .map(|(at, _)| at)
        .or_else(|| trimmed.find(name))
        .unwrap_or(0);
    line.get(..indent + at)
        .map_or(0, |before| before.chars().count())
}

fn signature_before_paren(text: &str) -> Option<&str> {
    let paren = text.find('(')?;
    let head = text[..paren].trim_end();
    let name =
        head.rsplit(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$' || ch == '.'));
    let name = name.into_iter().next().unwrap_or("");
    if name.is_empty()
        || !name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_alphabetic() || ch == '_')
    {
        return None;
    }
    Some(name)
}

fn scan_line(line: &str, fam: Family) -> Option<(String, SymbolKind)> {
    let (col, trimmed) = leading_trimmed(line);
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with('#') && fam != Family::Markdown && fam != Family::Python
    {
        return None;
    }
    if fam == Family::Markdown && trimmed.starts_with('#') {
        let level = trimmed.chars().take_while(|ch| *ch == '#').count();
        if level <= 6 && trimmed.chars().nth(level).is_some_and(char::is_whitespace) {
            let title = trimmed[level..].trim();
            let title = title.strip_suffix('#').map_or(title, str::trim_end);
            if !title.is_empty() {
                return Some((title.to_owned(), SymbolKind::Heading));
            }
        }
        return None;
    }
    if fam == Family::Markdown && trimmed.starts_with("```") {
        return None;
    }
    if fam == Family::Json {
        let key = trimmed
            .strip_prefix('"')
            .and_then(|rest| rest.find("\":").map(|at| &rest[..at]))?;
        if key.is_empty() {
            return None;
        }
        return Some((key.to_owned(), SymbolKind::Key));
    }
    if fam == Family::Python {
        let text = strip_modifiers(trimmed);
        for (keyword, kind) in [
            ("def ", SymbolKind::Function),
            ("class ", SymbolKind::Class),
        ] {
            if let Some(name) = name_after(text, keyword) {
                return Some((name.to_owned(), kind));
            }
        }
        if let Some((name, _)) = text.split_once('=') {
            let name = name.trim_end().trim_start_matches("self.").trim();
            if !name.is_empty()
                && name.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
                && line.contains('=')
                && col == 0
                && !trimmed.starts_with("return")
            {
                return Some((name.to_owned(), SymbolKind::Constant));
            }
        }
        return None;
    }
    let text = strip_modifiers(trimmed);
    if fam == Family::Rust
        && let Some(symbol) = rust_declaration(text)
    {
        return Some(symbol);
    }
    if fam == Family::Script
        && let Some(symbol) = script_declaration(text)
    {
        return Some(symbol);
    }
    if fam == Family::Go
        && let Some(symbol) = go_declaration(text)
    {
        return Some(symbol);
    }
    if matches!(fam, Family::Java | Family::Brace | Family::Other) {
        for (keyword, kind) in [
            ("class ", SymbolKind::Class),
            ("interface ", SymbolKind::Interface),
            ("enum ", SymbolKind::Enum),
            ("struct ", SymbolKind::Struct),
            ("trait ", SymbolKind::Trait),
            ("fun ", SymbolKind::Function),
            ("func ", SymbolKind::Function),
            ("fn ", SymbolKind::Function),
            ("def ", SymbolKind::Function),
            ("func ", SymbolKind::Function),
            ("function ", SymbolKind::Function),
            ("namespace ", SymbolKind::Module),
            ("module ", SymbolKind::Module),
            ("record ", SymbolKind::Struct),
        ] {
            if let Some(name) = name_after(text, keyword) {
                return Some((name.to_owned(), kind));
            }
        }
    }
    if matches!(
        fam,
        Family::Java | Family::Script | Family::Rust | Family::Brace | Family::Go | Family::Other
    ) && trimmed.ends_with('{')
        && !trimmed.starts_with("if ")
        && !trimmed.starts_with("for ")
        && !trimmed.starts_with("while ")
        && !trimmed.starts_with("match ")
        && !trimmed.starts_with("switch ")
        && !trimmed.starts_with("else")
        && !trimmed.starts_with("loop")
        && !trimmed.starts_with('}')
        && let Some(name) = signature_before_paren(text)
    {
        let kind = if fam == Family::Java {
            SymbolKind::Method
        } else {
            SymbolKind::Function
        };
        return Some((name.to_owned(), kind));
    }
    if fam == Family::Brace {
        // TOML sections, YAML keys and INI headers.
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
            return Some((trimmed[1..trimmed.len() - 1].to_owned(), SymbolKind::Module));
        }
        if let Some((key, _)) = trimmed.split_once(':')
            && !key.contains(' ')
            && key
                .chars()
                .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.')
        {
            return Some((key.to_owned(), SymbolKind::Key));
        }
    }
    None
}

/// A Rust item, `impl` blocks by their type.
fn rust_declaration(text: &str) -> Option<(String, SymbolKind)> {
    for (keyword, kind) in [
        ("fn ", SymbolKind::Function),
        ("struct ", SymbolKind::Struct),
        ("enum ", SymbolKind::Enum),
        ("trait ", SymbolKind::Trait),
        ("impl ", SymbolKind::Struct),
        ("mod ", SymbolKind::Module),
        ("const ", SymbolKind::Constant),
        ("static ", SymbolKind::Constant),
        ("type ", SymbolKind::Type),
        ("macro_rules! ", SymbolKind::Function),
    ] {
        if keyword == "impl " {
            if let Some(rest) = text.strip_prefix(keyword) {
                let head = rest.split(" where ").next().unwrap_or(rest).trim();
                let head = head.split('{').next().unwrap_or(head).trim();
                let name = head
                    .split(" for ")
                    .next()
                    .unwrap_or(head)
                    .trim_start_matches('<')
                    .split('<')
                    .next()
                    .unwrap_or(head);
                if !name.is_empty() {
                    return Some((name.trim().to_owned(), SymbolKind::Struct));
                }
            }
            continue;
        }
        if let Some(name) = name_after(text, keyword) {
            return Some((name.to_owned(), kind));
        }
    }
    None
}

/// A JavaScript or TypeScript declaration.
fn script_declaration(text: &str) -> Option<(String, SymbolKind)> {
    for (keyword, kind) in [
        ("function ", SymbolKind::Function),
        ("function* ", SymbolKind::Function),
        ("class ", SymbolKind::Class),
        ("interface ", SymbolKind::Interface),
        ("type ", SymbolKind::Type),
        ("enum ", SymbolKind::Enum),
        ("struct ", SymbolKind::Struct),
        ("trait ", SymbolKind::Trait),
        ("const ", SymbolKind::Constant),
        ("let ", SymbolKind::Variable),
        ("var ", SymbolKind::Variable),
        ("def ", SymbolKind::Function),
        ("fn ", SymbolKind::Function),
        ("func ", SymbolKind::Function),
    ] {
        if let Some((name, after)) = split_name(text, keyword) {
            let after = after.trim_start();
            let is_function = kind == SymbolKind::Function
                || after.starts_with("= (")
                || after.starts_with("= async")
                || after.starts_with("= function");
            let kind = if is_function && kind == SymbolKind::Variable {
                SymbolKind::Function
            } else {
                kind
            };
            return Some((name.to_owned(), kind));
        }
    }
    None
}

/// A Go function, method, type or binding.
fn go_declaration(text: &str) -> Option<(String, SymbolKind)> {
    if let Some(rest) = text.strip_prefix("func ") {
        let rest = rest.trim_start();
        let rest = if rest.starts_with('(') {
            rest.split_once(')')
                .map_or(rest, |(_, after)| after.trim_start())
        } else {
            rest
        };
        let name = identifier_prefix(rest);
        if !name.is_empty() {
            let kind = if text
                .strip_prefix("func ")
                .is_some_and(|r| r.starts_with('('))
            {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            };
            return Some((name.to_owned(), kind));
        }
    }
    for (keyword, kind) in [
        ("type ", SymbolKind::Type),
        ("var ", SymbolKind::Variable),
        ("const ", SymbolKind::Constant),
    ] {
        if let Some(name) = name_after(text, keyword) {
            return Some((name.to_owned(), kind));
        }
    }
    None
}

/// What the outline needs from one line, independent of the lines around it.
#[derive(Clone, Debug, Default)]
struct LineSymbol {
    /// Byte width of the leading whitespace.
    indent: usize,
    blank: bool,
    hit: Option<(String, SymbolKind)>,
    column: usize,
    level: usize,
}

fn parse_line(line: &str, fam: Family) -> LineSymbol {
    let (col, trimmed) = leading_trimmed(line);
    let hit = scan_line(line, fam);
    let (column, level) = hit.as_ref().map_or((0, 0), |(name, kind)| {
        let level = if *kind == SymbolKind::Heading {
            trimmed.chars().take_while(|ch| *ch == '#').count()
        } else {
            0
        };
        (name_column(line, col, trimmed, name), level)
    });
    LineSymbol {
        indent: col,
        blank: trimmed.is_empty(),
        hit,
        column,
        level,
    }
}

/// Place each line's symbol in its container.
fn assemble<'a>(fam: Family, lines: impl Iterator<Item = &'a LineSymbol>) -> Vec<OutlineSymbol> {
    let mut out: Vec<OutlineSymbol> = Vec::new();
    let mut container = "";
    let mut container_indent: Option<usize> = None;
    for (index, line) in lines.enumerate() {
        if let Some(indent) = container_indent
            && !line.blank
            && line.indent <= indent
            && fam != Family::Markdown
        {
            container = "";
            container_indent = None;
        }
        if let Some((name, kind)) = &line.hit {
            let kind = *kind;
            let nested =
                matches!(kind, SymbolKind::Function | SymbolKind::Method) && !container.is_empty();
            out.push(OutlineSymbol {
                name: name.clone(),
                kind: if nested && kind == SymbolKind::Function {
                    SymbolKind::Method
                } else {
                    kind
                },
                line: index,
                column: line.column,
                container: if nested {
                    container.to_owned()
                } else {
                    String::new()
                },
                level: line.level,
            });
            if matches!(
                kind,
                SymbolKind::Class
                    | SymbolKind::Struct
                    | SymbolKind::Trait
                    | SymbolKind::Interface
                    | SymbolKind::Enum
                    | SymbolKind::Module
            ) {
                container = name;
                container_indent = Some(line.indent);
            }
        }
    }
    out
}

/// Scan `lines` for outline symbols of `lang` (extension or language name).
pub fn scan_symbols<L: LineSource + ?Sized>(lang: &str, lines: &L) -> Vec<OutlineSymbol> {
    let fam = family(lang);
    let parsed: Vec<LineSymbol> = lines.all().map(|line| parse_line(line, fam)).collect();
    assemble(fam, parsed.iter())
}

/// Outline state of one buffer, kept between edits so only changed lines are parsed again.
#[derive(Debug, Default)]
pub struct SymbolScanner {
    lang: String,
    lines: Vec<(String, LineSymbol)>,
    /// Lines parsed by the last [`Self::scan`].
    #[cfg(test)]
    parsed: usize,
}

impl SymbolScanner {
    /// The same symbols as [`scan_symbols`].
    pub fn scan<L: LineSource + ?Sized>(&mut self, lang: &str, lines: &L) -> Vec<OutlineSymbol> {
        if self.lang != lang {
            lang.clone_into(&mut self.lang);
            self.lines.clear();
        }
        let fam = family(lang);
        let prefix = self
            .lines
            .iter()
            .zip(lines.all())
            .take_while(|((old, _), new)| old == *new)
            .count();
        let limit = self.lines.len().min(lines.count()) - prefix;
        let suffix = self.lines[prefix..]
            .iter()
            .rev()
            .zip(lines.span(prefix..lines.count()).rev())
            .take(limit)
            .take_while(|((old, _), new)| old == *new)
            .count();
        let old_end = self.lines.len() - suffix;
        let new_end = lines.count() - suffix;
        #[cfg(test)]
        {
            self.parsed = new_end - prefix;
        }
        self.lines.splice(
            prefix..old_end,
            lines
                .span(prefix..new_end)
                .map(|line| (line.to_owned(), parse_line(line, fam))),
        );
        assemble(fam, self.lines.iter().map(|(_, parsed)| parsed))
    }
}

/// Symbol chain enclosing `line`: the path of the innermost symbol whose range covers the line
/// (the next sibling ends it) followed by that symbol itself. `symbols` are in source order.
pub fn breadcrumbs(symbols: &[OutlineSymbol], line: usize) -> Vec<String> {
    let mut headings: Vec<(usize, String)> = Vec::new();
    let mut trail: Vec<String> = Vec::new();
    let mut current_line = String::new();
    let upto = symbols.partition_point(|symbol| symbol.line <= line);
    // The last top-level symbol at or above `line` ends every block that started before it.
    let last_top = symbols[..upto]
        .iter()
        .rev()
        .find(|symbol| symbol.container.is_empty())
        .map(|symbol| symbol.line);
    for symbol in &symbols[..upto] {
        if symbol.kind == SymbolKind::Heading {
            let level = symbol.level.max(1);
            headings.truncate(level - 1);
            headings.push((level, symbol.name.clone()));
            if symbol.line == line {
                current_line = symbol.name.clone();
            }
            continue;
        }
        let contains =
            symbol.kind != SymbolKind::Key && last_top.is_none_or(|top| top <= symbol.line);
        if symbol.line == line || contains {
            if symbol.line == line
                && !symbol.container.is_empty()
                && trail.last().is_none_or(|last| *last != symbol.container)
            {
                trail.push(symbol.container.clone());
            }
            if trail.last().is_none_or(|last| *last != symbol.name) {
                trail.push(symbol.name.clone());
            }
        }
    }
    if !current_line.is_empty() || !headings.is_empty() {
        // Heading documents show the heading chain alone.
        return headings.into_iter().map(|(_, name)| name).collect();
    }
    trail
}

/// The innermost symbol that encloses `line` (its header moved above the viewport): the symbol
/// must start before `line` and the line must stay inside its block, judged by the next symbol
/// at the same container level (or the next heading of the same or a shallower level).
/// `symbols` are in source order.
pub fn enclosing_symbol(symbols: &[OutlineSymbol], line: usize) -> Option<&OutlineSymbol> {
    // Walk upwards, remembering what a later symbol would end: the first symbol nothing ends
    // is the innermost one.
    let upto = symbols.partition_point(|symbol| symbol.line <= line);
    let mut top_level_below = false;
    let mut containers_below: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut heading_below = usize::MAX;
    for symbol in symbols[..upto].iter().rev() {
        let level = symbol.level.max(1);
        if symbol.line < line && symbol.kind != SymbolKind::Key {
            let ended = if symbol.kind == SymbolKind::Heading {
                heading_below <= level
            } else {
                top_level_below || containers_below.contains(symbol.container.as_str())
            };
            if !ended {
                return Some(symbol);
            }
        }
        if symbol.kind == SymbolKind::Heading {
            heading_below = heading_below.min(level);
        } else if symbol.container.is_empty() {
            top_level_below = true;
        } else {
            containers_below.insert(symbol.container.as_str());
        }
    }
    None
}

#[cfg(test)]
mod reference;

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn rust_symbols_cover_functions_types_and_methods() {
        let src = lines(
            "pub struct Engine {\n    speed: u32,\n}\n\nimpl Engine {\n    pub fn start(&mut self) {}\n}\n\npub enum Mode { A }\nfn helper() {}\nconst LIMIT: usize = 3;\n",
        );
        let found = scan_symbols("rs", &src);
        let names: Vec<(&str, SymbolKind)> = found
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.kind))
            .collect();
        assert_eq!(
            names,
            vec![
                ("Engine", SymbolKind::Struct),
                ("Engine", SymbolKind::Struct),
                ("start", SymbolKind::Method),
                ("Mode", SymbolKind::Enum),
                ("helper", SymbolKind::Function),
                ("LIMIT", SymbolKind::Constant),
            ]
        );
        assert_eq!(found[2].line, 5);
        assert_eq!(found[2].container, "Engine");
        let trail = breadcrumbs(&found, 5);
        assert_eq!(trail, vec!["Engine", "start"]);
    }

    #[test]
    fn python_javascript_go_and_markdown_symbols() {
        let py = scan_symbols(
            "py",
            &lines("class Job:\n    def run(self):\n        return 1\nTOP = 3\n"),
        );
        assert_eq!(
            py.iter()
                .map(|s| (s.name.as_str(), s.kind))
                .collect::<Vec<_>>(),
            vec![
                ("Job", SymbolKind::Class),
                ("run", SymbolKind::Method),
                ("TOP", SymbolKind::Constant)
            ]
        );
        let js = scan_symbols(
            "ts",
            &lines("export class Panel {\n  open(): void {\n  }\n}\nexport function boot() {}\n"),
        );
        let names: Vec<&str> = js.iter().map(|s| s.name.as_str()).collect();
        assert!(
            names.contains(&"Panel") && names.contains(&"open") && names.contains(&"boot"),
            "{names:?}"
        );
        let go = scan_symbols(
            "go",
            &lines("func Start() {\n}\nfunc (s *Server) Serve() {\n}\ntype Conf struct {\n}\n"),
        );
        let kinds: Vec<(&str, SymbolKind)> = go.iter().map(|s| (s.name.as_str(), s.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                ("Start", SymbolKind::Function),
                ("Serve", SymbolKind::Method),
                ("Conf", SymbolKind::Type)
            ]
        );
        let md = scan_symbols("md", &lines("# Title\n## Setup\nbody\n### Details\n"));
        assert_eq!(
            md.iter()
                .map(|s| (s.name.as_str(), s.line))
                .collect::<Vec<_>>(),
            vec![("Title", 0), ("Setup", 1), ("Details", 3)]
        );
    }

    #[test]
    fn enclosing_symbol_tracks_the_block_around_a_line() {
        let src = lines(
            "fn first() {\n    let a = 1;\n}\nimpl Engine {\n    fn start(&self) {\n        work();\n    }\n    fn stop(&self) {\n        done();\n    }\n}\n",
        );
        let found = scan_symbols("rs", &src);
        assert_eq!(
            enclosing_symbol(&found, 1).map(|s| s.name.as_str()),
            Some("first")
        );
        assert_eq!(
            enclosing_symbol(&found, 0),
            None,
            "header line is not sticky"
        );
        assert_eq!(
            enclosing_symbol(&found, 5).map(|s| s.name.as_str()),
            Some("start"),
            "method body"
        );
        assert_eq!(
            enclosing_symbol(&found, 8).map(|s| s.name.as_str()),
            Some("stop"),
            "next method ends the previous one"
        );
        assert_eq!(enclosing_symbol(&found, 3), None, "impl header line");
        assert_eq!(
            enclosing_symbol(&found, 4).map(|s| s.name.as_str()),
            Some("Engine"),
            "inside the impl header's block"
        );
    }

    /// Incremental scans and the linear trail lookups match the previous whole-file code.
    #[test]
    fn incremental_outline_matches_the_previous_algorithms_on_random_edits() {
        const PIECES: &[&str] = &[
            "fn a", "class B", "impl C", "struct D", "def e", "mod m", "const K", "\"k\":", "# H",
            "## I", "### J", "  ", "    ", "\t", "(", ")", " {", "}", " = 1", "pub ", "x", "é",
            "let  ", "변수", "[s]", "key: v", "```", "// ",
        ];
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut below = move |bound: usize| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            (state.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize % bound
        };
        for seed in 0..300 {
            let lang = ["rs", "py", "ts", "go", "java", "md", "json", "toml", "txt"][below(9)];
            let mut buffer: Vec<String> = Vec::new();
            let mut scanner = SymbolScanner::default();
            for step in 0..30 {
                let at = below(buffer.len() + 1);
                let end = (at + below(3)).min(buffer.len());
                let added: Vec<String> = (0..below(4))
                    .map(|_| (0..below(4)).map(|_| PIECES[below(PIECES.len())]).collect())
                    .collect();
                buffer.splice(at..end, added);
                let symbols = scanner.scan(lang, &buffer);
                assert_eq!(
                    symbols,
                    reference::scan_symbols(lang, &buffer),
                    "seed {seed} step {step} {lang} {buffer:?}"
                );
                for line in 0..=buffer.len() {
                    assert_eq!(
                        breadcrumbs(&symbols, line),
                        reference::breadcrumbs(&symbols, line),
                        "seed {seed} line {line} {lang} {buffer:?}"
                    );
                    assert_eq!(
                        enclosing_symbol(&symbols, line),
                        reference::enclosing_symbol(&symbols, line),
                        "seed {seed} line {line} {lang} {buffer:?}"
                    );
                }
            }
        }
    }
    /// Every Script-family name, with the spacing and scripts that broke byte arithmetic.
    #[test]
    fn multibyte_names_after_odd_spacing_are_found_at_their_character_column() {
        let script = [
            "js",
            "jsx",
            "mjs",
            "cjs",
            "javascript",
            "ts",
            "tsx",
            "mts",
            "cts",
            "typescript",
            "php",
            "lua",
            "ex",
            "exs",
            "elixir",
        ];
        for lang in script {
            for (line, name, kind) in [
                ("let  변수 = () => 1", "변수", SymbolKind::Function),
                ("const  é = 1", "é", SymbolKind::Constant),
                ("var\u{20}\u{3000}\t名前=2", "名前", SymbolKind::Variable),
                (
                    "  export   let    π = async () => {}",
                    "π",
                    SymbolKind::Function,
                ),
                ("function  𝑓(x) {", "𝑓", SymbolKind::Function),
                ("\u{3000}class   Ünit", "Ünit", SymbolKind::Class),
                ("type  타입 = {", "타입", SymbolKind::Type),
            ] {
                let found = scan_symbols(lang, &[line.to_owned()]);
                assert_eq!(found.len(), 1, "{lang} {line:?}: {found:?}");
                assert_eq!(
                    (found[0].name.as_str(), found[0].kind),
                    (name, kind),
                    "{lang} {line:?}"
                );
                let at = line.chars().count() - line[line.find(name).unwrap()..].chars().count();
                assert_eq!(found[0].column, at, "{lang} {line:?}");
            }
        }
    }

    /// The column is the name's, not the first place its letters happen to occur.
    #[test]
    fn a_symbol_column_counts_characters_up_to_the_name() {
        for (lang, line, name) in [
            ("go", "func (s *서버) Start() {", "Start"),
            ("rs", "fn f() {}", "f"),
            ("rs", "mod m;", "m"),
            ("py", "def d(é):", "d"),
            ("java", "    public void 시작() {", "시작"),
        ] {
            let found = scan_symbols(lang, &[line.to_owned()]);
            let at = line[..line
                .rfind(&format!("{name}("))
                .unwrap_or_else(|| line.rfind(name).unwrap())]
                .chars()
                .count();
            assert_eq!(
                (found[0].name.as_str(), found[0].column),
                (name, at),
                "{line:?}"
            );
        }
    }

    /// No line of text, however odd, makes the scanner panic.
    #[test]
    fn random_utf8_lines_never_panic_the_scanner() {
        const PIECES: &[&str] = &[
            "let ",
            "const ",
            "var ",
            "type ",
            "class ",
            "function ",
            "function* ",
            "fn ",
            "def ",
            "func ",
            "enum ",
            "struct ",
            "impl ",
            " for ",
            " where ",
            "export ",
            "pub ",
            "static ",
            "async ",
            "mod ",
            "trait ",
            " ",
            "  ",
            "\t",
            "\u{3000}",
            "\u{a0}",
            "\u{200b}",
            "=",
            " = (",
            " = async",
            "(",
            ")",
            "{",
            "}",
            "<",
            ">",
            "[",
            "]",
            ":",
            "\"",
            "\":",
            "#",
            "##",
            "```",
            "//",
            "/*",
            "*/",
            "'",
            "`",
            ".",
            "self.",
            "return",
            "if ",
            "x",
            "_",
            "$",
            "é",
            "e\u{301}",
            "변수",
            "名",
            "𝑓",
            "🙂",
            "İ",
            "ǅ",
            "\u{202e}",
            "\r",
            "\0",
            "\\",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut below = move |bound: usize| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
        };
        let mut scanner = SymbolScanner::default();
        for round in 0..20_000 {
            let lang = [
                "rs", "py", "ts", "lua", "php", "ex", "go", "java", "md", "json", "toml", "txt",
            ][below(12)];
            let lines: Vec<String> = (0..1 + below(3))
                .map(|_| {
                    (0..below(10))
                        .map(|_| {
                            if below(8) == 0 {
                                char::from_u32(below(0x11_0000) as u32)
                                    .unwrap_or('\u{fffd}')
                                    .to_string()
                            } else {
                                PIECES[below(PIECES.len())].to_owned()
                            }
                        })
                        .collect()
                })
                .collect();
            let found = scanner.scan(lang, &lines);
            for symbol in &found {
                assert!(
                    symbol.column <= lines[symbol.line].chars().count(),
                    "round {round} {lang} {lines:?} {symbol:?}"
                );
            }
            for line in 0..=lines.len() {
                let _ = breadcrumbs(&found, line);
                let _ = enclosing_symbol(&found, line);
            }
        }
    }

    #[test]
    fn a_keystroke_in_a_large_file_parses_one_line() {
        let mut buffer: Vec<String> = (0..20_000).map(|i| format!("fn f{i}() {{}}")).collect();
        let mut scanner = SymbolScanner::default();
        assert_eq!(scanner.scan("rs", &buffer).len(), 20_000);
        assert_eq!(scanner.parsed, 20_000);
        buffer[10_000].push(' ');
        assert_eq!(scanner.scan("rs", &buffer).len(), 20_000);
        assert_eq!(scanner.parsed, 1);
    }
}
