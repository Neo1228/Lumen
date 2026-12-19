//! Byte-level BPE with the OpenAI pre-tokenizer rules, in plain Rust.
//!
//! The vocabulary is the `.tiktoken` text format (one `base64(bytes) rank` line per token).
//! Counting splits text with the encoding's pre-tokenizer pattern and runs rank-ordered byte
//! merges inside each piece; only the piece count is needed, so no token ids are retained.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use super::{TokenEncoding, base64};

/// A parsed mergeable-rank table.
#[derive(Debug)]
pub(crate) struct BpeVocab {
    ranks: HashMap<Vec<u8>, u32>,
}

impl BpeVocab {
    /// Parse a `.tiktoken` rank file. Malformed non-empty lines fail the load.
    pub(crate) fn parse(text: &str) -> Result<Self, &'static str> {
        let mut ranks = HashMap::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let (token, rank) = line.split_once(' ').ok_or("vocab line has no rank")?;
            let bytes = base64::decode(token.trim())?;
            let rank: u32 = rank
                .trim()
                .parse()
                .map_err(|_error| "vocab rank is not a number")?;
            ranks.insert(bytes, rank);
        }
        if ranks.is_empty() {
            return Err("vocab file has no entries");
        }
        Ok(Self { ranks })
    }

    /// Number of entries in the rank table.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.ranks.len()
    }

    /// Tokens of `text` under `encoding` (special-token strings are ordinary text).
    pub(crate) fn count(&self, encoding: TokenEncoding, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        pretoken_spans(text, encoding)
            .into_iter()
            .map(|(start, end)| {
                let piece = text.get(start..end).unwrap_or("");
                self.count_piece(piece)
            })
            .sum()
    }

    /// Tokens of one pre-tokenized piece: start with UTF-8 bytes, merge adjacent pieces by the
    /// lowest rank anywhere in the piece until no mergeable pair remains.
    fn count_piece(&self, piece: &str) -> usize {
        let bytes = piece.as_bytes();
        let len = bytes.len();
        if len == 0 {
            return 0;
        }
        // tiktoken checks the whole piece against the vocabulary before running merges.
        if len == 1 || self.ranks.contains_key(bytes) {
            return 1;
        }
        let mut nodes: Vec<Node> = (0..len)
            .map(|index| Node {
                start: index,
                end: index + 1,
                prev: index.checked_sub(1),
                next: (index + 1 < len).then_some(index + 1),
                alive: true,
                version: 0,
            })
            .collect();
        let mut heap: BinaryHeap<Candidate> = BinaryHeap::with_capacity(len);
        let mut order = 0u64;
        for index in 0..len.saturating_sub(1) {
            if let Some(rank) = self.pair_rank(bytes, index, index + 2) {
                heap.push(Candidate {
                    rank,
                    left: index,
                    right: index + 1,
                    left_version: 0,
                    right_version: 0,
                    left_end: index + 1,
                    right_end: index + 2,
                    order,
                });
                order += 1;
            }
        }
        let mut pieces = len;
        while let Some(candidate) = heap.pop() {
            let (Some(left_node), Some(right_node)) =
                (nodes.get(candidate.left), nodes.get(candidate.right))
            else {
                continue;
            };
            if !left_node.alive
                || !right_node.alive
                || left_node.next != Some(candidate.right)
                || left_node.version != candidate.left_version
                || right_node.version != candidate.right_version
                || left_node.end != candidate.left_end
                || right_node.end != candidate.right_end
            {
                continue;
            }
            // Merge right into left.
            if let Some(node) = nodes.get_mut(candidate.right) {
                node.alive = false;
                node.version = node.version.wrapping_add(1);
            }
            let next = nodes.get(candidate.right).and_then(|node| node.next);
            let (left_start, right_end, prev) = {
                let Some(left_node) = nodes.get_mut(candidate.left) else {
                    continue;
                };
                let prev = left_node.prev;
                left_node.end = candidate.right_end;
                left_node.version = left_node.version.wrapping_add(1);
                left_node.next = next;
                (left_node.start, left_node.end, prev)
            };
            if let Some(next_index) = next
                && let Some(next_node) = nodes.get_mut(next_index)
            {
                next_node.prev = Some(candidate.left);
            }
            pieces -= 1;
            let left_node = nodes.get(candidate.left);
            let left_version = left_node.map_or(0, |node| node.version);
            if let Some(prev_index) = prev
                && let Some(prev_node) = nodes.get(prev_index)
                && let Some(rank) = self.pair_rank(bytes, prev_node.start, right_end)
            {
                heap.push(Candidate {
                    rank,
                    left: prev_index,
                    right: candidate.left,
                    left_version: prev_node.version,
                    right_version: left_version,
                    left_end: prev_node.end,
                    right_end,
                    order,
                });
                order += 1;
            }
            if let Some(next_index) = next
                && let Some(next_node) = nodes.get(next_index)
                && let Some(rank) = self.pair_rank(bytes, left_start, next_node.end)
            {
                heap.push(Candidate {
                    rank,
                    left: candidate.left,
                    right: next_index,
                    left_version,
                    right_end: next_node.end,
                    left_end: right_end,
                    right_version: next_node.version,
                    order,
                });
                order += 1;
            }
        }
        pieces
    }

    fn pair_rank(&self, bytes: &[u8], start: usize, end: usize) -> Option<u32> {
        self.ranks.get(bytes.get(start..end)?).copied()
    }
}

