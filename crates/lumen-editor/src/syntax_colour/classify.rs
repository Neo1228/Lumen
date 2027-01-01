//! What each node of each linked grammar is coloured as.

use super::Token;
use crate::structural::Grammar;
use std::time::Instant;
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

/// Where a walk gives up.
pub(super) struct Stop {
    pub steps: u64,
    pub until: Instant,
}

/// One ancestor of the node being walked. `Node::parent` descends from the root, so the walk
/// keeps its own.
struct Ancestor<'t> {
    kind: &'t str,
    /// The field this ancestor fills in its parent.
    field: Option<&'t str>,
    /// The token it passes down.
    token: Token,
}

/// Steps between two looks at the clock.
const CLOCK_EVERY: u64 = 1024;
/// Painted bytes that count as one step.
const BYTES_PER_STEP: usize = 16;

/// A token for every byte of `text[from..]`, and how many steps were taken to find them: nodes
/// entered, climbs back, siblings skipped and bytes painted. Children paint over their parents,
/// so a string's interpolation is code again. `None` when `stop` passed first.
pub(super) fn paint(
    tree: &Tree,
    text: &str,
    from: usize,
    stop: &Stop,
) -> (Option<Vec<Token>>, u64) {
    let mut out = vec![Token::Plain; text.len() - from];
    let mut steps = (out.len() / BYTES_PER_STEP) as u64;
    let mut clock = 0;
    let mut cursor = tree.walk();
    let mut ancestors: Vec<Ancestor<'_>> = Vec::new();
    loop {
        if steps > stop.steps || (steps >= clock && Instant::now() >= stop.until) {
            return (None, steps);
        }
        if steps >= clock {
            clock = steps + CLOCK_EVERY;
        }
        let node = cursor.node();
        steps += 1;
        let field = cursor.field_name();
        let above = ancestors.last().map_or(Token::Plain, |a| a.token);
        let own = token_of(node, field, &ancestors, above);
        if node.end_byte() > from && own != above {
            let start = node.start_byte().max(from) - from;
            let end = node.end_byte().min(text.len()).max(from) - from;
            steps += ((end - start) / BYTES_PER_STEP) as u64;
            out[start..end].fill(own);
        }
        if node.end_byte() > from && descend(&mut cursor, from, &mut steps) {
            ancestors.push(Ancestor {
                kind: node.kind(),
                field,
                token: own,
            });
            continue;
        }
        while !cursor.goto_next_sibling() {
            steps += 1;
            if !cursor.goto_parent() {
                return (Some(out), steps);
            }
            ancestors.pop();
        }
    }
}

/// Go to the first child that ends after byte `from`, skipping those before it at once.
fn descend(cursor: &mut TreeCursor<'_>, from: usize, steps: &mut u64) -> bool {
    if cursor.node().start_byte() >= from {
        cursor.goto_first_child()
    } else if let Some(skipped) = cursor.goto_first_child_for_byte(from) {
        *steps += skipped as u64;
        true
    } else {
        false
    }
}

/// The token of `node`, which fills `field` and whose ancestors pass `above` down.
fn token_of(
    node: Node<'_>,
    field: Option<&str>,
    ancestors: &[Ancestor<'_>],
    above: Token,
) -> Token {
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
        | "shorthand_field_identifier" => identifier(field, ancestors),
        _ => above,
    }
}

/// A name: a function where it is declared or called, a markup tag, or an identifier.
fn identifier(field: Option<&str>, ancestors: &[Ancestor<'_>]) -> Token {
    let mut above = ancestors.iter().rev();
    let Some(mut parent) = above.next() else {
        return Token::Identifier;
    };
    if matches!(
        parent.kind,
        "jsx_opening_element" | "jsx_closing_element" | "jsx_self_closing_element"
    ) && field == Some("name")
    {
        return Token::Tag;
    }
    let mut role = field;
    // `a.b()` and `a::b()`: the last name of the callee is what is called.
    if matches!(
        (parent.kind, field),
        ("field_expression" | "selector_expression", Some("field"))
            | ("scoped_identifier", Some("name"))
            | ("member_expression", Some("property"))
            | ("attribute", Some("attribute"))
    ) {
        role = parent.field;
        let Some(outer) = above.next() else {
            return Token::Identifier;
        };
        parent = outer;
    }
    let function = match parent.kind {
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
