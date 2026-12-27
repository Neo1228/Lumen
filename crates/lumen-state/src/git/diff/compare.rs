//! Unified diff between two texts, for comparing an editor buffer with the file on disk
//! without involving git or temporary files. Lines are matched with Myers' O(ND) algorithm;
//! beyond a bounded edit distance the changed middle is shown as one replacement.

use std::fmt::Write as _;

/// Edit distance above which the changed middle becomes one replace hunk.
const MAX_EDITS: usize = 1500;

/// The two sides of an editor/disk comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareText {
    /// The file as it is on disk now (old side).
    pub disk: String,
    /// The unsaved editor buffer (new side).
    pub buffer: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Keep,
    Del,
    Add,
}

fn split_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// Index pairs of the lines `a` and `b` keep, and whether the whole text was compared: past
/// [`MAX_EDITS`] only the common start and end are paired.
pub(crate) fn matched_pairs<T: PartialEq>(a: &[T], b: &[T]) -> (Vec<(usize, usize)>, bool) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut pairs: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
    let mut complete = true;
    // A pure insertion or removal needs no search, however large.
    if !ma.is_empty() && !mb.is_empty() {
        match myers(ma, mb) {
            Some(ops) => {
                let (mut i, mut j) = (prefix, prefix);
                for op in ops {
                    match op {
                        Op::Keep => {
                            pairs.push((i, j));
                            i += 1;
                            j += 1;
                        }
                        Op::Del => i += 1,
                        Op::Add => j += 1,
                    }
                }
            }
            None => complete = false,
        }
    }
    pairs.extend((0..suffix).map(|k| (a.len() - suffix + k, b.len() - suffix + k)));
    (pairs, complete)
}

/// Edit script of `a` into `b` (Keep/Del/Add per line) or `None` past [`MAX_EDITS`].
fn myers<T: PartialEq>(a: &[T], b: &[T]) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m).min(MAX_EDITS as isize);
    let offset = max + 1;
    let width = (2 * max + 3) as usize;
    let mut v = vec![0isize; width];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }
    let d_end = found?;
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=d_end).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let prev_k =
            if k == -d || (k != d && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize]) {
                k + 1
            } else {
                k - 1
            };
        let prev_x = v[(prev_k + offset) as usize];
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Op::Keep);
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            ops.push(if x == prev_x { Op::Add } else { Op::Del });
        }
        x = prev_x;
        y = prev_y;
    }
    ops.reverse();
    Some(ops)
}

fn edit_script(a: &[&str], b: &[&str]) -> Vec<Op> {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let middle = myers(ma, mb).unwrap_or_else(|| {
        let mut all = vec![Op::Del; ma.len()];
        all.extend(vec![Op::Add; mb.len()]);
        all
    });
    let mut ops = vec![Op::Keep; prefix];
    ops.extend(middle);
    ops.extend(vec![Op::Keep; suffix]);
    ops
}

/// A unified diff of `old` into `new` for `path` with `context` unchanged lines around changes.
/// Empty when the texts are equal.
#[must_use]
pub(crate) fn unified_diff(path: &str, old: &str, new: &str, context: usize) -> String {
    let (a, b) = (split_lines(old), split_lines(new));
    let ops = edit_script(&a, &b);
    if ops.iter().all(|op| *op == Op::Keep) {
        return String::new();
    }
    // Line numbers (0-based) of each op on both sides.
    let mut pos = Vec::with_capacity(ops.len());
    let (mut i, mut j) = (0usize, 0usize);
    for op in &ops {
        pos.push((i, j));
        match op {
            Op::Keep => {
                i += 1;
                j += 1;
            }
            Op::Del => i += 1,
            Op::Add => j += 1,
        }
    }
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| **op != Op::Keep)
        .map(|(index, _)| index)
        .collect();
    // Merge changes closer than twice the context into one hunk.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for index in changed {
        let from = index.saturating_sub(context);
        let to = (index + context + 1).min(ops.len());
        match ranges.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => ranges.push((from, to)),
        }
    }
    let mut out = String::new();
    let _ = writeln!(out, "diff --git a/{path} b/{path}");
    let _ = writeln!(out, "--- a/{path}");
    let _ = writeln!(out, "+++ b/{path}");
    for (from, to) in ranges {
        let slice = &ops[from..to];
        let old_len = slice.iter().filter(|op| **op != Op::Add).count();
        let new_len = slice.iter().filter(|op| **op != Op::Del).count();
        let (oi, nj) = pos[from];
        let old_start = if old_len == 0 { oi } else { oi + 1 };
        let new_start = if new_len == 0 { nj } else { nj + 1 };
        let _ = writeln!(out, "@@ -{old_start},{old_len} +{new_start},{new_len} @@");
        for (offset, op) in slice.iter().enumerate() {
            let (x, y) = pos[from + offset];
            match op {
                Op::Keep => {
                    let _ = writeln!(out, " {}", a[x]);
                }
                Op::Del => {
                    let _ = writeln!(out, "-{}", a[x]);
                }
                Op::Add => {
                    let _ = writeln!(out, "+{}", b[y]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_middle_line_is_one_hunk() {
        let diff = unified_diff("a.txt", "a\nb\nc\n", "a\nB\nc\n", 3);
        assert!(diff.contains("@@ -1,3 +1,3 @@"), "{diff}");
        assert!(diff.contains("-b\n+B\n"), "{diff}");
    }

    #[test]
    fn distant_changes_make_two_hunks() {
        let old: String = (0..30).map(|n| format!("l{n}\n")).collect();
        let new = old.replace("l2\n", "x2\n").replace("l27\n", "x27\n");
        let diff = unified_diff("f", &old, &new, 3);
        assert_eq!(diff.matches("\n@@").count(), 2, "{diff}");
    }

    #[test]
    fn insertion_and_deletion_keep_numbers() {
        let diff = unified_diff("f", "a\nb\n", "a\nn\nb\n", 1);
        assert!(diff.contains("+n"), "{diff}");
        let diff = unified_diff("f", "a\nb\nc\n", "a\nc\n", 1);
        assert!(diff.contains("-b"), "{diff}");
    }

    #[test]
    fn huge_edit_distance_falls_back_to_replace() {
        let old: String = (0..2000).map(|n| format!("o{n}\n")).collect();
        let new: String = (0..2000).map(|n| format!("n{n}\n")).collect();
        let diff = unified_diff("f", &old, &new, 3);
        assert!(diff.contains("@@ -1,2000 +1,2000 @@"));
    }

    #[test]
    fn empty_to_content_starts_at_line_one() {
        let diff = unified_diff("f", "", "a\n", 3);
        assert!(diff.contains("@@ -0,0 +1,1 @@"), "{diff}");
    }
}
