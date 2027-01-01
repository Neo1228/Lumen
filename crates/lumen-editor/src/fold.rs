//! Code folding ranges from indentation blocks and brace pairs. The view draws a chevron on each
//! first line and hides the rest of the range while folded.
//!
//! Each line is reduced to a small `LineScan` without allocating, and [`FoldScanner`] keeps those
//! between edits, so a keystroke rescans only the lines that changed.

use lumen_core::textlines::LineSource;

/// Languages whose braces open and close foldable blocks.
fn brace_folds(language_id: &str) -> bool {
    !matches!(language_id, "markdown" | "plaintext" | "diff")
}

/// Languages with `/* ... */` block comments that can span lines.
fn block_comments(language_id: &str) -> bool {
    matches!(
        language_id,
        "rust"
            | "typescript"
            | "javascript"
            | "c"
            | "cpp"
            | "csharp"
            | "java"
            | "kotlin"
            | "swift"
            | "go"
            | "css"
            | "scss"
            | "php"
            | "json"
            | "json5"
            | "sql"
    )
}

/// Single quotes delimit strings in most languages; in Rust they are also lifetimes (`'a`), so the
/// scanner leaves them alone there.
fn single_quotes_are_strings(language_id: &str) -> bool {
    !matches!(language_id, "rust" | "toml" | "markdown" | "plaintext")
}

/// What the scanner needs to know about a language.
#[derive(Clone, Copy, Debug)]
struct Syntax {
    braces: bool,
    comment: Option<&'static str>,
    blocks: bool,
    single: bool,
}

impl Syntax {
    fn of(language_id: &str) -> Self {
        Self {
            braces: brace_folds(language_id),
            comment: crate::indent::line_comment(language_id),
            blocks: block_comments(language_id),
            single: single_quotes_are_strings(language_id),
        }
    }
}

/// Everything folding needs from one line, given whether it starts inside a block comment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LineScan {
    /// Braces that close a block opened on an earlier line.
    closes: u32,
    /// Braces left open at the end of the line. Pairs within the line cancel: they never fold.
    opens: u32,
    blank: bool,
    /// Leading spaces and tabs, kept apart so the tab width can be applied later.
    spaces: u32,
    tabs: u32,
    block_in: bool,
    block_out: bool,
}

fn saturate(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Scan one line. Every delimiter is ASCII, and no UTF-8 continuation byte is, so bytes are enough.
fn scan_line(line: &str, syntax: Syntax, block_in: bool) -> LineScan {
    let bytes = line.as_bytes();
    let mut spaces = 0usize;
    let mut tabs = 0usize;
    for byte in bytes {
        match byte {
            b' ' => spaces += 1,
            b'\t' => tabs += 1,
            _ => break,
        }
    }
    let mut scan = LineScan {
        blank: line.trim().is_empty(),
        spaces: saturate(spaces),
        tabs: saturate(tabs),
        block_in,
        ..LineScan::default()
    };
    if !syntax.braces {
        return scan;
    }
    let leader = syntax.comment.map(str::as_bytes);
    let mut in_block = block_in;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut at = 0usize;
    while at < bytes.len() {
        let byte = bytes[at];
        if in_block {
            if byte == b'*' && bytes.get(at + 1) == Some(&b'/') {
                in_block = false;
                at += 2;
            } else {
                at += 1;
            }
            continue;
        }
        if let Some(open) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == open {
                quote = None;
            }
            at += 1;
            continue;
        }
        if syntax.blocks && byte == b'/' && bytes.get(at + 1) == Some(&b'*') {
            in_block = true;
            at += 2;
            continue;
        }
        if let Some(leader) = leader
            && bytes[at..].starts_with(leader)
        {
            break;
        }
        match byte {
            b'"' | b'`' => quote = Some(byte),
            b'\'' => {
                // Character literal `'x'` / `'\n'` / `'\''` is skipped whole; in Rust other single
                // quotes are lifetimes and stay ordinary code, elsewhere they open a string.
                if let Some(skip) = char_literal(&line[at + 1..]) {
                    at += 1 + skip;
                    continue;
                }
                if syntax.single {
                    quote = Some(byte);
                }
            }
            b'{' => scan.opens = scan.opens.saturating_add(1),
            b'}' => {
                if scan.opens > 0 {
                    scan.opens -= 1;
                } else {
                    scan.closes = scan.closes.saturating_add(1);
                }
            }
            _ => {}
        }
        at += 1;
    }
    scan.block_out = in_block;
    scan
}

/// Bytes after an opening `'` that complete a character literal.
fn char_literal(rest: &str) -> Option<usize> {
    let mut chars = rest.chars();
    let first = chars.next()?;
    let second = chars.next()?;
    let third = chars.next();
    if first == '\\' && third == Some('\'') {
        Some(first.len_utf8() + second.len_utf8() + 1)
    } else if second == '\'' {
        Some(first.len_utf8() + 1)
    } else {
        None
    }
}

