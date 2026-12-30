// ---- @file attachments ----

/// Most `@path` attachments added to one prompt.
pub(super) const MAX_MENTION_ATTACHMENTS: usize = 4;

/// Bytes read from one attached file.
pub(super) const ATTACH_BYTE_CAP: u64 = 128 * 1024;

/// Characters of an attached file sent to the model.
pub(super) const ATTACH_CHAR_CAP: usize = 32_000;

/// Whether the files `attached` adds to the typed `prompt` are longer than one attachment may
/// be: such a prompt is never stored inline in the session.
pub(crate) fn over_attach_cap(attached: &str, prompt: &str) -> bool {
    attached
        .chars()
        .count()
        .saturating_sub(prompt.chars().count())
        > ATTACH_CHAR_CAP
}

/// A code fence longer than any in `content`, so that the file stays one block.
pub(super) fn fence_for(content: &str) -> String {
    let longest = content
        .lines()
        .map(|line| {
            line.trim_start_matches(' ')
                .chars()
                .take_while(|ch| *ch == '`')
                .count()
        })
        .max()
        .unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}