#[derive(Debug)]
struct Node {
    start: usize,
    end: usize,
    prev: Option<usize>,
    next: Option<usize>,
    alive: bool,
    version: u32,
}

#[derive(Debug, PartialEq, Eq)]
struct Candidate {
    rank: u32,
    left: usize,
    right: usize,
    left_version: u32,
    right_version: u32,
    left_end: usize,
    right_end: usize,
    order: u64,
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .rank
            .cmp(&self.rank)
            .then_with(|| other.order.cmp(&self.order))
    }
}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---- pre-tokenizer ----

fn is_letter(c: char) -> bool {
    c.is_alphabetic() && !c.is_numeric()
}

fn is_number(c: char) -> bool {
    c.is_numeric()
}

/// Combining marks outside the alphabetic property (the common combining blocks).
fn is_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

/// `\p{Lu}\p{Lt}\p{Lm}\p{Lo}\p{M}` approximation for the o200k pre-tokenizer.
fn is_upper_set(c: char) -> bool {
    (is_letter(c) && !c.is_lowercase()) || is_mark(c)
}

/// `\p{Ll}\p{Lm}\p{Lo}\p{M}` approximation for the o200k pre-tokenizer.
fn is_lower_set(c: char) -> bool {
    (is_letter(c) && !c.is_uppercase()) || is_mark(c)
}

struct Scan<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Scan<'a> {
    fn new(text: &'a str, pos: usize) -> Self {
        Self { text, pos }
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.pos..)?.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn consume_while(&mut self, f: impl Fn(char) -> bool) -> usize {
        let mut count = 0;
        while let Some(c) = self.peek() {
            if f(c) {
                self.bump();
                count += 1;
            } else {
                break;
            }
        }
        count
    }
}

fn char_at(text: &str, pos: usize) -> Option<char> {
    text.get(pos..)?.chars().next()
}

/// Case-insensitive ASCII contraction after an apostrophe: `'s 't 'd 'm 'll 've 're`.
fn contraction_after_apostrophe(text: &str, apostrophe: usize) -> Option<usize> {
    if char_at(text, apostrophe)? != '\'' {
        return None;
    }
    let rest = text.get(apostrophe + 1..)?;
    let mut chars = rest.chars();
    let first = chars.next()?;
    let lower = first.to_ascii_lowercase();
    if matches!(lower, 's' | 't' | 'd' | 'm') {
        return Some(apostrophe + 1 + first.len_utf8());
    }
    if matches!(lower, 'l' | 'v' | 'r') {
        let second = chars.next()?;
        let pair = matches!(
            (lower, second.to_ascii_lowercase()),
            ('l', 'l') | ('v', 'e') | ('r', 'e')
        );
        if pair {
            return Some(apostrophe + 1 + first.len_utf8() + second.len_utf8());
        }
    }
    None
}

