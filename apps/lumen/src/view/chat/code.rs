//! Code-line helpers shared by chat code blocks, the viewer and approvals: language labels, syntax highlighting runs, stable element keys.

use crate::state::Carry;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::mono_width;
use crate::view::theme::{
    accent, code_cmt, code_constant, code_control, code_fn, code_kw, code_num, code_str, code_text,
    code_type, code_variable, green, red, yellow,
};

/// Code-fence language label: picker labels, then aliases, then the raw fence tag.
pub(in crate::view) fn code_fence_language_label(tag: &str) -> String {
    let key = tag.trim().to_ascii_lowercase();
    if key.is_empty() {
        return tr("chat.code.plain_text");
    }
    let known = |value: &str| -> Option<&'static str> {
        Some(match value {
            "bash" => "Bash",             // i18n-ignore
            "c" => "C",                   // i18n-ignore
            "carousel" => "carousel",     // i18n-ignore
            "cpp" => "C++",               // i18n-ignore
            "css" => "CSS",               // i18n-ignore
            "diff" => "Diff",             // i18n-ignore
            "go" => "Go",                 // i18n-ignore
            "graphql" => "GraphQL",       // i18n-ignore
            "html" => "HTML",             // i18n-ignore
            "java" => "Java",             // i18n-ignore
            "javascript" => "JavaScript", // i18n-ignore
            "json" => "JSON",             // i18n-ignore
            "kotlin" => "Kotlin",         // i18n-ignore
            "markdown" => "Markdown",     // i18n-ignore
            "mermaid" => "Mermaid",       // i18n-ignore
            "powershell" => "PowerShell", // i18n-ignore
            "python" => "Python",         // i18n-ignore
            "ruby" => "Ruby",             // i18n-ignore
            "rust" => "Rust",             // i18n-ignore
            "scss" => "SCSS",             // i18n-ignore
            "shell" => "Shell",           // i18n-ignore
            "sql" => "SQL",               // i18n-ignore
            "swift" => "Swift",           // i18n-ignore
            "typescript" => "TypeScript", // i18n-ignore
            "xml" => "XML",               // i18n-ignore
            "yaml" => "YAML",             // i18n-ignore
            _ => return None,
        })
    };
    if let Some(label) = known(&key) {
        return label.to_owned();
    }
    let alias = match key.as_str() {
        "c++" | "cc" | "cxx" | "hpp" => "cpp",
        "cjs" | "js" | "mjs" => "javascript",
        "gql" => "graphql",
        "h" => "c",
        "htm" | "svg" => {
            if key == "svg" {
                "xml"
            } else {
                "html"
            }
        }
        "kt" | "kts" => "kotlin",
        "md" => "markdown",
        "mts" | "ts" => "typescript",
        "patch" => "diff",
        "plain" | "plaintext" | "text" | "txt" => "",
        "ps" | "ps1" | "pwsh" => "powershell",
        "py" => "python",
        "rb" => "ruby",
        "rs" => "rust",
        "sh" | "shellscript" | "zsh" => "shell",
        "yml" => "yaml",
        "ets" | "arkts" => return "ArkTS".to_owned(), // i18n-ignore
        _ => {
            return match key.as_str() {
                "jsx" => "JSX",                          // i18n-ignore
                "tsx" => "TSX",                          // i18n-ignore
                "toml" => "TOML",                        // i18n-ignore
                "php" => "PHP",                          // i18n-ignore
                "lua" => "Lua",                          // i18n-ignore
                "zig" => "Zig",                          // i18n-ignore
                "dockerfile" | "docker" => "Dockerfile", // i18n-ignore
                "csharp" | "cs" => "C#",                 // i18n-ignore
                "jsonc" => "JSONC",                      // i18n-ignore
                "ini" => "INI",                          // i18n-ignore
                "make" | "makefile" => "Makefile",       // i18n-ignore
                _ => tag,
            }
            .to_owned();
        }
    };
    if alias.is_empty() {
        return tr("chat.code.plain_text");
    }
    known(alias).unwrap_or(tag).to_owned()
}

pub(in crate::view) fn stable_key(prefix: &str, source: &str, lang: &str, seq: usize) -> String {
    stable_key_of(prefix, std::iter::once(source), lang, seq)
}

/// [`stable_key`] over a source made of several pieces: hashes their bytes back to back, so the
/// key equals `stable_key` of the pieces concatenated, without building that string.
pub(in crate::view) fn stable_key_of<'a>(
    prefix: &str,
    sources: impl IntoIterator<Item = &'a str>,
    lang: &str,
    seq: usize,
) -> String {
    let hash = sources.into_iter().fold(STABLE_KEY_SEED, |hash, source| {
        stable_key_feed(hash, source.bytes())
    });
    stable_key_from(prefix, hash, lang, seq)
}

