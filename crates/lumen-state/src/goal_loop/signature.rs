//! What two runs of the same failing check have in common.

/// Units a duration is printed with, stuck to the number or as the next word.
const UNITS: [&str; 10] = [
    "ns", "µs", "us", "ms", "s", "sec", "secs", "seconds", "m", "min",
];

fn is_number(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit())
        && word.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Whether `word` changes from run to run whatever the code does: a duration, a clock time, a
/// date, an address or a process id. Counts, line numbers and values stay.
fn volatile(word: &str, previous: &str, next: &str) -> bool {
    if word.starts_with("0x") || word.starts_with("pid=") {
        return true;
    }
    if previous.eq_ignore_ascii_case("pid") {
        return true;
    }
    if is_number(word) && UNITS.contains(&next) && next.len() > 1 {
        return true;
    }
    if UNITS
        .iter()
        .any(|unit| word.strip_suffix(unit).is_some_and(is_number))
    {
        return true;
    }
    // `12:01:02`, `2026-12-31`, `2026-12-31T12:01:02.5Z`; not `src/a.rs:4:9`.
    let stamp = word
        .bytes()
        .all(|b| b.is_ascii_digit() || b":-.TZ+".contains(&b));
    stamp && (word.matches(':').count() >= 2 || word.matches('-').count() == 2)
}

/// `tail` with the volatile words masked.
pub(super) fn signature(exit_code: Option<i32>, tail: &str) -> String {
    let mut out = format!("{exit_code:?}\n");
    for line in tail.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let bare = |word: &str| {
            word.trim_matches(|c: char| "()[]{},;\"'`".contains(c))
                .to_owned()
        };
        for (index, word) in words.iter().enumerate() {
            let previous = index.checked_sub(1).map_or("", |i| words[i]);
            let next = words.get(index + 1).map_or_else(String::new, |w| bare(w));
            // `thread 'x' (4411) panicked` names the thread's id.
            let thread_id = next == "panicked" && word.starts_with('(');
            if thread_id || volatile(bare(word).trim_end_matches([':', '.']), previous, &next) {
                out.push('#');
            } else {
                out.push_str(word);
            }
            out.push(' ');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changes_by_itself_is_ignored() {
        let same = |a: &str, b: &str| signature(Some(1), a) == signature(Some(1), b);
        assert!(same("1 failed in 0.21s", "1 failed in 0.34s"));
        assert!(same(
            "took 3 seconds (12:01:02)",
            "took 4 seconds (12:09:55)"
        ));
        assert!(same("pid 4411 at 0x7ffee1", "pid 9020 at 0x7ffab0"));
        assert!(same(
            "thread 'a' (101) panicked",
            "thread 'a' (977) panicked"
        ));
        assert!(!same("5 failed", "3 failed"));
        assert!(!same("src/a.rs:4:9: error", "src/a.rs:7:9: error"));
        assert!(!same("expected 2 got 3", "expected 2 got 4"));
    }
}