/// Byte spans of the pre-tokenizer pieces for `encoding`.
pub(crate) fn pretoken_spans(text: &str, encoding: TokenEncoding) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut pos = 0;
    while pos < text.len() {
        let end = match encoding {
            TokenEncoding::Cl100k => scan_cl100k(text, pos),
            TokenEncoding::O200k => scan_o200k(text, pos),
        };
        let end = end.max(pos + char_at(text, pos).map_or(1, char::len_utf8));
        let end = end.min(text.len());
        spans.push((pos, end));
        pos = end;
    }
    spans
}

fn scan_cl100k(text: &str, start: usize) -> usize {
    let Some(first) = char_at(text, start) else {
        return text.len();
    };
    // `'(?i:[sdmt]|ll|ve|re)`
    if first == '\''
        && let Some(end) = contraction_after_apostrophe(text, start)
    {
        return end;
    }
    // `[^\r\n\p{L}\p{N}]?+\p{L}++`
    {
        let mut probe = Scan::new(text, start);
        if let Some(c) = probe.peek()
            && c != '\r'
            && c != '\n'
            && !is_letter(c)
            && !is_number(c)
        {
            probe.bump();
        }
        if probe.peek().is_some_and(is_letter) {
            probe.consume_while(is_letter);
            return probe.pos;
        }
    }
    // `\p{N}{1,3}+`
    if is_number(first) {
        let mut scan = Scan::new(text, start);
        let mut count = 0;
        while count < 3 && scan.peek().is_some_and(is_number) {
            scan.bump();
            count += 1;
        }
        return scan.pos;
    }
    // ` ?[^\s\p{L}\p{N}]++[\r\n]*+`
    {
        let mut probe = Scan::new(text, start);
        if probe.peek() == Some(' ') {
            probe.bump();
        }
        if probe
            .peek()
            .is_some_and(|c| !c.is_whitespace() && !is_letter(c) && !is_number(c))
        {
            probe.consume_while(|c| !c.is_whitespace() && !is_letter(c) && !is_number(c));
            probe.consume_while(|c| c == '\r' || c == '\n');
            return probe.pos;
        }
    }
    if first.is_whitespace() {
        return scan_cl100k_whitespace(text, start);
    }
    start + first.len_utf8()
}

fn scan_cl100k_whitespace(text: &str, start: usize) -> usize {
    let mut scan = Scan::new(text, start);
    scan.consume_while(char::is_whitespace);
    let run_end = scan.pos;
    // `\s++$`
    if run_end == text.len() {
        return run_end;
    }
    // `\s*[\r\n]`: whitespace run up to and including its last newline.
    if let Some(end) = last_newline_end(text, start, run_end) {
        return end;
    }
    // `\s+(?!\S)` then `\s`.
    leave_last_whitespace(text, start, run_end)
}

fn scan_o200k(text: &str, start: usize) -> usize {
    let Some(first) = char_at(text, start) else {
        return text.len();
    };
    // Alternative 1 and 2: word with upper/lower split, optional contraction.
    if let Some(end) = o200k_word(text, start, true) {
        return end;
    }
    if let Some(end) = o200k_word(text, start, false) {
        return end;
    }
    // `\p{N}{1,3}`
    if is_number(first) {
        let mut scan = Scan::new(text, start);
        let mut count = 0;
        while count < 3 && scan.peek().is_some_and(is_number) {
            scan.bump();
            count += 1;
        }
        return scan.pos;
    }
    // ` ?[^\s\p{L}\p{N}]+[\r\n/]*`
    {
        let mut probe = Scan::new(text, start);
        if probe.peek() == Some(' ') {
            probe.bump();
        }
        if probe
            .peek()
            .is_some_and(|c| !c.is_whitespace() && !is_letter(c) && !is_number(c))
        {
            probe.consume_while(|c| !c.is_whitespace() && !is_letter(c) && !is_number(c));
            probe.consume_while(|c| c == '\r' || c == '\n' || c == '/');
            return probe.pos;
        }
    }
    if first.is_whitespace() {
        return scan_o200k_whitespace(text, start);
    }
    start + first.len_utf8()
}