/// `(open, close)` line pairs where a brace opened on one line closes on a later line.
fn brace_pairs(scans: impl Iterator<Item = LineScan>) -> Vec<(usize, usize)> {
    let mut stack: Vec<usize> = Vec::new();
    let mut folded: Vec<(usize, usize)> = Vec::new();
    let mut last_content: Option<usize> = None;
    for (line_index, scan) in scans.enumerate() {
        if !scan.blank {
            last_content = Some(line_index);
        }
        for _ in 0..scan.closes {
            let Some(open) = stack.pop() else {
                break;
            };
            folded.push((open, line_index));
        }
        for _ in 0..scan.opens {
            stack.push(line_index);
        }
    }
    if let Some(end) = last_content {
        for open in stack {
            if end > open {
                folded.push((open, end));
            }
        }
    }
    folded
}

/// Walk `lines` and report `(open, close)` line pairs where a brace opened on one line closes on a
/// later line. Braces inside comments and strings are ignored.
pub fn brace_fold_ranges<L: LineSource + ?Sized>(
    language_id: &str,
    lines: &L,
) -> Vec<(usize, usize)> {
    let syntax = Syntax::of(language_id);
    if !syntax.braces {
        return Vec::new();
    }
    let mut in_block = false;
    brace_pairs(lines.all().map(|line| {
        let scan = scan_line(line, syntax, in_block);
        in_block = scan.block_out;
        scan
    }))
}

/// Folding state of one buffer, kept between edits.
#[derive(Clone, Debug, Default)]
pub struct FoldScanner {
    language: String,
    lines: Vec<(String, LineScan)>,
}

impl FoldScanner {
    /// Bring the cache up to date with `lines`, rescanning only the changed middle and any
    /// following line whose block-comment state moved. Returns how many lines it scanned.
    fn update<L: LineSource + ?Sized>(&mut self, language_id: &str, lines: &L) -> usize {
        if self.language != language_id {
            language_id.clone_into(&mut self.language);
            self.lines.clear();
        }
        let syntax = Syntax::of(language_id);
        let prefix = self
            .lines
            .iter()
            .zip(lines.all())
            .take_while(|((old, _), new)| old == *new)
            .count();
        let limit = self.lines.len().min(lines.count()) - prefix;
        let suffix = self.lines[prefix..]
            .iter()
            .rev()
            .zip(lines.span(prefix..lines.count()).rev())
            .take(limit)
            .take_while(|((old, _), new)| old == *new)
            .count();
        let old_end = self.lines.len() - suffix;
        let new_end = lines.count() - suffix;
        if prefix < old_end || prefix < new_end {
            self.lines.splice(
                prefix..old_end,
                lines
                    .span(prefix..new_end)
                    .map(|line| (line.to_owned(), LineScan::default())),
            );
        }
        let mut in_block = prefix > 0 && self.lines[prefix - 1].1.block_out;
        let mut scanned = 0;
        for (index, (line, scan)) in self.lines.iter_mut().enumerate().skip(prefix) {
            if index >= new_end && scan.block_in == in_block {
                break;
            }
            *scan = scan_line(line, syntax, in_block);
            in_block = scan.block_out;
            scanned += 1;
        }
        scanned
    }

    /// Every foldable `(first, last)` line range of `lines`: indentation blocks plus brace pairs,
    /// merged so each starting line has at most one range (the widest). Sorted by first line.
    pub fn ranges<L: LineSource + ?Sized>(
        &mut self,
        language_id: &str,
        lines: &L,
        tab_width: usize,
    ) -> Vec<(usize, usize)> {
        self.update(language_id, lines);
        // Widest end per starting line; zero means none, as a real end is past its start.
        let mut ends = vec![0usize; self.lines.len()];
        let mut add = |first: usize, last: usize| {
            if last > first {
                ends[first] = ends[first].max(last);
            }
        };
        let tab_width = tab_width.max(1);
        let mut stack: Vec<(usize, usize)> = Vec::new();
        let mut last_content: Option<usize> = None;
        for (index, (_, scan)) in self.lines.iter().enumerate() {
            if scan.blank {
                continue;
            }
            let indent = (scan.tabs as usize)
                .saturating_mul(tab_width)
                .saturating_add(scan.spaces as usize);
            while let Some(&(start, open)) = stack.last() {
                if open < indent {
                    break;
                }
                stack.pop();
                if let Some(end) = last_content {
                    add(start, end);
                }
            }
            stack.push((index, indent));
            last_content = Some(index);
        }
        if let Some(end) = last_content {
            for (start, _) in stack {
                add(start, end);
            }
        }
        for (first, last) in brace_pairs(self.lines.iter().map(|(_, scan)| *scan)) {
            add(first, last);
        }
        ends.into_iter()
            .enumerate()
            .filter(|&(_, last)| last > 0)
            .collect()
    }
}

