//! Word-level highlighting: the parts of a removed line and its paired added line that differ,
//! as character columns of the tab-expanded text.

use std::collections::HashMap;
use std::ops::Range;

use super::{DiffLine, LineKind};

/// Token pairs compared at most; beyond it the whole differing middle is marked.
const MAX_CELLS: usize = 40_000;

fn tokens(text: &[char]) -> Vec<Range<usize>> {
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        }
    };
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, c) in text.iter().enumerate() {
        match out.last_mut() {
            Some(last) if class(*c) != 0 && class(*c) == class(text[last.start]) => {
                last.end = i + 1
            }
            _ => out.push(i..i + 1),
        }
    }
    out
}

fn push(out: &mut Vec<Range<usize>>, range: Range<usize>) {
    match out.last_mut() {
        Some(last) if last.end >= range.start => last.end = range.end,
        _ => out.push(range),
    }
}

/// Changed columns of the old line and of the new line.
type ChangedPair = (Vec<Range<usize>>, Vec<Range<usize>>);

/// Changed ranges of `old` and `new`; `None` when the lines have too little in common for
/// marks to help.
pub(crate) fn changed_ranges(old: &str, new: &str) -> Option<ChangedPair> {
    let a: Vec<char> = old.replace('\t', "    ").chars().collect();
    let b: Vec<char> = new.replace('\t', "    ").chars().collect();
    let (ta, tb) = (tokens(&a), tokens(&b));
    let same = |i: usize, j: usize| a[ta[i].clone()] == b[tb[j].clone()];
    let mut head = 0;
    while head < ta.len() && head < tb.len() && same(head, head) {
        head += 1;
    }
    let mut tail = 0;
    while tail < ta.len() - head
        && tail < tb.len() - head
        && same(ta.len() - 1 - tail, tb.len() - 1 - tail)
    {
        tail += 1;
    }
    let (n, m) = (ta.len() - head - tail, tb.len() - head - tail);
    let mut kept_a = vec![false; ta.len()];
    let mut kept_b = vec![false; tb.len()];
    for k in 0..head {
        kept_a[k] = true;
        kept_b[k] = true;
    }
    for k in 0..tail {
        kept_a[ta.len() - 1 - k] = true;
        kept_b[tb.len() - 1 - k] = true;
    }
    if n * m <= MAX_CELLS {
        let mut lcs = vec![0u32; (n + 1) * (m + 1)];
        let at = |i: usize, j: usize| i * (m + 1) + j;
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[at(i, j)] = if same(head + i, head + j) {
                    lcs[at(i + 1, j + 1)] + 1
                } else {
                    lcs[at(i + 1, j)].max(lcs[at(i, j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if same(head + i, head + j) {
                kept_a[head + i] = true;
                kept_b[head + j] = true;
                i += 1;
                j += 1;
            } else if lcs[at(i + 1, j)] >= lcs[at(i, j + 1)] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let common: usize = ta
        .iter()
        .zip(&kept_a)
        .filter(|(t, k)| **k && !a[t.start].is_whitespace())
        .map(|(t, _)| t.len())
        .sum();
    let solid = |s: &[char]| s.iter().filter(|c| !c.is_whitespace()).count();
    if common * 4 < solid(&a).max(solid(&b)) {
        return None;
    }
    let changed = |toks: &[Range<usize>], kept: &[bool]| {
        let mut out = Vec::new();
        for (t, k) in toks.iter().zip(kept) {
            if !k {
                push(&mut out, t.clone());
            }
        }
        out
    };
    Some((changed(&ta, &kept_a), changed(&tb, &kept_b)))
}

/// Changed ranges by line index: the n-th removed line of a run pairs with the n-th added line
/// that follows it, as in the split layout.
pub(crate) fn intraline(lines: &[DiffLine]) -> HashMap<usize, Vec<Range<usize>>> {
    let mut out = HashMap::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind != LineKind::Removed {
            i += 1;
            continue;
        }
        let added = (i..lines.len())
            .find(|&k| lines[k].kind != LineKind::Removed)
            .unwrap_or(lines.len());
        let end = (added..lines.len())
            .find(|&k| lines[k].kind != LineKind::Added)
            .unwrap_or(lines.len());
        for (old, new) in (i..added).zip(added..end) {
            if let Some((a, b)) = changed_ranges(&lines[old].text, &lines[new].text) {
                out.insert(old, a);
                out.insert(new, b);
            }
        }
        i = end.max(i + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_only_the_words_that_differ() {
        let (a, b) = changed_ranges("let width = 10;", "let height = 10;").unwrap_or_default();
        assert_eq!((a.len(), b.len()), (1, 1));
        assert_eq!((a[0].clone(), b[0].clone()), (4..9, 4..10));
        assert!(changed_ranges("alpha", "omega();").is_none());
    }
}