fn o200k_word(text: &str, start: usize, require_lower: bool) -> Option<usize> {
    let mut scan = Scan::new(text, start);
    if let Some(c) = scan.peek()
        && c != '\r'
        && c != '\n'
        && !is_letter(c)
        && !is_number(c)
    {
        scan.bump();
    }
    if require_lower {
        // `upper* lower+`: greedy upper run, then lower run; backtrack one shared char if
        // upper consumed everything in a script without case (CJK, modifier letters, marks).
        let upper_start = scan.pos;
        scan.consume_while(is_upper_set);
        let upper_end = scan.pos;
        let mut lower_scan = Scan::new(text, upper_end);
        if lower_scan.consume_while(is_lower_set) > 0 {
            return Some(finish_word(text, lower_scan.pos));
        }
        // Backtrack one char from the upper run if it also belongs to the lower set.
        let last_start = prev_char_start(text, upper_start, upper_end)?;
        let last = char_at(text, last_start)?;
        if is_lower_set(last) {
            let mut back = Scan::new(text, last_start);
            back.consume_while(is_lower_set);
            return Some(finish_word(text, back.pos));
        }
        None
    } else {
        // `upper+ lower*`
        if scan.consume_while(is_upper_set) == 0 {
            return None;
        }
        scan.consume_while(is_lower_set);
        Some(finish_word(text, scan.pos))
    }
}

fn finish_word(text: &str, end: usize) -> usize {
    if char_at(text, end) == Some('\'')
        && let Some(contraction) = contraction_after_apostrophe(text, end)
    {
        return contraction;
    }
    end
}

fn prev_char_start(text: &str, start: usize, end: usize) -> Option<usize> {
    if end <= start {
        return None;
    }
    let slice = text.get(start..end)?;
    slice
        .char_indices()
        .next_back()
        .map(|(offset, _)| start + offset)
}

fn last_newline_end(text: &str, start: usize, end: usize) -> Option<usize> {
    let slice = text.get(start..end)?;
    let mut last = None;
    for (offset, c) in slice.char_indices() {
        if c == '\r' || c == '\n' {
            last = Some(start + offset + c.len_utf8());
        }
    }
    last
}

/// `\s+(?!\S)` matches the whitespace run minus its final character when another character
/// follows; a single whitespace character falls through to `\s`.
fn leave_last_whitespace(text: &str, start: usize, run_end: usize) -> usize {
    let Some(last_start) = prev_char_start(text, start, run_end) else {
        return run_end;
    };
    if last_start > start && run_end == text.len() {
        return run_end;
    }
    if last_start > start {
        return last_start;
    }
    run_end
}

