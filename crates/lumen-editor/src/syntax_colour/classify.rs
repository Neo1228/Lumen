//! What each node of each linked grammar is coloured as.

use super::Token;
use crate::structural::Grammar;
use tree_sitter::{Language, Node, Tree, TreeCursor};

pub(super) fn language(grammar: Grammar) -> Language {
    match grammar {
        Grammar::Rust => tree_sitter_rust::LANGUAGE.into(),
        Grammar::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Grammar::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        Grammar::Python => tree_sitter_python::LANGUAGE.into(),
        Grammar::Go => tree_sitter_go::LANGUAGE.into(),
    }
}

/// A token for every byte of `text[from..]`, and how many nodes were walked to find them.
/// Children paint over their parents, so a string's interpolation is code again.
pub(super) fn paint(tree: &Tree, text: &str, from: usize) -> (Vec<Token>, u64) {
    let mut out = vec![Token::Plain; text.len() - from];
    let mut walked = 0u64;
    let mut cursor = tree.walk();
    // The token each open ancestor passes down.
    let mut inherited: Vec<Token> = Vec::new();
    loop {
        let node = cursor.node();
        walked += 1;
        let above = inherited.last().copied().unwrap_or_default();
        let own = token_of(node, &cursor, above);
        if node.end_byte() > from && own != above {
            let start = node.start_byte().max(from) - from;
            let end = node.end_byte().min(text.len()).max(from) - from;
            out[start..end].fill(own);
        }
        if node.end_byte() > from && descend(&mut cursor, from) {
            inherited.push(own);
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return (out, walked);
            }
            inherited.pop();
        }
    }
}

/// Go to the first child that ends after byte `from`, skipping those before it at once.
fn descend(cursor: &mut TreeCursor<'_>, from: usize) -> bool {
    if cursor.node().start_byte() >= from {
        cursor.goto_first_child()
    } else {
        cursor.goto_first_child_for_byte(from).is_some()
    }
}

/// The token of `node`, whose ancestors pass `above` down.
fn token_of(node: Node<'_>, cursor: &TreeCursor<'_>, above: Token) -> Token {
    let kind = node.kind();
    if !node.is_named() {
        // Words spelled out in the grammar are its keywords. Quotes and other marks take
        // the colour around them.
        return if kind.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_') && !kind.is_empty() {
            Token::Keyword
        } else {
            above
        };
    }
    match kind {
        "comment" | "line_comment" | "block_comment" => Token::Comment,
        "string"
        | "string_literal"
        | "raw_string_literal"
        | "char_literal"
        | "template_string"
        | "interpreted_string_literal"
        | "rune_literal"
        | "regex" => Token::Str,
        // Code inside a string again.
        "interpolation" | "template_substitution" => Token::Plain,
        "integer_literal" | "float_literal" | "integer" | "float" | "number" | "int_literal"
        | "imaginary_literal" => Token::Number,
        "boolean_literal" | "true" | "false" | "none" | "nil" | "null" | "undefined" | "this"
        | "super" | "self" | "crate" | "mutable_specifier" | "iota" => Token::Keyword,
        "primitive_type" | "type_identifier" => Token::Type,
        "identifier"
        | "field_identifier"
        | "property_identifier"
        | "shorthand_property_identifier"
        | "shorthand_property_identifier_pattern"
        | "private_property_identifier"
        | "package_identifier"
        | "shorthand_field_identifier" => identifier(node, cursor),
        _ => above,
    }
}

/// A name: a function where it is declared or called, a markup tag, or an identifier.
fn identifier(node: Node<'_>, cursor: &TreeCursor<'_>) -> Token {
    let Some(mut parent) = node.parent() else {
        return Token::Identifier;
    };
    let field = cursor.field_name();
    if matches!(
        parent.kind(),
        "jsx_opening_element" | "jsx_closing_element" | "jsx_self_closing_element"
    ) && field == Some("name")
    {
        return Token::Tag;
    }
    let mut role = field;
    // `a.b()` and `a::b()`: the last name of the callee is what is called.
    if matches!(
        (parent.kind(), field),
        ("field_expression" | "selector_expression", Some("field"))
            | ("scoped_identifier", Some("name"))
            | ("member_expression", Some("property"))
            | ("attribute", Some("attribute"))
    ) {
        let Some(outer) = parent.parent() else {
            return Token::Identifier;
        };
        role = (outer.child_by_field_name("function") == Some(parent)).then_some("function");
        parent = outer;
    }
    let function = match parent.kind() {
        "call_expression" | "call" | "generic_function" => role == Some("function"),
        "macro_invocation" => role == Some("macro"),
        "function_item"
        | "function_signature_item"
        | "function_declaration"
        | "function_definition"
        | "method_declaration"
        | "method_definition"
        | "method_signature"
        | "function_signature"
        | "macro_definition" => role == Some("name"),
        _ => false,
    };
    if function {
        Token::Function
    } else {
        Token::Identifier
    }
}