/// Where [`stable_key`] starts, and the pieces it is made of: the state after the source can be
/// kept and fed only what a streaming source gained.
pub(in crate::view) const STABLE_KEY_SEED: u64 = 1469598103934665603;

pub(in crate::view) fn stable_key_feed(hash: u64, bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
    })
}

/// [`stable_key`] of a source whose bytes are already in `hash`.
pub(in crate::view) fn stable_key_from(prefix: &str, hash: u64, lang: &str, seq: usize) -> String {
    let hash = stable_key_feed(hash, lang.bytes().chain(seq.to_le_bytes()));
    format!("{prefix}.{hash:x}")
}

pub(in crate::view) fn code_line_el_sized(line: &str, lang: &str, size: f32, height: f32) -> El {
    code_line_el_carried(line, lang, Carry::None, size, height)
}

/// Highlight a line that starts inside `carry` (a comment or string opened on an earlier line).
pub(in crate::view) fn highlight_with_carry(
    line: &str,
    lang: &str,
    carry: Carry,
) -> Vec<(String, Color)> {
    // Source lines, diffs and fenced blocks all draw through here: hidden characters are shown.
    let line = &*lumen_core::visible::reveal(line);
    let Some((closer, comment)) = carry.closer() else {
        return highlight_code_line(line, lang);
    };
    let color = if comment { code_cmt() } else { code_str() };
    let Some(end) = line.find(closer).map(|at| at + closer.len()) else {
        return vec![(line.to_owned(), color)];
    };
    let mut out = vec![(line[..end].to_owned(), color)];
    out.extend(highlight_code_line(&line[end..], lang));
    out
}

/// [`code_line_el_sized`] for a line that starts inside `carry`.
pub(in crate::view) fn code_line_el_carried(
    line: &str,
    lang: &str,
    carry: Carry,
    size: f32,
    height: f32,
) -> El {
    let mut out = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .gap(0.0)
        .align(Align::Start);
    for (text, color) in highlight_with_carry(line, lang, carry) {
        if text.is_empty() {
            continue;
        }
        let width = mono_width(&text, size) + 0.35;
        out = out.child(
            El::mono(text, size, color).size(Size::Fixed(width.max(1.0)), Size::Fixed(height)),
        );
    }
    out
}

/// Width `code_line_el_sized` lays `line` out at: the highlighted segments side by side.
pub(in crate::view) fn code_line_width(line: &str, lang: &str, size: f32) -> f32 {
    highlight_code_line(&lumen_core::visible::reveal(line), lang)
        .iter()
        .filter(|(text, _)| !text.is_empty())
        .map(|(text, _)| (mono_width(text, size) + 0.35).max(1.0))
        .sum()
}

/// X of every char boundary of `line` as `code_line_el_sized` draws it: each segment starts
/// where the ones before it end, their slack included, so a selection covers its own chars.
pub(in crate::view) fn code_line_boundaries(line: &str, lang: &str, size: f32) -> Vec<f32> {
    let cell = mono_width("0", size);
    let mut out = vec![0.0];
    let mut left = 0.0;
    for (text, _) in highlight_code_line(&lumen_core::visible::reveal(line), lang) {
        if text.is_empty() {
            continue;
        }
        let ascii = text.is_ascii();
        let mut end = 0;
        for ch in text.chars() {
            end += ch.len_utf8();
            out.push(
                left + if ascii {
                    cell * end as f32
                } else {
                    mono_width(&text[..end], size)
                },
            );
        }
        left += (mono_width(&text, size) + 0.35).max(1.0);
    }
    out
}

/// Normalize a fence tag or file extension to the language name the highlighter knows.
fn syntax_lang(lang: &str) -> String {
    let lower = lang.trim().trim_start_matches('.').to_ascii_lowercase();
    match lower.as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyw" => "python",
        "rb" => "ruby",
        "sh" | "bash" | "zsh" | "shellscript" => "shell",
        "yml" => "yaml",
        "md" => "markdown",
        "c++" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "h" => "c",
        "cs" => "csharp",
        "kt" | "kts" => "kotlin",
        "htm" => "html",
        "svg" => "xml",
        "jsonc" | "json5" => "json",
        "cfg" | "conf" | "properties" => "ini",
        "ps1" | "pwsh" | "powershell" => "powershell",
        "pl" | "pm" => "perl",
        "ex" | "exs" => "elixir",
        "patch" => "diff",
        "plain" | "plaintext" | "text" | "txt" => "plaintext",
        other => other,
    }
    .to_owned()
}

