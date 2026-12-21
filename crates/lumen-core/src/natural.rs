//! Natural (numeric-aware) name ordering shared by file trees and pickers.
//!
//! Runs of ASCII digits compare by numeric value, so `file9` sorts before `file10` and
//! `100` sorts after `99`. Case folds for the primary compare with a raw tiebreak, keeping the
//! order total and deterministic across platforms.

use std::cmp::Ordering;

/// Order two names naturally: digit runs by value, letters case-insensitively, raw tiebreak.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ord = natural_fold(a, b);
    if ord == Ordering::Equal {
        a.cmp(b)
    } else {
        ord
    }
}

/// Whether a byte starts a decimal digit run.
const fn is_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

fn digit_run_end(bytes: &[u8], from: usize) -> usize {
    let mut end = from;
    while end < bytes.len() && is_digit(bytes[end]) {
        end += 1;
    }
    end
}

/// Compare two digit runs by value; leading zeros do not change the value.
fn compare_digits(a: &[u8], b: &[u8]) -> Ordering {
    let a_trim = &a[a.iter().take_while(|byte| **byte == b'0').count()..];
    let b_trim = &b[b.iter().take_while(|byte| **byte == b'0').count()..];
    a_trim
        .len()
        .cmp(&b_trim.len())
        .then_with(|| a_trim.cmp(b_trim))
}

fn natural_fold(a: &str, b: &str) -> Ordering {
    let (a_bytes, b_bytes) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a_bytes.len() && j < b_bytes.len() {
        if is_digit(a_bytes[i]) && is_digit(b_bytes[j]) {
            let (ai, bj) = (digit_run_end(a_bytes, i), digit_run_end(b_bytes, j));
            let ord = compare_digits(&a_bytes[i..ai], &b_bytes[j..bj]);
            if ord != Ordering::Equal {
                return ord;
            }
            i = ai;
            j = bj;
            continue;
        }
        let (ca, cb) = (
            a[i..].chars().next().unwrap_or('\0'),
            b[j..].chars().next().unwrap_or('\0'),
        );
        let (la, lb) = (
            ca.to_lowercase().next().unwrap_or(ca),
            cb.to_lowercase().next().unwrap_or(cb),
        );
        if la != lb {
            return la.cmp(&lb);
        }
        i += ca.len_utf8();
        j += cb.len_utf8();
    }
    (a_bytes.len() - i).cmp(&(b_bytes.len() - j))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by(|a, b| natural_cmp(a, b));
        names
    }

    #[test]
    fn numeric_runs_order_by_value() {
        assert_eq!(
            sorted(vec!["file100", "file9", "file99", "file10"]),
            vec!["file9", "file10", "file99", "file100"]
        );
        assert_eq!(
            sorted(vec!["9", "99", "100", "2"]),
            vec!["2", "9", "99", "100"]
        );
        assert!(natural_cmp("v1.2.10", "v1.2.9") == Ordering::Greater);
        assert!(natural_cmp("a2b10", "a2b2") == Ordering::Greater);
    }

    #[test]
    fn leading_zeros_do_not_break_value_order() {
        assert_eq!(sorted(vec!["f10", "f009", "f9"]), vec!["f009", "f9", "f10"]);
        assert_eq!(natural_cmp("x007", "x7"), Ordering::Less);
        assert_eq!(natural_cmp("x007", "x007"), Ordering::Equal);
    }

    #[test]
    fn case_folds_with_raw_tiebreak() {
        assert_eq!(sorted(vec!["b", "a", "A"]), vec!["A", "a", "b"]);
        assert_eq!(natural_cmp("Alpha", "beta"), Ordering::Less);
        assert_eq!(natural_cmp("same", "same"), Ordering::Equal);
    }

    #[test]
    fn unicode_and_empty_names() {
        assert_eq!(
            sorted(vec!["한글10", "한글2", "한글"]),
            vec!["한글", "한글2", "한글10"]
        );
        assert_eq!(natural_cmp("", "a"), Ordering::Less);
        assert_eq!(natural_cmp("", ""), Ordering::Equal);
    }
}
