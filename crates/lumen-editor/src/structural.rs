//! Structural search, rewrite and symbol outlines over tree-sitter trees.
//!
//! A pattern is a piece of code in the searched language with metavariables: `$A` stands for one
//! node, `$$$ARGS` for any number of them. It matches by syntax, not by text, so spacing, line
//! breaks and comments do not matter and nothing matches inside a string. Matching is done by
//! `ast-grep-core`; the grammar set is Rust, TypeScript, TSX (also used for JavaScript and JSX),
//! Python and Go.

use std::borrow::Cow;
use std::ops::Range;

use ast_grep_core::matcher::{Pattern, PatternBuilder, PatternError};
use ast_grep_core::tree_sitter::{LanguageExt, StrDoc, TSLanguage};
use ast_grep_core::{Language, Node};

/// Largest source the structural tools parse.
pub const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
/// Deepest nesting an outline follows (`mod` in `impl` in `mod`).
const MAX_OUTLINE_DEPTH: u8 = 3;
/// Longest symbol name an outline keeps, in characters.
const MAX_NAME_CHARS: usize = 80;

/// A language with a bundled grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grammar {
    Rust,
    TypeScript,
    /// TSX, and every JavaScript file.
    Tsx,
    Python,
    Go,
}

impl Grammar {
    pub const ALL: [Self; 5] = [
        Self::Rust,
        Self::TypeScript,
        Self::Tsx,
        Self::Python,
        Self::Go,
    ];

    /// The grammar that reads `path`, by its extension.
    #[must_use]
    pub fn for_path(path: &str) -> Option<Self> {
        let (_, extension) = path.rsplit_once('.')?;
        Some(match extension.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "tsx" | "js" | "jsx" | "mjs" | "cjs" => Self::Tsx,
            "py" | "pyi" => Self::Python,
            "go" => Self::Go,
            _ => return None,
        })
    }
}

impl Language for Grammar {
    /// Rust, Python and Go identifiers cannot start with `$`, so the metavariable sigil is
    /// swapped for a letter their grammars accept.
    fn pre_process_pattern<'q>(&self, query: &'q str) -> Cow<'q, str> {
        let expando = self.expando_char();
        if expando == '$' || !query.contains('$') {
            return Cow::Borrowed(query);
        }
        let mut out = String::with_capacity(query.len() + 8);
        let mut dollars = 0;
        for ch in query.chars() {
            if ch == '$' {
                dollars += 1;
                continue;
            }
            // `$A`, `$_`, `$$A`, `$$$A` and the anonymous `$$$`.
            let meta = matches!(ch, 'A'..='Z' | '_') || dollars == 3;
            let sigil = if meta { expando } else { '$' };
            out.extend(std::iter::repeat_n(sigil, dollars));
            dollars = 0;
            out.push(ch);
        }
        let sigil = if dollars == 3 { expando } else { '$' };
        out.extend(std::iter::repeat_n(sigil, dollars));
        Cow::Owned(out)
    }

    fn expando_char(&self) -> char {
        match self {
            Self::TypeScript | Self::Tsx => '$',
            Self::Rust | Self::Python | Self::Go => 'µ',
        }
    }

    fn kind_to_id(&self, kind: &str) -> u16 {
        self.get_ts_language().id_for_node_kind(kind, true)
    }

    fn field_to_id(&self, field: &str) -> Option<u16> {
        self.get_ts_language()
            .field_id_for_name(field)
            .map(|id| id.get())
    }

    fn build_pattern(&self, builder: &PatternBuilder<'_>) -> Result<Pattern, PatternError> {
        builder.build(|source| StrDoc::try_new(source, *self))
    }
}

impl LanguageExt for Grammar {
    fn get_ts_language(&self) -> TSLanguage {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
        }
    }
}

type Tree = ast_grep_core::AstGrep<StrDoc<Grammar>>;