fn uses_hash_comment(lang: &str) -> bool {
    matches!(
        lang,
        "python"
            | "shell"
            | "yaml"
            | "toml"
            | "ruby"
            | "perl"
            | "r"
            | "elixir"
            | "powershell"
            | "dockerfile"
            | "makefile"
            | "ini"
    )
}

fn uses_dash_comment(lang: &str) -> bool {
    matches!(lang, "sql" | "lua" | "haskell")
}

fn uses_slash_comment(lang: &str) -> bool {
    matches!(
        lang,
        "rust"
            | "typescript"
            | "javascript"
            | "go"
            | "c"
            | "cpp"
            | "csharp"
            | "java"
            | "kotlin"
            | "swift"
            | "php"
            | "zig"
            | "scss"
            | "css"
            | "sql"
    )
}

fn uses_slash_block(lang: &str) -> bool {
    matches!(
        lang,
        "rust"
            | "typescript"
            | "javascript"
            | "go"
            | "c"
            | "cpp"
            | "csharp"
            | "java"
            | "kotlin"
            | "swift"
            | "php"
            | "zig"
            | "scss"
            | "css"
            | "sql"
    )
}

fn allows_single_quote(lang: &str) -> bool {
    !matches!(
        lang,
        "rust" | "json" | "toml" | "ini" | "markdown" | "plaintext" | "diff"
    )
}

