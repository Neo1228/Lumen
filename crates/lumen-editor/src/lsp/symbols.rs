//! Document and workspace symbols reduced to rows of an outline or a search list.

use std::path::PathBuf;

use serde_json::Value;

use super::results::position;

use crate::editor_tools::uri_to_path;

/// Most symbols one answer keeps.
const MAX_SYMBOLS: usize = 1000;

/// One entry of an outline or a symbol search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub detail: String,
    /// LSP `SymbolKind` number.
    pub kind: u8,
    /// The enclosing symbol's name (the module, type or `containerName`).
    pub container: String,
    /// Nesting level in a hierarchical outline (0 for flat lists).
    pub depth: usize,
    /// The file (`None`: the document the request was about).
    pub path: Option<PathBuf>,
    pub line: u32,
    pub character: u32,
}

/// Name of an LSP `SymbolKind` as the list shows it.
pub fn symbol_kind_name(kind: u8) -> &'static str {
    match kind {
        1 => "file",
        2 => "mod",
        3 => "namespace",
        4 => "package",
        5 => "class",
        6 => "method",
        7 => "property",
        8 => "field",
        9 => "constructor",
        10 => "enum",
        11 => "interface",
        12 => "fn",
        13 => "var",
        14 => "const",
        15 => "string",
        16 => "number",
        17 => "bool",
        18 => "array",
        19 => "object",
        20 => "key",
        21 => "null",
        22 => "variant",
        23 => "struct",
        24 => "event",
        25 => "operator",
        26 => "type param",
        _ => "symbol",
    }
}

fn kind_of(value: &Value) -> u8 {
    value
        .get("kind")
        .and_then(Value::as_u64)
        .and_then(|k| u8::try_from(k).ok())
        .unwrap_or(0)
}

fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn flatten(items: &[Value], depth: usize, parent: &str, out: &mut Vec<Symbol>) {
    for item in items {
        if out.len() >= MAX_SYMBOLS {
            return;
        }
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        if let Some(location) = item.get("location") {
            // SymbolInformation: flat, the location says where.
            let range = location.get("range");
            let (line, character) = position(range.and_then(|r| r.get("start"))).unwrap_or((0, 0));
            out.push(Symbol {
                name: name.to_owned(),
                detail: text_of(item, "detail"),
                kind: kind_of(item),
                container: text_of(item, "containerName"),
                depth,
                path: location
                    .get("uri")
                    .and_then(Value::as_str)
                    .and_then(uri_to_path),
                line,
                character,
            });
            continue;
        }
        let at = position(
            item.get("selectionRange")
                .or_else(|| item.get("range"))
                .and_then(|r| r.get("start")),
        );
        let Some((line, character)) = at else {
            continue;
        };
        out.push(Symbol {
            name: name.to_owned(),
            detail: text_of(item, "detail"),
            kind: kind_of(item),
            container: parent.to_owned(),
            depth,
            path: None,
            line,
            character,
        });
        if let Some(children) = item.get("children").and_then(Value::as_array) {
            flatten(children, depth + 1, name, out);
        }
    }
}

/// `DocumentSymbol[]` (a tree, flattened in document order) or `SymbolInformation[]`.
pub fn parse_document_symbols(result: &Value) -> Vec<Symbol> {
    let mut out = Vec::new();
    if let Some(items) = result.as_array() {
        flatten(items, 0, "", &mut out);
    }
    out
}

/// `SymbolInformation[]` or `WorkspaceSymbol[]` (a location without a range is line 0).
pub fn parse_workspace_symbols(result: &Value) -> Vec<Symbol> {
    parse_document_symbols(result)
        .into_iter()
        .filter(|symbol| symbol.path.is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_symbol_tree_flattens_in_document_order_with_depth_and_container() {
        let tree = json!([
            {"name": "Outer", "kind": 23, "detail": "struct",
             "range": {"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 1}},
             "selectionRange": {"start": {"line": 0, "character": 7}, "end": {"line": 0, "character": 12}},
             "children": [
                {"name": "field", "kind": 8,
                 "range": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 12}},
                 "selectionRange": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 9}}}
             ]},
            {"name": "broken"},
            {"name": "after", "kind": 12,
             "range": {"start": {"line": 11, "character": 0}, "end": {"line": 12, "character": 1}}}
        ]);
        let symbols = parse_document_symbols(&tree);
        assert_eq!(
            symbols
                .iter()
                .map(|s| (
                    s.name.as_str(),
                    s.depth,
                    s.container.as_str(),
                    s.line,
                    s.character
                ))
                .collect::<Vec<_>>(),
            vec![
                ("Outer", 0, "", 0, 7),
                ("field", 1, "Outer", 1, 4),
                ("after", 0, "", 11, 0)
            ]
        );
        assert_eq!(symbol_kind_name(symbols[0].kind), "struct");
        assert_eq!(symbol_kind_name(0), "symbol");
    }

    #[test]
    fn flat_symbol_information_and_workspace_symbols_carry_their_file() {
        let flat = json!([
            {"name": "run", "kind": 12, "containerName": "app",
             "location": {"uri": "file:///w/a%20b.rs", "range": {"start": {"line": 4, "character": 3}, "end": {"line": 4, "character": 6}}}},
            {"name": "noloc", "kind": 12, "location": {"uri": "file:///w/c.rs"}}
        ]);
        let symbols = parse_workspace_symbols(&flat);
        assert_eq!(symbols.len(), 2);
        assert_eq!(
            (
                symbols[0].path.as_deref().and_then(|p| p.to_str()),
                symbols[0].line,
                symbols[0].container.as_str()
            ),
            (Some("/w/a b.rs"), 4, "app")
        );
        assert_eq!((symbols[1].line, symbols[1].character), (0, 0));
        assert!(parse_workspace_symbols(&json!([{"name": "x", "range": {}}])).is_empty());
        assert!(parse_document_symbols(&Value::Null).is_empty());
    }
}
