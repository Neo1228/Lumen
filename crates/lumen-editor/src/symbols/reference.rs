//! The whole-file outline scan and trail lookups as they were before [`super::SymbolScanner`],
//! kept verbatim as the oracle for the equivalence test.

use super::{Family, OutlineSymbol, SymbolKind, family, leading_trimmed, scan_line};

/// Scan `lines` for outline symbols of `lang` (extension or language name).
pub(super) fn scan_symbols(lang: &str, lines: &[String]) -> Vec<OutlineSymbol> {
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
        if let Some((name, kind)) = scan_line(line, fam) {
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
                column: super::name_column(line, col, trimmed, &name),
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
pub(super) fn breadcrumbs(symbols: &[OutlineSymbol], line: usize) -> Vec<String> {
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
pub(super) fn enclosing_symbol(symbols: &[OutlineSymbol], line: usize) -> Option<&OutlineSymbol> {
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