fn allows_backtick(lang: &str) -> bool {
    matches!(
        lang,
        "javascript"
            | "typescript"
            | "go"
            | "shell"
            | "markdown"
            | "ruby"
            | "sql"
            | "php"
            | "powershell"
    )
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// Length of a Rust char literal (`'a'`, `'\n'`, `'\u{1F600}'`) at `chars[start] == '\''`.
/// `None` for a lifetime (`'a`) or an apostrophe: the quote stays punctuation.
fn rust_char_literal_len(chars: &[char], start: usize) -> Option<usize> {
    let next = *chars.get(start + 1)?;
    if next == '\\' {
        let mut j = start + 2;
        if j >= chars.len() {
            return None;
        }
        // An escape is either `\x`/`\n`/`\0` (one closing quote) or `\u{...}`.
        if chars[j] == 'u' && chars.get(j + 1) == Some(&'{') {
            j += 2;
            while j < chars.len() && chars[j] != '}' {
                j += 1;
            }
            j += 1;
        } else {
            j += 1;
        }
        if chars.get(j) == Some(&'\'') {
            return Some(j + 1 - start);
        }
        return None;
    }
    if next == '\'' || next == '\n' {
        return None;
    }
    if chars.get(start + 2) == Some(&'\'') {
        return Some(3);
    }
    None
}

#[rustfmt::skip]
fn keywords_for(lang: &str) -> &'static [&'static str] {
    match lang {
        "rust" => &[
            // i18n-ignore
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
            "enum", // i18n-ignore
            "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
            "mod", // i18n-ignore
            "move", "mut", "pub", "ref", "return", "self", "Self", "static", // i18n-ignore
            "struct", // i18n-ignore
            "super",  // i18n-ignore
            "trait", "true", "type", "unsafe", "use", "where", "while", "Some", "None", // i18n-ignore
            "Ok",   // i18n-ignore
            "Err",  // i18n-ignore
        ],
        "typescript" | "javascript" => &[
            // i18n-ignore
            "abstract",
            "any",
            "as",
            "async",
            "await",
            "boolean",
            "break",
            "case",
            "catch",
            "class",
            "const",
            "continue",
            "declare",
            "default",
            "delete",
            "do",
            "else",
            "enum",
            "export",
            "extends",
            "false",
            "finally",
            "for",
            "from",
            "function",
            "if",
            "implements",
            "import",
            "in",
            "instanceof",
            "interface",
            "keyof",
            "let",
            "namespace",
            "never",
            "new",
            "null",
            "number",
            "of",
            "private",
            "protected",
            "public",
            "readonly",
            "return",
            "static",
            "string",
            "super",
            "switch",
            "this",
            "throw",
            "true",
            "try",
            "type",
            "typeof",
            "undefined",
            "unknown",
            "var",   // i18n-ignore
            "void",  // i18n-ignore
            "while", // i18n-ignore
            "yield", // i18n-ignore
        ],
        "python" => &[
            // i18n-ignore
            "False", "None", "True", "and", "as", "assert", "async", "await", "break", // i18n-ignore
            "class", // i18n-ignore
            "continue", "def", "del", "elif", "else", "except", "finally", "for", "from",
            "global", // i18n-ignore
            "if", "import", "in", "is", "lambda", "match", "case", "nonlocal", "not", "or",
            "pass", // i18n-ignore
            "raise", "return", "self", "try", "while", "with", "yield", // i18n-ignore
        ],
        "go" => &[
            // i18n-ignore
            "break", // i18n-ignore
            "case",  // i18n-ignore
            "chan",  // i18n-ignore
            "const",
            "continue",
            "default",
            "defer",
            "else",
            "fallthrough",
            "false",
            "for",
            "func",
            "go",
            "goto",
            "if",
            "import",
            "interface",
            "map",
            "nil",
            "package",
            "range",
            "return",
            "select",
            "struct",
            "switch",
            "true",
            "type",
            "var",
        ],
        "json" => &["true", "false", "null"],
        "toml" | "yaml" | "ini" => &["true", "false", "null"],
        "sql" => &[
            "SELECT",     // i18n-ignore
            "FROM",       // i18n-ignore
            "WHERE",      // i18n-ignore
            "INSERT",     // i18n-ignore
            "INTO",       // i18n-ignore
            "VALUES",     // i18n-ignore
            "UPDATE",     // i18n-ignore
            "SET",        // i18n-ignore
            "DELETE",     // i18n-ignore
            "CREATE",     // i18n-ignore
            "TABLE",      // i18n-ignore
            "ALTER",      // i18n-ignore
            "DROP",       // i18n-ignore
            "INDEX",      // i18n-ignore
            "JOIN",       // i18n-ignore
            "LEFT",       // i18n-ignore
            "RIGHT",      // i18n-ignore
            "INNER",      // i18n-ignore
            "OUTER",      // i18n-ignore
            "ON",         // i18n-ignore
            "AS",         // i18n-ignore
            "AND",        // i18n-ignore
            "OR",         // i18n-ignore
            "NOT",        // i18n-ignore
            "NULL",       // i18n-ignore
            "IS",         // i18n-ignore
            "IN",         // i18n-ignore
            "ORDER",      // i18n-ignore
            "BY",         // i18n-ignore
            "GROUP",      // i18n-ignore
            "HAVING",     // i18n-ignore
            "LIMIT",      // i18n-ignore
            "OFFSET",     // i18n-ignore
            "DISTINCT",   // i18n-ignore
            "PRIMARY",    // i18n-ignore
            "KEY",        // i18n-ignore
            "FOREIGN",    // i18n-ignore
            "REFERENCES", // i18n-ignore
            "select",     // i18n-ignore
            "from",       // i18n-ignore
            "where",
            "insert",
            "into",
            "values",
            "update",
            "set",
            "delete",
            "create",
            "table",
            "alter",
            "drop",
            "join",
            "left",
            "right",
            "inner",
            "on",
            "as",
            "and",
            "or",
            "not",
            "null",
            "is",
            "in",
            "order",
            "by",
            "group",
            "having",
            "limit",
        ],
        "lua" => &[
            "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto",
            "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until",
            "while",
        ],
        "shell" => &[
            "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if",
            "in", "local", "return", "then", "until", "while",
        ],
        "ruby" => &[
            "alias", "and", "begin", "break", "case", "class", "def", "defined?", "do", "else",
            "elsif", "end", "ensure", "false", "for", "if", "in", "module", "next", "nil", "not",
            "or", "redo", "rescue", "retry", "return", "self", "super", "then", "true", "undef",
            "unless", "until", "when", "while", "yield",
        ],
        "c" | "cpp" => &[
            "auto",
            "bool",
            "break",
            "case",
            "char",
            "class",
            "const",
            "constexpr",
            "continue",
            "default",
            "do",
            "double",
            "else",
            "enum",
            "extern",
            "false",
            "float",
            "for",
            "friend",
            "if",
            "inline",
            "int",
            "long",
            "namespace",
            "new",
            "noexcept",
            "nullptr",
            "operator",
            "private",
            "protected",
            "public",
            "return",
            "short",
            "signed",
            "sizeof",
            "static",
            "struct",
            "switch",
            "template",
            "this",
            "throw",
            "true",
            "try",
            "typedef",
            "typename",
            "union",
            "unsigned",
            "using",
            "virtual",
            "void",
            "volatile",
            "while",
        ],
        "csharp" => &[
            "abstract",
            "as",
            "async",
            "await",
            "base",
            "bool",
            "break",
            "byte",
            "case",
            "catch",
            "char",
            "class",
            "const",
            "continue",
            "decimal",
            "default",
            "delegate",
            "do",
            "double",
            "else",
            "enum",
            "event",
            "explicit",
            "extern",
            "false",
            "finally",
            "fixed",
            "float",
            "for",
            "foreach",
            "if",
            "implicit",
            "in",
            "int",
            "interface",
            "internal",
            "is",
            "lock",
            "long",
            "namespace",
            "new",
            "null",
            "object",
            "operator",
            "out",
            "override",
            "params",
            "private",
            "protected",
            "public",
            "readonly",
            "ref",
            "return",
            "sealed",
            "short",
            "sizeof",
            "static",
            "string",
            "struct",
            "switch",
            "this",
            "throw",
            "true",
            "try",
            "typeof",
            "uint",
            "ulong",
            "using",
            "var",
            "virtual",
            "void",
            "while",
        ],
        "java" | "kotlin" => &[
            "abstract",
            "boolean",
            "break",
            "byte",
            "case",
            "catch",
            "char",
            "class",
            "const",
            "continue",
            "data",
            "default",
            "do",
            "double",
            "else",
            "enum",
            "extends",
            "false",
            "final",
            "finally",
            "float",
            "for",
            "fun",
            "if",
            "implements",
            "import",
            "in",
            "instanceof",
            "int",
            "interface",
            "internal",
            "is",
            "long",
            "new",
            "null",
            "object",
            "open",
            "override",
            "package",
            "private",
            "protected",
            "public",
            "return",
            "sealed",
            "short",
            "static",
            "string",
            "super",
            "suspend",
            "switch",
            "this",
            "throw",
            "true",
            "try",
            "val",
            "var",
            "void",
            "when",
            "while",
        ],
        "swift" => &[
            "as",
            "break",
            "case",
            "catch",
            "class",
            "continue",
            "default",
            "defer",
            "deinit",
            "do",
            "else",
            "enum",
            "extension",
            "fallthrough",
            "false",
            "for",
            "func",
            "guard",
            "if",
            "import",
            "in",
            "init",
            "inout",
            "internal",
            "is",
            "let",
            "nil",
            "open",
            "operator",
            "private",
            "protocol",
            "public",
            "repeat",
            "return",
            "self",
            "static",
            "struct",
            "subscript",
            "super",
            "switch",
            "throw",
            "throws",
            "true",
            "try",
            "typealias",
            "var",
            "where",
            "while",
        ],
        "php" => &[
            "abstract",
            "and",
            "array",
            "as",
            "break",
            "callable",
            "case",
            "catch",
            "class",
            "const",
            "continue",
            "declare",
            "default",
            "do",
            "echo",
            "else",
            "elseif",
            "empty",
            "enddeclare",
            "endfor",
            "endforeach",
            "endif",
            "endswitch",
            "endwhile",
            "extends",
            "false",
            "final",
            "finally",
            "fn",
            "for",
            "foreach",
            "function",
            "global",
            "if",
            "implements",
            "include",
            "instanceof",
            "interface",
            "isset",
            "list",
            "match",
            "namespace",
            "new",
            "null",
            "or",
            "print",
            "private",
            "protected",
            "public",
            "require",
            "return",
            "static",
            "switch",
            "this",
            "throw",
            "trait",
            "true",
            "try",
            "unset",
            "use",
            "var",
            "while",
            "xor",
        ],
        "haskell" => &[
            "case", "class", "data", "default", "deriving", "do", "else", "forall", "if", "import",
            "in", "infix", "instance", "let", "module", "newtype", "of", "then", "type", "where",
        ],
        "zig" => &[
            "align",
            "allowzero",
            "and",
            "anyframe",
            "anytype",
            "asm",
            "async",
            "await",
            "break",
            "callconv",
            "catch",
            "comptime",
            "const",
            "continue",
            "defer",
            "else",
            "enum",
            "errdefer",
            "error",
            "export",
            "extern",
            "false",
            "fn",
            "for",
            "if",
            "inline",
            "noalias",
            "noinline",
            "null",
            "opaque",
            "or",
            "orelse",
            "packed",
            "pub",
            "return",
            "struct",
            "suspend",
            "switch",
            "test",
            "threadlocal",
            "true",
            "try",
            "union",
            "unreachable",
            "usingnamespace",
            "var",
            "volatile", // i18n-ignore
            "while",    // i18n-ignore
        ],
        "dockerfile" => &[
            // i18n-ignore
            "FROM",        // i18n-ignore
            "RUN",         // i18n-ignore
            "CMD",         // i18n-ignore
            "LABEL",       // i18n-ignore
            "EXPOSE",      // i18n-ignore
            "ENV",         // i18n-ignore
            "ADD",         // i18n-ignore
            "COPY",        // i18n-ignore
            "ENTRYPOINT",  // i18n-ignore
            "VOLUME",      // i18n-ignore
            "USER",        // i18n-ignore
            "WORKDIR",     // i18n-ignore
            "ARG",         // i18n-ignore
            "ONBUILD",     // i18n-ignore
            "STOPSIGNAL",  // i18n-ignore
            "HEALTHCHECK", // i18n-ignore
            "SHELL",       // i18n-ignore
        ],
        "makefile" => &[
            // i18n-ignore
            "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "define",
            "endef", // i18n-ignore
            "export", "unexport", "override", // i18n-ignore
        ],
        "markdown" | "plaintext" | "html" | "xml" => &[],
        _ => &[],
    }
}

