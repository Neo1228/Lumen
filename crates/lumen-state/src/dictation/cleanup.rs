//! Clean-up of a finished transcript before it lands in the draft: spoken filler words.

const FILLERS: [&str; 8] = ["um", "umm", "uh", "uhh", "uhm", "er", "erm", "hmm"];

fn is_filler(word: &str) -> bool {
    let core = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    FILLERS.contains(&core.as_str())
}

/// `text` without English filler words ("um", "uh", "er"…). Sentence punctuation that followed a
/// filler moves to the word before it; a sentence that began with one starts with a capital again.
#[must_use]
pub(crate) fn remove_fillers(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut capitalize = false;
    for word in text.split_whitespace() {
        if is_filler(word) {
            let end: String = word
                .chars()
                .rev()
                .take_while(|c| matches!(c, '.' | '?' | '!'))
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if out.is_empty() {
                capitalize = true;
            } else if !end.is_empty()
                && let Some(last) = out.last_mut()
                && !last.ends_with(['.', '?', '!'])
            {
                *last = format!("{}{end}", last.trim_end_matches([',', ';', ':']));
                capitalize = true;
            }
            continue;
        }
        if capitalize {
            let mut chars = word.chars();
            let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
            out.push(first.unwrap_or_default() + chars.as_str());
            capitalize = false;
        } else {
            out.push(word.to_owned());
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::remove_fillers;

    #[test]
    fn drops_fillers_and_keeps_the_rest() {
        assert_eq!(
            remove_fillers("So, um, I think uh we should go"),
            "So, I think we should go"
        );
        assert_eq!(remove_fillers("Um, hello there"), "Hello there");
        assert_eq!(remove_fillers("It works. Um."), "It works.");
        assert_eq!(
            remove_fillers("the umbrella and error"),
            "the umbrella and error"
        );
    }
}