/// Go reads `pkg.Call(x)` outside a function as a type conversion, so a pattern that is a
/// statement is parsed inside one. `None` when it is not a statement.
fn go_statement(pattern: &str) -> Option<Pattern> {
    let context = format!("package p\nfunc f() {{ {pattern} }}");
    let tree = parse(Grammar::Go, &Grammar::Go.pre_process_pattern(&context))?;
    if error_count(tree.root()) > 0 {
        return None;
    }
    let block = tree
        .root()
        .dfs()
        .find(|node| node.kind() == "statement_list")?;
    let mut statements = block.children().filter(Node::is_named);
    let mut statement = statements.next()?;
    if statements.next().is_some() {
        return None;
    }
    if statement.kind() == "expression_statement" {
        statement = statement.child(0)?;
    }
    let kind = statement.kind().into_owned();
    Pattern::contextual(&context, &kind, Grammar::Go).ok()
}

fn parse(grammar: Grammar, source: &str) -> Option<Tree> {
    if source.len() > MAX_SOURCE_BYTES {
        return None;
    }
    StrDoc::try_new(source, grammar).ok().map(Tree::doc)
}

fn error_count(node: Node<'_, StrDoc<Grammar>>) -> usize {
    node.dfs()
        .filter(|node| node.is_error() || node.is_missing())
        .count()
}

/// One match of a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub range: Range<usize>,
    /// What a rewrite puts there.
    pub replacement: Option<String>,
}

/// Why a rule cannot be used, or a rewrite cannot be applied. The English texts are message
/// templates the app translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleError {
    /// The pattern is empty, is more than one node or does not parse.
    Pattern,
    /// The replacement names a metavariable the pattern does not capture.
    UnknownVariable(String),
    /// The file is too large or the parser gave up.
    Unparsed,
    /// The rewritten file would have syntax errors the original does not.
    BreaksSyntax,
}

impl std::fmt::Display for RuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pattern => f.write_str("the pattern does not parse as a single piece of code"),
            Self::UnknownVariable(name) => {
                write!(
                    f,
                    "the replacement uses ${name}, which the pattern does not capture"
                )
            }
            Self::Unparsed => f.write_str("the file could not be parsed"),
            Self::BreaksSyntax => f.write_str("the replacement would leave a syntax error"),
        }
    }
}

impl std::error::Error for RuleError {}

/// A pattern, and optionally what to put in place of each match, compiled for one grammar.
#[derive(Clone)]
pub struct Rule {
    grammar: Grammar,
    pattern: Pattern,
    rewrite: Option<String>,
}

impl std::fmt::Debug for Rule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rule")
            .field("grammar", &self.grammar)
            .field("rewrite", &self.rewrite)
            .finish_non_exhaustive()
    }
}

/// Names written as `$NAME` or `$$$NAME` in a replacement.
fn variables(template: &str) -> impl Iterator<Item = &str> {
    template.split('$').skip(1).filter_map(|rest| {
        let end = rest
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        name.starts_with(|c: char| c.is_ascii_uppercase())
            .then_some(name)
    })
}