fn is_keyword_for(lang: &str, word: &str) -> bool {
    keywords_for(lang).contains(&word)
}

fn push_str(out: &mut Vec<(String, Color)>, text: &[char], color: Color) {
    if !text.is_empty() {
        out.push((text.iter().collect(), color));
    }
}

/// Languages whose identifiers get the Dark+ variable / constant / type colours.
fn colors_identifiers(lang: &str) -> bool {
    matches!(
        lang,
        "typescript"
            | "javascript"
            | "rust"
            | "python"
            | "go"
            | "java"
            | "kotlin"
            | "swift"
            | "csharp"
            | "c"
            | "cpp"
    )
}

/// `keyword.control` of the Dark+ theme: flow, import and exception keywords.
fn is_control_keyword(lang: &str, word: &str) -> bool {
    colors_identifiers(lang)
        && matches!(
            word,
            "return"
                | "if"
                | "else"
                | "for"
                | "while"
                | "do"
                | "switch"
                | "case"
                | "default"
                | "break"
                | "continue"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "import"
                | "export"
                | "from"
                | "await"
                | "yield"
                | "match"
                | "loop"
                | "raise"
                | "except"
                | "with"
                | "defer"
                | "go"
                | "select"
        )
}

/// Colour of an identifier that is neither a keyword nor a call.
fn identifier_color(lang: &str, word: &str) -> Color {
    if !colors_identifiers(lang) {
        return code_text();
    }
    let has_lower = word.chars().any(|c| c.is_lowercase());
    let has_upper = word.chars().any(|c| c.is_uppercase());
    if has_upper && !has_lower && word.chars().filter(|c| c.is_alphabetic()).count() > 1 {
        code_constant()
    } else if word.chars().next().is_some_and(char::is_uppercase) && has_lower {
        code_type()
    } else {
        code_variable()
    }
}