fn scan_o200k_whitespace(text: &str, start: usize) -> usize {
    let mut scan = Scan::new(text, start);
    scan.consume_while(char::is_whitespace);
    let run_end = scan.pos;
    // `\s*[\r\n]+`
    if let Some(end) = last_newline_end(text, start, run_end) {
        return end;
    }
    // `\s+(?!\S)` then `\s+`
    if run_end == text.len() {
        return run_end;
    }
    leave_last_whitespace(text, start, run_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64_encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let a = chunk[0];
            let b = *chunk.get(1).unwrap_or(&0);
            let c = *chunk.get(2).unwrap_or(&0);
            out.push(ALPHABET[(a >> 2) as usize] as char);
            out.push(ALPHABET[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[(c & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    /// A hand-made vocabulary with all 256 byte tokens plus a few merges. The merge ranks are
    /// ordered so `he -> hel -> hell -> hello` and ` hello` form one token.
    fn fixture_text() -> String {
        let mut entries: Vec<(Vec<u8>, u32)> = (0..=255u16)
            .map(|b| (vec![b as u8], u32::from(b)))
            .collect();
        let merges: &[(&str, u32)] = &[
            ("he", 256),
            ("hel", 257),
            ("hell", 258),
            ("hello", 259),
            (" hello", 260),
            ("wo", 261),
            ("wor", 262),
            ("worl", 263),
            ("orld", 264),
            ("dont", 265),
            ("don", 266),
        ];
        for (token, rank) in merges {
            entries.push((token.as_bytes().to_vec(), *rank));
        }
        entries.sort_by_key(|(_, rank)| *rank);
        entries.dedup_by(|a, b| a.0 == b.0);
        let mut out = String::new();
        for (bytes, rank) in entries {
            out.push_str(&b64_encode(&bytes));
            out.push(' ');
            out.push_str(&rank.to_string());
            out.push('\n');
        }
        out
    }

    fn fixture() -> BpeVocab {
        BpeVocab::parse(&fixture_text()).unwrap()
    }

    fn pieces(text: &str, encoding: TokenEncoding) -> Vec<&str> {
        pretoken_spans(text, encoding)
            .into_iter()
            .filter_map(|(start, end)| text.get(start..end))
            .collect()
    }

    #[test]
    fn parses_the_tiktoken_line_format() {
        let vocab = fixture();
        assert_eq!(vocab.len(), 256 + 11);
        assert_eq!(vocab.ranks.get(b"hello".as_slice()), Some(&259));
        assert!(BpeVocab::parse("").is_err());
        assert!(BpeVocab::parse("not-base64 1").is_err());
        assert!(BpeVocab::parse("aGk=").is_err());
    }

    #[test]
    fn merges_by_rank_and_counts_golden_fixture_cases() {
        let vocab = fixture();
        for encoding in [TokenEncoding::Cl100k, TokenEncoding::O200k] {
            assert_eq!(vocab.count(encoding, ""), 0);
            assert_eq!(vocab.count(encoding, "hello"), 1);
            assert_eq!(vocab.count(encoding, "hell"), 1);
            assert_eq!(vocab.count(encoding, "he"), 1);
            assert_eq!(vocab.count(encoding, "hellohello"), 2);
            assert_eq!(vocab.count(encoding, "hello hello"), 2);
            assert_eq!(vocab.count(encoding, " hello"), 1);
            assert_eq!(vocab.count(encoding, "world"), 2);
            assert_eq!(vocab.count(encoding, "abc"), 3);
            assert_eq!(vocab.count(encoding, "12345"), 5);
            assert_eq!(vocab.count(encoding, "x"), 1);
        }
        assert_eq!(vocab.count(TokenEncoding::Cl100k, "don't"), 3);
        assert_eq!(vocab.count(TokenEncoding::O200k, "don't"), 5);
    }

    #[test]
    fn merged_pieces_recombine_through_the_rank_table() {
        // Base bytes plus bc=256, ab=257, abc=258: bc merges first to [a, bc], whose
        // concatenation is rank 258, so the piece ends as one token `abc`.
        let mut text = String::new();
        for b in 0..=255u16 {
            text.push_str(&b64_encode(&[b as u8]));
            text.push(' ');
            text.push_str(&b.to_string());
            text.push('\n');
        }
        for (token, rank) in [("bc", 256u32), ("ab", 257), ("abc", 258)] {
            text.push_str(&b64_encode(token.as_bytes()));
            text.push(' ');
            text.push_str(&rank.to_string());
            text.push('\n');
        }
        let vocab = BpeVocab::parse(&text).unwrap();
        assert_eq!(vocab.count(TokenEncoding::Cl100k, "abc"), 1);
        // Without the `abc` rank the two merges cannot recombine.
        let mut without_abc = String::new();
        for b in 0..=255u16 {
            without_abc.push_str(&b64_encode(&[b as u8]));
            without_abc.push(' ');
            without_abc.push_str(&b.to_string());
            without_abc.push('\n');
        }
        for (token, rank) in [("bc", 256u32), ("ab", 257)] {
            without_abc.push_str(&b64_encode(token.as_bytes()));
            without_abc.push(' ');
            without_abc.push_str(&rank.to_string());
            without_abc.push('\n');
        }
        let vocab = BpeVocab::parse(&without_abc).unwrap();
        assert_eq!(vocab.count(TokenEncoding::Cl100k, "abc"), 2);
    }

    #[test]
    fn cl100k_pretokens_match_the_published_pattern() {
        assert_eq!(
            pieces("hello world", TokenEncoding::Cl100k),
            ["hello", " world"]
        );
        assert_eq!(pieces("don't", TokenEncoding::Cl100k), ["don", "'t"]);
        assert_eq!(pieces("it's", TokenEncoding::Cl100k), ["it", "'s"]);
        assert_eq!(pieces("we're", TokenEncoding::Cl100k), ["we", "'re"]);
        assert_eq!(pieces("12345", TokenEncoding::Cl100k), ["123", "45"]);
        assert_eq!(pieces("a\nb", TokenEncoding::Cl100k), ["a", "\n", "b"]);
        assert_eq!(pieces("a  b", TokenEncoding::Cl100k), ["a", " ", " b"]);
        assert_eq!(pieces("  hello", TokenEncoding::Cl100k), [" ", " hello"]);
        assert_eq!(
            pieces("fn main() {}", TokenEncoding::Cl100k),
            ["fn", " main", "()", " {}"]
        );
        assert_eq!(pieces("a\n\nb", TokenEncoding::Cl100k), ["a", "\n\n", "b"]);
        assert_eq!(
            pieces("path/to/file", TokenEncoding::Cl100k),
            ["path", "/to", "/file"]
        );
        assert_eq!(pieces("a/b", TokenEncoding::Cl100k), ["a", "/b"]);
        assert_eq!(pieces("\t\r\n  ", TokenEncoding::Cl100k), ["\t\r\n  "]);
        assert_eq!(
            pieces("a\u{0301}b", TokenEncoding::Cl100k),
            ["a", "\u{0301}b"]
        );
        assert_eq!(
            pieces("emoji 🙂 test", TokenEncoding::Cl100k),
            ["emoji", " 🙂", " test"]
        );
        assert_eq!(
            pieces("hello, world! 42\nnext line", TokenEncoding::Cl100k),
            [
                "hello", ",", " world", "!", " ", "42", "\n", "next", " line"
            ]
        );
    }

    #[test]
    fn o200k_pretokens_match_the_published_pattern() {
        assert_eq!(
            pieces("hello world", TokenEncoding::O200k),
            ["hello", " world"]
        );
        assert_eq!(pieces("don't", TokenEncoding::O200k), ["don't"]);
        assert_eq!(pieces("I'm", TokenEncoding::O200k), ["I'm"]);
        assert_eq!(pieces("HELLO", TokenEncoding::O200k), ["HELLO"]);
        assert_eq!(pieces("HELlo", TokenEncoding::O200k), ["HELlo"]);
        assert_eq!(pieces("12345", TokenEncoding::O200k), ["123", "45"]);
        assert_eq!(
            pieces("fn main() {}", TokenEncoding::O200k),
            ["fn", " main", "()", " {}"]
        );
        assert_eq!(
            pieces("path/to/file", TokenEncoding::O200k),
            ["path", "/to", "/file"]
        );
        assert_eq!(pieces("a/b", TokenEncoding::O200k), ["a", "/b"]);
        assert_eq!(pieces("a  b", TokenEncoding::O200k), ["a", " ", " b"]);
        assert_eq!(pieces("  hello", TokenEncoding::O200k), [" ", " hello"]);
        assert_eq!(pieces("\t\r\n  ", TokenEncoding::O200k), ["\t\r\n", "  "]);
        assert_eq!(pieces("a\u{0301}b", TokenEncoding::O200k), ["a\u{0301}b"]);
        assert_eq!(
            pieces("emoji 🙂 test", TokenEncoding::O200k),
            ["emoji", " 🙂", " test"]
        );
        assert_eq!(
            pieces("hello, world! 42\nnext line", TokenEncoding::O200k),
            [
                "hello", ",", " world", "!", " ", "42", "\n", "next", " line"
            ]
        );
    }

    #[test]
    fn unicode_text_is_covered_without_empty_or_overlapping_spans() {
        for encoding in [TokenEncoding::Cl100k, TokenEncoding::O200k] {
            for text in [
                "这是一个用于测试分词器的中文句子",
                "héllo wörld",
                "emoji 🙂 test",
                "\t\r\n  ",
                "a\u{0301}b",
            ] {
                let spans = pretoken_spans(text, encoding);
                let mut cursor = 0;
                for (start, end) in &spans {
                    assert_eq!(*start, cursor, "{text:?}");
                    assert!(end > start, "{text:?}");
                    assert!(*end <= text.len(), "{text:?}");
                    cursor = *end;
                }
                assert_eq!(cursor, text.len(), "{text:?}");
            }
        }
    }
}