impl Rule {
    pub fn new(grammar: Grammar, pattern: &str, rewrite: Option<&str>) -> Result<Self, RuleError> {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return Err(RuleError::Pattern);
        }
        let compiled = match (grammar == Grammar::Go)
            .then(|| go_statement(pattern))
            .flatten()
        {
            Some(compiled) => compiled,
            None => Pattern::try_new(pattern, grammar).map_err(|_unusable| RuleError::Pattern)?,
        };
        if compiled.has_error() {
            return Err(RuleError::Pattern);
        }
        if let Some(template) = rewrite {
            let captured = compiled.defined_vars();
            if let Some(unknown) = variables(template).find(|name| !captured.contains(name)) {
                return Err(RuleError::UnknownVariable(unknown.to_owned()));
            }
        }
        Ok(Self {
            grammar,
            pattern: compiled,
            rewrite: rewrite.map(str::to_owned),
        })
    }

    #[must_use]
    pub fn grammar(&self) -> Grammar {
        self.grammar
    }

    /// Matches in source order, outermost first and never overlapping, at most `limit`.
    #[must_use]
    pub fn find(&self, source: &str, limit: usize) -> Vec<Hit> {
        parse(self.grammar, source)
            .map(|tree| self.hits(&tree, limit))
            .unwrap_or_default()
    }

    fn hits(&self, tree: &Tree, limit: usize) -> Vec<Hit> {
        let mut hits: Vec<Hit> = Vec::new();
        let mut end = 0;
        for found in tree.root().find_all(&self.pattern) {
            if hits.len() >= limit {
                break;
            }
            let (range, replacement) = match &self.rewrite {
                Some(template) => {
                    let edit = found.make_edit(&self.pattern, &template.as_str());
                    (
                        edit.position..edit.position + edit.deleted_length,
                        Some(String::from_utf8_lossy(&edit.inserted_text).into_owned()),
                    )
                }
                None => (found.range(), None),
            };
            if range.start < end || range.is_empty() {
                continue;
            }
            end = range.end;
            hits.push(Hit { range, replacement });
        }
        hits
    }

    /// `source` with every match replaced, and how many there were. Refuses a result that has
    /// more syntax errors than the source.
    pub fn apply(&self, source: &str) -> Result<(String, usize), RuleError> {
        let tree = parse(self.grammar, source).ok_or(RuleError::Unparsed)?;
        let hits = self.hits(&tree, usize::MAX);
        let mut out = source.to_owned();
        let mut count = 0;
        for hit in hits.iter().rev() {
            if let Some(replacement) = &hit.replacement
                && out.get(hit.range.clone()).is_some()
            {
                out.replace_range(hit.range.clone(), replacement);
                count += 1;
            }
        }
        if count > 0 {
            let after = parse(self.grammar, &out).ok_or(RuleError::Unparsed)?;
            if error_count(after.root()) > error_count(tree.root()) {
                return Err(RuleError::BreaksSyntax);
            }
        }
        Ok((out, count))
    }
}

/// One entry of a file's outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// The language's own keyword (`fn`, `struct`, `class`, `def`, `func`, ...).
    pub kind: &'static str,
    pub name: String,
    /// 1-based line of the declaration.
    pub line: u32,
    /// Nesting below the file: methods of a type are 1.
    pub depth: u8,
}

/// Declarations of `source` in order: items, and the members of containers.
#[must_use]
pub fn outline(grammar: Grammar, source: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    if let Some(tree) = parse(grammar, source) {
        collect(grammar, tree.root(), 0, &mut out);
    }
    out
}

fn short(text: &str) -> String {
    let flat: Vec<&str> = text.split_whitespace().collect();
    let flat = flat.join(" ");
    match flat.char_indices().nth(MAX_NAME_CHARS) {
        Some((at, _)) => format!("{}…", &flat[..at]),
        None => flat,
    }
}

fn field_text(node: &Node<'_, StrDoc<Grammar>>, field: &str) -> Option<String> {
    node.field(field).map(|child| short(&child.text()))
}

fn collect(grammar: Grammar, parent: Node<'_, StrDoc<Grammar>>, depth: u8, out: &mut Vec<Symbol>) {
    for node in parent.children() {
        declare(grammar, node, depth, out);
    }
}