/// Syntax-highlight one line of `lang`. Every character of `line` is emitted exactly once in
/// order; `diff` lines are tinted whole by marker.
pub(in crate::view) fn highlight_code_line(line: &str, lang: &str) -> Vec<(String, Color)> {
    let lang_owned = syntax_lang(lang);
    let lang = lang_owned.as_str();
    if lang == "diff" {
        let trimmed = line.trim_start();
        let color = if trimmed.starts_with("+++") || trimmed.starts_with("---") {
            code_cmt()
        } else if trimmed.starts_with('+') {
            green()
        } else if trimmed.starts_with('-') {
            red()
        } else if trimmed.starts_with("@@")
            || trimmed.starts_with("diff ")
            || trimmed.starts_with("index ")
        // i18n-ignore
        {
            accent()
        } else if trimmed.starts_with('\\') {
            yellow()
        } else {
            code_text()
        };
        return vec![(line.to_owned(), color)];
    }
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    if len == 0 {
        return Vec::new();
    }
    if lang == "plaintext" {
        return vec![(line.to_owned(), code_text())];
    }
    let mut out: Vec<(String, Color)> = Vec::new();
    let mut i = 0usize;
    while i < len {
        let ch = chars[i];
        // ---- comments ----
        if uses_slash_comment(lang) && ch == '/' && chars.get(i + 1) == Some(&'/') {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        if uses_slash_block(lang) && ch == '/' && chars.get(i + 1) == Some(&'*') {
            let start = i;
            i += 2;
            while i < len {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    break;
                }
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_cmt());
            continue;
        }
        if (lang == "html" || lang == "xml" || lang == "markdown")
            && ch == '<'
            && chars.get(i + 1) == Some(&'!')
            && chars.get(i + 2) == Some(&'-')
            && chars.get(i + 3) == Some(&'-')
        {
            let start = i;
            i += 4;
            while i < len {
                if chars[i] == '-'
                    && chars.get(i + 1) == Some(&'-')
                    && chars.get(i + 2) == Some(&'>')
                {
                    i += 3;
                    break;
                }
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_cmt());
            continue;
        }
        if uses_dash_comment(lang) && ch == '-' && chars.get(i + 1) == Some(&'-') {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        if (uses_hash_comment(lang) || lang == "lisp" || lang == "clojure")
            && ch == '#'
            && lang != "ini"
        {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        if (lang == "ini" || lang == "lisp" || lang == "clojure") && ch == ';' {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        // ---- markdown headings ----
        if lang == "markdown" && i == 0 && ch == '#' {
            let mut j = 0;
            while j < len && chars[j] == '#' {
                j += 1;
            }
            push_str(&mut out, &chars[..j], code_kw());
            i = j;
            continue;
        }
        // ---- HTML/XML tags ----
        if (lang == "html" || lang == "xml") && ch == '<' {
            let start = i;
            let mut j = i + 1;
            if chars.get(j) == Some(&'/') {
                j += 1;
            }
            while j < len && (chars[j].is_alphanumeric() || matches!(chars[j], '-' | ':' | '_')) {
                j += 1;
            }
            if j > start + 1 || chars.get(start + 1) == Some(&'/') {
                push_str(&mut out, &chars[start..j], code_kw());
                i = j;
                continue;
            }
        }
        // ---- Rust char literal vs lifetime ----
        if lang == "rust" && ch == '\'' {
            if let Some(width) = rust_char_literal_len(&chars, i) {
                push_str(&mut out, &chars[i..i + width], code_str());
                i += width;
            } else {
                push_str(&mut out, &chars[i..i + 1], code_text());
                i += 1;
            }
            continue;
        }
        // ---- strings ----
        let is_quote = ch == '"'
            || (ch == '\'' && allows_single_quote(lang))
            || (ch == '`' && allows_backtick(lang));
        if is_quote {
            // Python triple-quoted strings run to the closing triple or the end of the line.
            let triple = matches!(lang, "python")
                && matches!(ch, '"' | '\'')
                && chars.get(i + 1) == Some(&ch)
                && chars.get(i + 2) == Some(&ch);
            let start = i;
            if triple {
                i += 3;
                while i < len {
                    if chars[i] == ch
                        && chars.get(i + 1) == Some(&ch)
                        && chars.get(i + 2) == Some(&ch)
                    {
                        i += 3;
                        break;
                    }
                    i += 1;
                }
            } else {
                let escapes = !(lang == "shell" && ch == '\'') && !(lang == "go" && ch == '`');
                i += 1;
                while i < len {
                    if escapes && chars[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if chars[i] == ch {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            push_str(&mut out, &chars[start..i.min(len)], code_str());
            continue;
        }
        if lang == "markdown" && ch == '`' {
            let start = i;
            i += 1;
            while i < len && chars[i] != '`' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_str());
            continue;
        }
        // ---- numbers ----
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric()
                    || matches!(chars[i], '.' | '_')
                    || (matches!(chars[i], '+' | '-') && matches!(chars[i - 1], 'e' | 'E')))
            {
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_num());
            continue;
        }
        // ---- identifiers ----
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            i += 1;
            while i < len && is_word_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut next = i;
            while next < len && chars[next].is_whitespace() {
                next += 1;
            }
            let color = if is_keyword_for(lang, &word) {
                if is_control_keyword(lang, &word) {
                    code_control()
                } else {
                    code_kw()
                }
            } else if chars.get(next) == Some(&'(')
                || (lang == "rust" && chars.get(next) == Some(&'!'))
            {
                code_fn()
            } else {
                identifier_color(lang, &word)
            };
            out.push((word, color));
            continue;
        }
        // ---- other punctuation runs ----
        let start = i;
        i += 1;
        while i < len {
            let c = chars[i];
            if c == '"'
                || c == '\''
                || c == '`'
                || c == '#'
                || c == ';'
                || c == '/'
                || c == '-'
                || c.is_alphanumeric()
                || c == '_'
            {
                break;
            }
            i += 1;
        }
        push_str(&mut out, &chars[start..i], code_text());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(segments: &[(String, Color)]) -> String {
        segments.iter().map(|(text, _)| text.as_str()).collect()
    }

    fn has_color(segments: &[(String, Color)], text_part: &str, color: Color) -> bool {
        segments
            .iter()
            .any(|(text, c)| text.contains(text_part) && *c == color)
    }

    #[test]
    fn twenty_languages_keep_every_character_and_tint_comments_keywords_strings_numbers() {
        let cases: &[(&str, &str)] = &[
            ("rust", "fn f<'a>(x: &'a str) -> u32 { 42 } // note"),
            ("typescript", "const x: string = \"hi\"; // note"),
            ("javascript", "let n = 12; /* block */ return n;"),
            ("python", "def f(x):\n"),
            ("go", "package main // note"),
            ("json", "{\"a\": true, \"n\": 1}"),
            ("toml", "key = \"v\" # note"),
            ("yaml", "flag: true # note"),
            ("sql", "SELECT * FROM t -- note"),
            ("lua", "local x = 1 -- note"),
            ("shell", "echo \"$x\" # note"),
            ("ruby", "def f; \"s\"; end"),
            ("c", "int main() { return 0; } // note"),
            ("cpp", "auto x = 1; /* note */"),
            ("java", "public class A { int x = 1; } // note"),
            ("kotlin", "fun main() { val x = 1 }"),
            ("swift", "let x = \"s\" // note"),
            ("csharp", "var x = 1; // note"),
            ("php", "$x = 1; // note"),
            ("haskell", "main = putStrLn \"hi\" -- note"),
            ("html", "<!-- note --><div class=\"x\">1</div>"),
            ("ini", "[sec]; note"),
        ];
        for (lang, line) in cases {
            let segments = highlight_code_line(line, lang);
            assert_eq!(
                joined(&segments),
                *line,
                "{lang} round-trips every character"
            );
            assert!(
                segments.iter().all(|(text, _)| !text.is_empty()),
                "{lang} emits no empty segment"
            );
        }
        let comment = code_cmt();
        let kw = code_kw();
        for (lang, line, part) in [
            ("rust", "fn f() {} // note", "// note"),
            ("typescript", "const x = 1; // note", "// note"),
            ("python", "def f(): pass # note", "# note"),
            ("go", "package main // note", "// note"),
            ("sql", "SELECT * FROM t -- note", "-- note"),
            ("lua", "local x = 1 -- note", "-- note"),
            ("shell", "echo \"$x\" # note", "# note"),
            ("haskell", "main = putStrLn \"hi\" -- note", "-- note"),
            ("html", "<!-- note --><div>1</div>", "<!-- note -->"),
            ("ini", "[sec]; note", "; note"),
        ] {
            let segments = highlight_code_line(line, lang);
            assert!(has_color(&segments, part, comment), "{lang}: {segments:?}");
        }
        for (lang, line, part) in [
            ("rust", "fn f() {}", "fn"),
            ("typescript", "const x = 1;", "const"),
            ("python", "def f(): pass", "pass"),
            ("go", "package main", "package"),
            ("json", "{\"a\": true}", "true"),
            ("sql", "SELECT * FROM t", "SELECT"),
            ("lua", "local x = 1", "local"),
            ("ruby", "def f; end", "def"),
            ("c", "int main() {}", "int"),
            ("kotlin", "fun main() {}", "fun"),
            ("csharp", "var x = 1;", "var"),
            ("php", "$x = null;", "null"),
        ] {
            let segments = highlight_code_line(line, lang);
            assert!(has_color(&segments, part, kw), "{lang}: {segments:?}");
        }
        let str_color = code_str();
        let num_color = code_num();
        assert!(has_color(
            &highlight_code_line("let s = \"x\";", "rust"),
            "\"x\"",
            str_color
        ));
        assert!(has_color(
            &highlight_code_line("let n = 42;", "rust"),
            "42",
            num_color
        ));
    }

    #[test]
    fn rust_lifetimes_are_not_swallowed_as_strings() {
        let line = "fn f<'a>(x: &'a str) -> &'a str";
        let segments = highlight_code_line(line, "rust");
        assert_eq!(joined(&segments), line);
        assert!(
            !has_color(&segments, "'a>(x", code_str()),
            "lifetime must not start a string: {segments:?}"
        );
        assert!(
            has_color(&segments, "fn", code_kw()),
            "keywords after lifetimes still highlight: {segments:?}"
        );
        let char_line = "let c = 'x';";
        let chars = highlight_code_line(char_line, "rust");
        assert!(has_color(&chars, "'x'", code_str()), "{chars:?}");
    }

    #[test]
    fn markdown_headings_and_inline_code_colour() {
        let heading = highlight_code_line("# Title", "markdown");
        assert_eq!(joined(&heading), "# Title");
        assert!(has_color(&heading, "#", code_kw()));
        let code = highlight_code_line("use `foo` now", "markdown");
        assert!(has_color(&code, "`foo`", code_str()));
        let plain = highlight_code_line("x = 'unterminated", "plaintext");
        assert_eq!(joined(&plain), "x = 'unterminated");
    }
}
