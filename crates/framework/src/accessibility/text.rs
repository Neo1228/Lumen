//! Text-run facts AccessKit wants about a value: character lengths, word
//! starts, and conversions between byte offsets and character indices (a
//! "character" is a grapheme cluster, the smallest unit a user can select).

use unicode_segmentation::UnicodeSegmentation;

/// UTF-8 length of every character. A cluster longer than 255 bytes (AccessKit
/// stores one byte per length) is split into its scalar values instead.
pub(super) fn character_lengths(text: &str) -> Vec<u8> {
    text.graphemes(true)
        .map(|cluster| u8::try_from(cluster.len()))
        .collect::<Result<Vec<u8>, _>>()
        .unwrap_or_else(|_| text.chars().map(|c| c.len_utf8() as u8).collect())
}

/// Index (in characters) where each word starts; `None` when the text has
/// more characters than a one-byte index can address.
pub(super) fn word_starts(text: &str) -> Option<Vec<u8>> {
    let mut starts = Vec::new();
    let mut index = 0_usize;
    for segment in text.split_word_bounds() {
        if segment.chars().any(char::is_alphanumeric) {
            starts.push(u8::try_from(index).ok()?);
        }
        index += segment.graphemes(true).count();
    }
    (index <= usize::from(u8::MAX) + 1).then_some(starts)
}

/// Longest text run, in characters. AccessKit addresses word starts with one byte, so a run must
/// stay under 256 characters; longer lines are cut at a word gap, as a soft wrap would.
pub(super) const MAX_RUN_CHARS: usize = 200;

/// Byte ranges of the text runs of `text`: one per line (the line break belongs to the line it
/// ends), long lines cut into pieces of at most [`MAX_RUN_CHARS`] characters. A text with no
/// characters, or one that ends with a line break, ends in an empty run: the caret can sit there.
pub(super) fn split_runs(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut runs = Vec::new();
    let mut base = 0_usize;
    for line in text.split_inclusive('\n') {
        let mut start = 0_usize;
        let mut count = 0_usize;
        let mut last_gap: Option<(usize, usize)> = None; // (byte end, characters)
        for (offset, cluster) in line.grapheme_indices(true) {
            if count == MAX_RUN_CHARS {
                let (cut, _) = last_gap.take().unwrap_or((offset, count));
                runs.push(base + start..base + cut);
                start = cut;
                count = line[start..offset].graphemes(true).count();
            }
            count += 1;
            if cluster.chars().all(char::is_whitespace) {
                last_gap = Some((offset + cluster.len(), count));
            }
        }
        runs.push(base + start..base + line.len());
        base += line.len();
    }
    if text.is_empty() || text.ends_with('\n') {
        runs.push(text.len()..text.len());
    }
    runs
}

/// `(run, character index inside it)` of byte `offset`. An offset on a run boundary belongs to
/// the run that starts there; past the last character it is the end of the last run.
pub(super) fn run_position(
    text: &str,
    runs: &[std::ops::Range<usize>],
    offset: usize,
) -> (usize, usize) {
    let offset = offset.min(text.len());
    for (index, run) in runs.iter().enumerate() {
        if offset < run.end || (index + 1 == runs.len() && offset <= run.end) {
            let within = offset.max(run.start) - run.start;
            return (index, character_index(&text[run.clone()], within));
        }
    }
    (0, 0)
}

/// Byte offset of character `index` of run number `run` (the reverse of [`run_position`]).
pub(super) fn run_offset(
    text: &str,
    runs: &[std::ops::Range<usize>],
    run: usize,
    index: usize,
) -> usize {
    let Some(range) = runs.get(run) else {
        return text.len();
    };
    range.start + byte_offset(&text[range.clone()], index)
}

/// Character index of byte `offset` (rounded up to the next boundary).
pub(super) fn character_index(text: &str, offset: usize) -> usize {
    text.grapheme_indices(true)
        .take_while(|(start, _)| *start < offset)
        .count()
}

/// Byte offset of character `index` (the end of the text past the last one).
pub(super) fn byte_offset(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .nth(index)
        .map_or(text.len(), |(start, _)| start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_indices_follow_grapheme_clusters() {
        let text = "a한e\u{301}👨‍👩‍👧";
        assert_eq!(character_lengths(text), [1, 3, 3, 18]);
        assert_eq!(text.len(), 25);
        assert_eq!(character_index(text, 0), 0);
        assert_eq!(character_index(text, 1), 1);
        assert_eq!(character_index(text, 4), 2);
        assert_eq!(character_index(text, text.len()), 4);
        assert_eq!(byte_offset(text, 2), 4);
        assert_eq!(byte_offset(text, 99), text.len());
    }

    #[test]
    fn runs_follow_lines_and_soft_cuts() {
        assert_eq!(split_runs(""), vec![0..0]);
        assert_eq!(split_runs("ab\ncd"), vec![0..3, 3..5]);
        assert_eq!(split_runs("ab\n"), vec![0..3, 3..3]);
        let long = format!("{} {}", "a".repeat(150), "b".repeat(150));
        let runs = split_runs(&long);
        assert_eq!(runs, vec![0..151, 151..301]);
        let solid = "x".repeat(450);
        assert_eq!(split_runs(&solid), vec![0..200, 200..400, 400..450]);
    }

    #[test]
    fn positions_round_trip_through_runs() {
        let text = "ab\n한글\n";
        let runs = split_runs(text);
        assert_eq!(runs.len(), 3);
        assert_eq!(run_position(text, &runs, 0), (0, 0));
        assert_eq!(run_position(text, &runs, 3), (1, 0));
        assert_eq!(run_position(text, &runs, 6), (1, 1));
        assert_eq!(run_position(text, &runs, text.len()), (2, 0));
        for offset in [0, 1, 3, 6, 10, text.len()] {
            let (run, index) = run_position(text, &runs, offset);
            assert_eq!(run_offset(text, &runs, run, index), offset);
        }
    }

    #[test]
    fn words_start_at_letters_not_separators() {
        assert_eq!(word_starts("ab cd  ef"), Some(vec![0, 3, 7]));
        assert_eq!(word_starts("안녕 세계"), Some(vec![0, 3]));
        assert_eq!(word_starts(&"x".repeat(400)), None);
    }

    #[test]
    fn a_giant_cluster_falls_back_to_scalars() {
        let text = format!("e{}", "\u{301}".repeat(200));
        assert_eq!(character_lengths(&text).len(), 201);
    }
}