fn declare(grammar: Grammar, node: Node<'_, StrDoc<Grammar>>, depth: u8, out: &mut Vec<Symbol>) {
    let line = u32::try_from(node.start_pos().line() + 1).unwrap_or(u32::MAX);
    let mut push = |kind: &'static str, name: Option<String>| {
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            out.push(Symbol {
                kind,
                name,
                line,
                depth,
            });
        }
    };
    let kind = node.kind();
    // Containers list their members one level down.
    let mut body = None;
    match (grammar, kind.as_ref()) {
        (Grammar::Rust, "function_item" | "function_signature_item") => {
            push("fn", field_text(&node, "name"));
        }
        (Grammar::Rust, "struct_item" | "union_item") => push("struct", field_text(&node, "name")),
        (Grammar::Rust, "enum_item") => push("enum", field_text(&node, "name")),
        (Grammar::Rust, "type_item") => push("type", field_text(&node, "name")),
        (Grammar::Rust, "const_item") => push("const", field_text(&node, "name")),
        (Grammar::Rust, "static_item") => push("static", field_text(&node, "name")),
        (Grammar::Rust, "macro_definition") => push("macro", field_text(&node, "name")),
        (Grammar::Rust, "trait_item") => {
            push("trait", field_text(&node, "name"));
            body = node.field("body");
        }
        (Grammar::Rust, "impl_item") => {
            let target = field_text(&node, "type");
            let name = match (field_text(&node, "trait"), target) {
                (Some(of), Some(target)) => Some(format!("{of} for {target}")),
                (_, target) => target,
            };
            push("impl", name);
            body = node.field("body");
        }
        (Grammar::Rust, "mod_item") => {
            let name = field_text(&node, "name");
            // A test module's cases are noise in a map.
            if name.as_deref() != Some("tests") {
                body = node.field("body");
            }
            push("mod", name);
        }
        (
            Grammar::TypeScript | Grammar::Tsx,
            "function_declaration" | "generator_function_declaration" | "function_signature",
        ) => push("function", field_text(&node, "name")),
        (
            Grammar::TypeScript | Grammar::Tsx,
            "class_declaration" | "abstract_class_declaration",
        ) => {
            push("class", field_text(&node, "name"));
            body = node.field("body");
        }
        (Grammar::TypeScript | Grammar::Tsx, "interface_declaration") => {
            push("interface", field_text(&node, "name"));
        }
        (Grammar::TypeScript | Grammar::Tsx, "type_alias_declaration") => {
            push("type", field_text(&node, "name"));
        }
        (Grammar::TypeScript | Grammar::Tsx, "enum_declaration") => {
            push("enum", field_text(&node, "name"));
        }
        (Grammar::TypeScript | Grammar::Tsx, "internal_module") => {
            push("namespace", field_text(&node, "name"));
            body = node.field("body");
        }
        (Grammar::TypeScript | Grammar::Tsx, "method_definition") => {
            push("method", field_text(&node, "name"));
        }
        (Grammar::TypeScript | Grammar::Tsx, "lexical_declaration") if depth == 0 => {
            for declarator in node.children() {
                if declarator.kind() != "variable_declarator" {
                    continue;
                }
                let function = declarator.field("value").is_some_and(|value| {
                    matches!(
                        value.kind().as_ref(),
                        "arrow_function" | "function_expression"
                    )
                });
                push(
                    if function { "function" } else { "const" },
                    field_text(&declarator, "name"),
                );
            }
        }
        (Grammar::TypeScript | Grammar::Tsx, "export_statement" | "expression_statement") => {
            // `export class A {}`, `namespace N {}`: the declaration is inside.
            for child in node.children() {
                declare(grammar, child, depth, out);
            }
        }
        (Grammar::Python, "function_definition") => push("def", field_text(&node, "name")),
        (Grammar::Python, "class_definition") => {
            push("class", field_text(&node, "name"));
            body = node.field("body");
        }
        (Grammar::Python, "decorated_definition") => {
            if let Some(inner) = node.field("definition") {
                declare(grammar, inner, depth, out);
            }
        }
        (Grammar::Go, "function_declaration") => push("func", field_text(&node, "name")),
        (Grammar::Go, "method_declaration") => {
            let name = field_text(&node, "name").map(|name| match field_text(&node, "receiver") {
                Some(receiver) => format!("{receiver} {name}"),
                None => name,
            });
            push("func", name);
        }
        (Grammar::Go, "type_declaration" | "const_declaration") => {
            let label = if kind == "type_declaration" {
                "type"
            } else {
                "const"
            };
            for spec in node.children().filter(Node::is_named) {
                push(label, field_text(&spec, "name"));
            }
        }
        _ => {}
    }
    if let Some(body) = body
        && depth < MAX_OUTLINE_DEPTH
    {
        collect(grammar, body, depth + 1, out);
    }
}

#[cfg(test)]
mod tests;
