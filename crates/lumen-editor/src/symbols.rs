//! In-file symbol outline: a language-aware scan of a buffer's lines for Go to Symbol and the
//! breadcrumb trail. The language server is the richer source when one is connected; this
//! scanner is the fallback and needs no server, reading the same language names the syntax
//! highlighter uses.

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
    let rest = text.strip_prefix(keyword)?;
    let rest = rest.trim_start();
    let end = rest
        .char_indices()
        .find(|(_, ch)| !(ch.is_alphanumeric() || *ch == '_' || *ch == '$'))
        .map_or(rest.len(), |(at, _)| at);
    (end > 0).then_some(&rest[..end])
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

fn scan_line(line: &str, fam: Family, _container: &str) -> Option<(String, SymbolKind)> {
    let (col, trimmed) = leading_trimmed(line);
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with('#') && fam != Family::Markdown && fam != Family::Python
    {
        return None;
    }
    let _ = col;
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
    if fam == Family::Rust {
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
    }
    if fam == Family::Script {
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
            if let Some(name) = name_after(text, keyword) {
                let after = text[keyword.len() + name.len()..].trim_start();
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
    }
    if fam == Family::Go {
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

/// Scan `lines` for outline symbols of `lang` (extension or language name).
pub fn scan_symbols(lang: &str, lines: &[String]) -> Vec<OutlineSymbol> {
    let fam = family(lang);
    let mut out: Vec<OutlineSymbol> = Vec::new();
    let mut container = String::new();
    let mut container_indent: Option<usize> = None;
    for (index, line) in lines.iter().enumerate() {
        let (col, trimmed) = leading_trimmed(line);
        if let Some(indent) = container_indent
            && !trimmed.is_empty()
            && col <= indent
            && fam != Family::Markdown
        {
            container.clear();
            container_indent = None;
        }
        if let Some((name, kind)) = scan_line(line, fam, &container) {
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
                column: col + trimmed.find(&name).unwrap_or(0),
                container: if nested {
                    container.clone()
                } else {
                    String::new()
                },
                level: if kind == SymbolKind::Heading {
                    trimmed.chars().take_while(|ch| *ch == '#').count()
                } else {
                    0
                },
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
                container_indent = Some(col);
            }
        }
    }
    out
}

/// Symbol chain enclosing `line`: the path of the innermost symbol whose range covers the line
/// (the next sibling ends it) followed by that symbol itself.
pub fn breadcrumbs(symbols: &[OutlineSymbol], line: usize) -> Vec<String> {
    let mut headings: Vec<(usize, String)> = Vec::new();
    let mut trail: Vec<String> = Vec::new();
    let mut current_line = String::new();
    for (index, symbol) in symbols.iter().enumerate() {
        if symbol.line > line {
            break;
        }
        if symbol.kind == SymbolKind::Heading {
            let level = symbol.level.max(1);
            headings.truncate(level - 1);
            headings.push((level, symbol.name.clone()));
            if symbol.line == line {
                current_line = symbol.name.clone();
            }
            continue;
        }
        let next_same_or_shallower = symbols[index + 1..]
            .iter()
            .position(|other| other.line > symbol.line && other.container.is_empty())
            .map(|offset| symbols[index + 1 + offset].line);
        let contains =
            symbol.kind != SymbolKind::Key && next_same_or_shallower.is_none_or(|end| line < end);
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
        if !current_line.is_empty()
            && headings
                .last()
                .is_some_and(|(_, name)| *name == current_line)
        {
            // The heading on this line is already the leaf; ancestors come from the stack.
            let names: Vec<String> = headings.iter().map(|(_, name)| name.clone()).collect();
            return names;
        }
        let names: Vec<String> = headings.into_iter().map(|(_, name)| name).collect();
        return names;
    }
    trail
}

/// The innermost symbol that encloses `line` (its header moved above the viewport): the symbol
/// must start before `line` and the line must stay inside its block, judged by the next symbol
/// at the same container level (or the next heading of the same or a shallower level).
pub fn enclosing_symbol(symbols: &[OutlineSymbol], line: usize) -> Option<&OutlineSymbol> {
    let mut best: Option<&OutlineSymbol> = None;
    for (index, symbol) in symbols.iter().enumerate() {
        if symbol.line >= line {
            break;
        }
        if symbol.kind == SymbolKind::Key {
            continue;
        }
        let end = if symbol.kind == SymbolKind::Heading {
            let level = symbol.level.max(1);
            symbols[index + 1..]
                .iter()
                .find(|other| other.kind == SymbolKind::Heading && other.level.max(1) <= level)
                .map_or(usize::MAX, |other| other.line)
        } else {
            symbols[index + 1..]
                .iter()
                .find(|other| {
                    other.kind != SymbolKind::Heading
                        && (other.container == symbol.container || other.container.is_empty())
                })
                .map_or(usize::MAX, |other| other.line)
        };
        if line < end {
            best = Some(symbol);
        }
    }
    best
}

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
    fn json_and_config_keys_and_breadcrumbs_for_headings() {
        let json = scan_symbols(
            "json",
            &lines("{\n  \"name\": \"lumen\",\n  \"nested\": {\n    \"x\": 1\n  }\n}\n"),
        );
        assert_eq!(
            json.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["name", "nested", "x"]
        );
        let md = scan_symbols("md", &lines("# Top\nintro\n## Child\nbody\n# Other\n"));
        assert_eq!(breadcrumbs(&md, 3), vec!["Top", "Child"]);
        assert_eq!(breadcrumbs(&md, 4), vec!["Other"]);
    }

    #[test]
    fn unknown_language_falls_back_to_brace_blocks() {
        let found = scan_symbols("xyz", &lines("outer_name() {\n  inner() {\n  }\n}\n"));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "outer_name");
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
}
