//! How far references lead from one element to the next.
//!
//! A mask can have a mask, a clip path a clip path, a pattern can be filled with a pattern.
//! `usvg` follows each link with a call of its own, so a long chain ends its stack.

use std::collections::HashMap;

use usvg::roxmltree::{Document, Node};

/// Links followed in a row. Drawings by hand and by programs have a few.
const MAX_LINKS: usize = 64;

/// Where an element with an id leads: to one it refers to (one link), or to one inside it.
type Edges = Vec<Vec<(usize, usize)>>;

/// Whether a chain of `url(#...)` references in `document` is longer than [`MAX_LINKS`]. A
/// reference that only a style sheet makes is not seen; the helper's stack is the limit there.
pub(crate) fn too_long(document: &Document<'_>) -> bool {
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    for id in document
        .descendants()
        .filter_map(|node| node.attribute("id"))
    {
        let next = numbers.len();
        numbers.entry(id).or_insert(next);
    }
    let edges = edges(document, &numbers);
    longest(&edges) > MAX_LINKS
}

fn edges(document: &Document<'_>, numbers: &HashMap<&str, usize>) -> Edges {
    let mut edges: Edges = vec![Vec::new(); numbers.len()];
    let number = |node: Node<'_, '_>| node.attribute("id").and_then(|id| numbers.get(id)).copied();
    for node in document.descendants().filter(Node::is_element) {
        // The nearest element with an id that this one is part of.
        let Some(from) = node.ancestors().find_map(number) else {
            continue;
        };
        for target in node.attributes().flat_map(|a| references(a.value())) {
            if let Some(to) = numbers.get(target) {
                edges[from].push((*to, 1));
            }
        }
        if node.attribute("id").is_some()
            && let Some(outer) = node.ancestors().skip(1).find_map(number)
        {
            edges[outer].push((from, 0));
        }
    }
    edges
}

/// The ids in the `url(#id)` parts of an attribute.
fn references(value: &str) -> impl Iterator<Item = &str> {
    value.split("url(").skip(1).filter_map(|rest| {
        let rest = rest
            .trim_start_matches([' ', '"', '\''])
            .strip_prefix('#')?;
        rest.split([')', '"', '\'']).next().map(str::trim_end)
    })
}

/// The most links on one path. A cycle is not followed round: the library cuts those itself.
fn longest(edges: &Edges) -> usize {
    #[derive(Clone, Copy)]
    enum Seen {
        No,
        Open,
        Done(usize),
    }
    let mut seen = vec![Seen::No; edges.len()];
    let mut longest = 0;
    for start in 0..edges.len() {
        // An element, the next of its edges, and the most links found behind it.
        let mut path = vec![(start, 0, 0)];
        if !matches!(seen[start], Seen::No) {
            continue;
        }
        seen[start] = Seen::Open;
        while let Some((at, next, most)) = path.last_mut() {
            let Some((to, links)) = edges[*at].get(*next).copied() else {
                let (at, most) = (*at, *most);
                seen[at] = Seen::Done(most);
                longest = longest.max(most);
                path.pop();
                continue;
            };
            match seen[to] {
                Seen::No => {
                    seen[to] = Seen::Open;
                    path.push((to, 0, 0));
                    continue;
                }
                Seen::Open => {}
                Seen::Done(behind) => *most = (*most).max(behind + links),
            }
            *next += 1;
        }
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(kind: &str, attribute: &str, links: usize) -> String {
        let parts: String = (0..links)
            .map(|at| {
                format!(
                    r##"<{kind} id="a{at}"><g {attribute}="url(#a{})"/></{kind}>"##,
                    at + 1
                )
            })
            .collect();
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{parts}<{kind} id="a{links}"/></svg>"#)
    }

    fn refused(text: &str) -> bool {
        too_long(&Document::parse(text).expect("well formed"))
    }

    #[test]
    fn a_long_chain_of_any_reference_is_refused_and_a_cycle_is_not() {
        for (kind, attribute) in [
            ("mask", "mask"),
            ("clipPath", "clip-path"),
            ("pattern", "fill"),
            ("filter", "filter"),
        ] {
            assert!(!refused(&chain(kind, attribute, MAX_LINKS)), "{kind}");
            assert!(refused(&chain(kind, attribute, MAX_LINKS + 1)), "{kind}");
        }
        let styled = chain("mask", "mask", 80).replace("mask=\"url(#", "style=\"mask: url( #");
        assert!(refused(&styled), "{}", &styled[..120]);
        assert!(!refused(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><mask id="a" mask="url(#b)"/>
               <mask id="b" mask="url(#a)"/></svg>"##
        ));
    }
}
