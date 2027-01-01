//! Per-language tables: labels, comment and quote rules, keywords and identifier colors.

use super::*;
use crate::view::theme::{code_constant, code_text, code_type, code_variable};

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

/// Normalize a fence tag or file extension to the language name the highlighter knows.
pub(super) fn syntax_lang(lang: &str) -> String {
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

pub(super) fn uses_hash_comment(lang: &str) -> bool {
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

pub(super) fn uses_dash_comment(lang: &str) -> bool {
    matches!(lang, "sql" | "lua" | "haskell")
}

pub(super) fn uses_slash_comment(lang: &str) -> bool {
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

pub(super) fn uses_slash_block(lang: &str) -> bool {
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

pub(super) fn allows_single_quote(lang: &str) -> bool {
    !matches!(
        lang,
        "rust" | "json" | "toml" | "ini" | "markdown" | "plaintext" | "diff"
    )
}

pub(super) fn allows_backtick(lang: &str) -> bool {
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

#[rustfmt::skip]
pub(super) fn keywords_for(lang: &str) -> &'static [&'static str] {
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

pub(super) fn is_keyword_for(lang: &str, word: &str) -> bool {
    keywords_for(lang).contains(&word)
}

/// Languages whose identifiers get the Dark+ variable / constant / type colours.
pub(super) fn colors_identifiers(lang: &str) -> bool {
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
pub(super) fn is_control_keyword(lang: &str, word: &str) -> bool {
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
pub(super) fn identifier_color(lang: &str, word: &str) -> Color {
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
