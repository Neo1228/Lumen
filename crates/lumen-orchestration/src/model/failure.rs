//! Why an attempt did not succeed, and what the next one is told of it.

/// The class of a failure. What cannot be told apart is infrastructure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Spawn, worktree, provider or reviewer trouble: tried again after a growing wait, and no
    /// worker attempt is used.
    Infrastructure,
    /// The work itself: retried at once within the task's retries, with feedback.
    Work,
    /// A limit, a sign-in or a refusal: waits for `until`, or for a person. `program_wide`
    /// holds every task of the same agent program.
    Blocked {
        until: Option<u64>,
        program_wide: bool,
    },
}

/// The first `head` and last `tail` characters of `text`: a log says what ran at its start and
/// why it failed at its end.
#[must_use]
pub fn clip(text: &str, head: usize, tail: usize) -> String {
    let count = text.chars().count();
    if count <= head.saturating_add(tail) {
        return text.to_owned();
    }
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    let left_out = count - head - tail;
    format!("{start}\n… [{left_out} characters left out] …\n{end}")
}