/// [`FoldScanner::ranges`] for a buffer scanned once.
pub fn fold_ranges<L: LineSource + ?Sized>(
    language_id: &str,
    lines: &L,
    tab_width: usize,
) -> Vec<(usize, usize)> {
    FoldScanner::default().ranges(language_id, lines, tab_width)
}

#[cfg(test)]
mod reference;

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn brace_folds_cover_flat_braces_and_ignore_strings_and_comments() {
        let src = lines("fn a() {\nlet x = '{';\n// }\nlet y = 1;\n}\nfn b()\n{\n let z = 2;\n}\n");
        let ranges = brace_fold_ranges("rust", &src);
        assert!(ranges.contains(&(0, 4)), "flat function body: {ranges:?}");
        assert!(ranges.contains(&(6, 8)), "brace on next line: {ranges:?}");
        assert!(
            !ranges.iter().any(|(a, _)| *a == 1 || *a == 2),
            "braces in strings/comments do not fold: {ranges:?}"
        );
    }

    #[test]
    fn fold_ranges_merge_indentation_and_brace_folds() {
        let src = lines("fn a() {\nif x {\nwork();\n}\n}\n");
        let ranges = fold_ranges("rust", &src, 4);
        assert_eq!(ranges, vec![(0, 4), (1, 3)]);
        let flat = lines("a\nb\nc\n");
        assert!(fold_ranges("rust", &flat, 4).is_empty());
        let md = lines("```\n{\n}\n```\n");
        assert!(brace_fold_ranges("markdown", &md).is_empty());
    }

    /// The per-keystroke budget, counted in work rather than time: typing in a 20,000-line
    /// file scans the edited line, not the file.
    #[test]
    fn a_keystroke_in_a_large_file_scans_one_line() {
        let mut buffer: Vec<String> = (0..20_000)
            .map(|i| format!("    let v{i} = {i};"))
            .collect();
        let mut scanner = FoldScanner::default();
        assert_eq!(scanner.update("rust", &buffer), 20_000);
        assert_eq!(scanner.update("rust", &buffer), 0);
        buffer[10_000].push('x');
        assert_eq!(scanner.update("rust", &buffer), 1);
        buffer.insert(5, "fn f() {".to_owned());
        assert_eq!(scanner.update("rust", &buffer), 1);
        buffer.remove(5);
        assert_eq!(scanner.update("rust", &buffer), 0);
        // Opening a block comment changes what every later line means.
        buffer[19_000].push_str(" /*");
        assert_eq!(scanner.update("rust", &buffer), 1_000);
    }

    struct Rng(u64);

    impl Rng {
        fn below(&mut self, bound: usize) -> usize {
            // xorshift64*: deterministic and good enough to pick test inputs.
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
        }
    }

    const PIECES: &[&str] = &[
        "{", "}", " ", "  ", "\t", "\"", "'", "`", "\\", "/", "*", "/*", "*/", "//", "#", "--",
        ";", ";;", "'{'", "'\\''", "'é'", "'a", "é", "한", "\u{a0}", "x", "fn ", "\r",
    ];

    fn random_line(rng: &mut Rng) -> String {
        (0..rng.below(9))
            .map(|_| PIECES[rng.below(PIECES.len())])
            .collect()
    }

    /// The incremental scanner and the previous whole-file algorithm agree after every edit.
    #[test]
    fn incremental_ranges_match_the_previous_algorithm_on_random_edits() {
        let languages = [
            "rust",
            "typescript",
            "python",
            "sql",
            "lua",
            "ini",
            "clojure",
            "css",
            "markdown",
            "xml",
        ];
        for seed in 1..=400u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let language = languages[rng.below(languages.len())];
            let tab_width = 1 + rng.below(8);
            let mut buffer: Vec<String> =
                (0..rng.below(30)).map(|_| random_line(&mut rng)).collect();
            let mut scanner = FoldScanner::default();
            for step in 0..40 {
                let at = rng.below(buffer.len() + 1);
                match rng.below(5) {
                    0 => buffer.insert(at, random_line(&mut rng)),
                    1 if at < buffer.len() => {
                        buffer.remove(at);
                    }
                    2 if at < buffer.len() => {
                        buffer[at].push_str(PIECES[rng.below(PIECES.len())]);
                    }
                    3 if at < buffer.len() => buffer[at] = random_line(&mut rng),
                    _ => {
                        let count = rng.below(4);
                        let end = (at + count).min(buffer.len());
                        let added: Vec<String> =
                            (0..rng.below(4)).map(|_| random_line(&mut rng)).collect();
                        buffer.splice(at..end, added);
                    }
                }
                assert_eq!(
                    scanner.ranges(language, &buffer, tab_width),
                    reference::fold_ranges(language, &buffer, tab_width),
                    "seed {seed} step {step} {language} {buffer:?}"
                );
                assert_eq!(
                    brace_fold_ranges(language, &buffer),
                    reference::brace_fold_ranges(language, &buffer),
                    "seed {seed} step {step} {language} {buffer:?}"
                );
            }
        }
    }
}
