//! Shake: send short, recoverable stand-ins for old bulk instead of the bulk itself.
//!
//! A [`ShakeMark`] on a message says what of it is left out of requests. The message keeps its
//! text, tool rows and images, so the transcript reads as before and clearing the mark restores
//! the exact request. Everything here is a pure function of the message: no clock and no counter,
//! so a shaken request is the same bytes every time and the provider's prompt cache holds.
//!
//! The caller supplies `id`, the content address of a replaced text, and stores the text under it
//! so the model can read it back with `read_file shake:{id}`.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::session::{MsgImage, ToolExchange, ToolNote, ToolRound};

/// Body lines of a shaken block that stay visible.
const KEPT_LINES: usize = 3;
/// Characters of one kept body line.
const KEPT_LINE_CHARS: usize = 160;
/// Calls listed in a shaken tool block.
const LISTED_CALLS: usize = 40;
/// Characters of one listed call's target.
const LISTED_DETAIL_CHARS: usize = 80;

/// What of one message is left out of requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShakeMark {
    /// The tool block is replaced by a list of the calls.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tools: bool,
    /// Attached images are not sent again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub images: bool,
    /// Fenced and XML blocks of at least this many bytes are cut; zero keeps every block.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub blocks_over: u32,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

impl ShakeMark {
    /// Nothing is left out.
    #[must_use]
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// Both marks together: what either leaves out stays out.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        let blocks_over = match (self.blocks_over, other.blocks_over) {
            (0, threshold) | (threshold, 0) => threshold,
            (left, right) => left.min(right),
        };
        Self {
            tools: self.tools || other.tools,
            images: self.images || other.images,
            blocks_over,
        }
    }
}

/// A closed fenced or XML block of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The whole block, its opening and closing lines included, without the final newline.
    pub span: Range<usize>,
}

/// The lines of `text` with their byte offsets, line endings left out.
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut offset = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let start = offset;
            offset += line.len();
            (start, line.trim_end_matches(['\n', '\r']))
        })
        .collect()
}

/// The fence a line opens or closes with: its character, its length and what follows.
fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let mark = *rest.as_bytes().first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let count = rest.bytes().take_while(|byte| *byte == mark).count();
    (count >= 3).then(|| (mark, count, &rest[count..]))
}

/// The tag name of a line that is exactly one opening tag, `<name ...>`.
fn opening_tag(line: &str) -> Option<&str> {
    let inner = line.strip_prefix('<')?.strip_suffix('>')?;
    if inner.ends_with('/') || inner.contains(['<', '>']) {
        return None;
    }
    let name = inner.split(' ').next()?;
    let mut chars = name.chars();
    let starts = chars.next().is_some_and(|ch| ch.is_ascii_alphabetic());
    (starts && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-')))
        .then_some(name)
}

/// The closed fenced and XML blocks of `text`, outermost only, in order.
#[must_use]
pub fn blocks(text: &str) -> Vec<Block> {
    let lines = lines(text);
    let mut found = Vec::new();
    // What is known to have no closing line, so it is not searched for again.
    let mut open_fences: Vec<(u8, usize)> = Vec::new();
    let mut open_tags: Vec<&str> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let (start, line) = lines[at];
        let mut end = None;
        if let Some((mark, count, _)) = fence(line) {
            if !open_fences.iter().any(|(m, n)| *m == mark && *n <= count) {
                end = (at + 1..lines.len()).find(|index| {
                    fence(lines[*index].1).is_some_and(|(m, n, rest)| {
                        m == mark && n >= count && rest.trim().is_empty()
                    })
                });
                if end.is_none() {
                    open_fences.push((mark, count));
                }
            }
        } else if let Some(name) = opening_tag(line)
            && !open_tags.contains(&name)
        {
            let close = format!("</{name}>");
            let mut depth = 1usize;
            end = (at + 1..lines.len()).find(|index| {
                let line = lines[*index].1;
                if line == close {
                    depth -= 1;
                } else if opening_tag(line) == Some(name) {
                    depth += 1;
                }
                depth == 0
            });
            if end.is_none() {
                open_tags.push(name);
            }
        }
        match end {
            Some(end) => {
                let (close_start, close) = lines[end];
                found.push(Block {
                    span: start..close_start + close.len(),
                });
                at = end + 1;
            }
            None => at += 1,
        }
    }
    found
}

fn clipped(line: &str, max: usize) -> String {
    lumen_common::text::truncate_chars(line, max, "\u{2026}")
}

/// The stand-in for one block, keeping `kept` body lines, or `None` when it would not be shorter.
fn block_placeholder(block: &str, kept: usize, id: &str) -> Option<String> {
    let lines: Vec<&str> = block.lines().collect();
    let (first, last) = (lines.first()?, lines.last()?);
    let body = &lines[1..lines.len().saturating_sub(1).max(1)];
    let mut out = clipped(first, KEPT_LINE_CHARS);
    for line in body.iter().take(kept) {
        out.push('\n');
        out.push_str(&clipped(line, KEPT_LINE_CHARS));
    }
    out.push_str(&format!(
        "\n[shaken: {} characters, {} lines; read_file shake:{id}]\n{last}",
        block.chars().count(),
        lines.len(),
    ));
    (out.len() < block.len()).then_some(out)
}

/// `text` with every block of at least `min_bytes` cut, and the texts that were replaced.
#[must_use]
pub fn shake_blocks(
    text: &str,
    min_bytes: usize,
    id: &dyn Fn(&str) -> String,
) -> (String, Vec<String>) {
    cut_blocks_keeping(text, min_bytes, KEPT_LINES, id)
}

fn cut_blocks_keeping(
    text: &str,
    min_bytes: usize,
    kept: usize,
    id: &dyn Fn(&str) -> String,
) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut replaced = Vec::new();
    let mut copied = 0;
    for block in blocks(text) {
        if block.span.len() < min_bytes {
            continue;
        }
        let original = &text[block.span.clone()];
        let Some(placeholder) = block_placeholder(original, kept, &id(original)) else {
            continue;
        };
        out.push_str(&text[copied..block.span.start]);
        out.push_str(&placeholder);
        copied = block.span.end;
        replaced.push(original.to_owned());
    }
    out.push_str(&text[copied..]);
    (out, replaced)
}

/// The stand-in kept in a session for a prompt with attached files (`attached`, which starts
/// with the typed `prompt`), and the texts it replaced. Blocks of the attached files of at least
/// `min_bytes` keep none of their lines, so no file text stays behind. Blocks of the prompt
/// itself are cut from `prompt_min_bytes` on, as [`shake_blocks`] cuts them.
#[must_use]
pub fn detach_attachments(
    attached: &str,
    prompt: &str,
    prompt_min_bytes: usize,
    min_bytes: usize,
    id: &dyn Fn(&str) -> String,
) -> (String, Vec<String>) {
    let typed = if attached.starts_with(prompt) {
        prompt.len()
    } else {
        0
    };
    let (mut out, mut replaced) = shake_blocks(&attached[..typed], prompt_min_bytes, id);
    let (files, cut) = cut_blocks_keeping(&attached[typed..], min_bytes, 0, id);
    out.push_str(&files);
    replaced.extend(cut);
    (out, replaced)
}

/// The ids of the stored texts `text` names.
#[must_use]
pub fn stored_ids(text: &str) -> Vec<String> {
    text.split("read_file shake:")
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_hexdigit)
                .collect::<String>()
        })
        .filter(|id| !id.is_empty())
        .collect()
}

/// A result or argument shorter than this is left as it is.
const ROUND_RESULT_CHARS: usize = 600;
const ROUND_ARGUMENT_CHARS: usize = 2_000;

/// `rounds` with their long results and arguments replaced by stand-ins, and the texts replaced.
/// The calls themselves stay, so the model still sees what it ran.
#[must_use]
pub fn shake_rounds(
    rounds: &[ToolRound],
    id: &dyn Fn(&str) -> String,
) -> (Vec<ToolRound>, Vec<String>) {
    let mut out = rounds.to_vec();
    let mut replaced = Vec::new();
    for call in out.iter_mut().flat_map(|round| &mut round.calls) {
        shake_call(call, id, &mut replaced);
    }
    (out, replaced)
}

/// [`shake_rounds`] for the oldest calls only, until the arguments and results hold at most
/// `max_bytes`. The newest call is left as it is.
#[must_use]
pub fn cap_rounds(
    rounds: &[ToolRound],
    max_bytes: usize,
    id: &dyn Fn(&str) -> String,
) -> (Vec<ToolRound>, Vec<String>) {
    let size = |call: &ToolExchange| call.arguments.len() + call.result.len();
    let mut out = rounds.to_vec();
    let mut replaced = Vec::new();
    let mut held: usize = out.iter().flat_map(|round| &round.calls).map(size).sum();
    let calls: usize = out.iter().map(|round| round.calls.len()).sum();
    for call in out
        .iter_mut()
        .flat_map(|round| &mut round.calls)
        .take(calls.saturating_sub(1))
    {
        if held <= max_bytes {
            break;
        }
        let before = size(call);
        shake_call(call, id, &mut replaced);
        held = held.saturating_sub(before) + size(call);
    }
    (out, replaced)
}

fn shake_call(call: &mut ToolExchange, id: &dyn Fn(&str) -> String, replaced: &mut Vec<String>) {
    if call.result.len() > ROUND_RESULT_CHARS {
        let first = call.result.lines().next().unwrap_or_default();
        let short = format!(
            "{}\n[shaken: {} characters; read_file shake:{}]",
            clipped(first, KEPT_LINE_CHARS),
            call.result.chars().count(),
            id(&call.result),
        );
        replaced.push(std::mem::replace(&mut call.result, short));
    }
    if call.arguments.len() > ROUND_ARGUMENT_CHARS
        && let Ok(mut arguments) = serde_json::from_str(&call.arguments)
    {
        shake_arguments(&mut arguments, id, replaced);
        call.arguments = arguments.to_string();
    }
}

fn shake_arguments(
    value: &mut serde_json::Value,
    id: &dyn Fn(&str) -> String,
    replaced: &mut Vec<String>,
) {
    use serde_json::Value;
    match value {
        Value::String(text) if text.len() > ROUND_ARGUMENT_CHARS => {
            let note = format!(
                "[shaken: {} chars; read_file shake:{}]",
                text.chars().count(),
                id(text)
            );
            replaced.push(std::mem::replace(text, note));
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| shake_arguments(item, id, replaced)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|item| shake_arguments(item, id, replaced)),
        _ => {}
    }
}

/// Every call of one reply with its stored result: what a shaken tool block can be read back as.
/// A subagent's own steps are left out, as they are from the block itself.
#[must_use]
pub fn tool_spill_text(tools: &[ToolNote]) -> String {
    let mut out = String::new();
    for tool in tools.iter().filter(|tool| tool.parent.is_empty()) {
        out.push_str(&format!(
            "## {} {} [{}]\n{}\n\n",
            tool.name, tool.detail, tool.status, tool.result
        ));
    }
    out
}

/// The stand-in for the tool block of one reply, listing its newest calls; `""` without calls.
#[must_use]
pub fn tool_placeholder(tools: &[ToolNote], id: &str) -> String {
    let calls: Vec<&ToolNote> = tools.iter().filter(|tool| tool.parent.is_empty()).collect();
    if calls.is_empty() {
        return String::new();
    }
    let mut out =
        format!("\n\n[Tool activity from this turn (results shaken; read_file shake:{id})]\n");
    let unlisted = calls.len().saturating_sub(LISTED_CALLS);
    if unlisted > 0 {
        out.push_str(&format!("- … {unlisted} more\n"));
    }
    for tool in &calls[unlisted..] {
        let detail = tool.detail.split_whitespace().collect::<Vec<_>>().join(" ");
        let detail = if detail.is_empty() {
            detail
        } else {
            format!(" {}", clipped(&detail, LISTED_DETAIL_CHARS))
        };
        out.push_str(&format!("- {}{detail} [{}]\n", tool.name, tool.status));
    }
    out.push_str("[/Tool activity]");
    out
}

/// The line sent in place of an image.
#[must_use]
pub fn image_note(image: &MsgImage) -> String {
    let name = if image.name.is_empty() {
        "attachment"
    } else {
        &image.name
    };
    format!(
        "[shaken: image {name} ({}, {} bytes), not sent again]",
        image.media_type, image.bytes
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(_: &str) -> String {
        "0".repeat(32)
    }

    fn body(lines: usize) -> String {
        (0..lines)
            .map(|n| format!("line {n} of the body\n"))
            .collect()
    }

    #[test]
    fn closed_fences_and_tags_are_blocks_and_open_ones_are_not() {
        let text = "a\n````rs\n```\ninner\n```\n````\nb\n<log>\n<log>\nx\n</log>\n</log>\n```\nopen\n<p>\n";
        let spans: Vec<&str> = blocks(text)
            .into_iter()
            .map(|block| &text[block.span])
            .collect();
        assert_eq!(
            spans,
            [
                "````rs\n```\ninner\n```\n````",
                "<log>\n<log>\nx\n</log>\n</log>"
            ]
        );
        assert!(blocks("<a/>\n<b>x</b>\n</a>\n~~~\n```\n").is_empty());
    }

    #[test]
    fn a_long_block_keeps_its_frame_and_first_lines() {
        let text = format!("see\n```log\n{}```\nend", body(200));
        let (shaken, replaced) = shake_blocks(&text, 1_000, &id);
        assert_eq!(replaced.len(), 1);
        assert!(replaced[0].starts_with("```log\n") && replaced[0].ends_with("\n```"));
        assert!(
            shaken.starts_with("see\n```log\nline 0 of the body\n"),
            "{shaken}"
        );
        assert!(shaken.contains("line 2 of the body\n[shaken: "), "{shaken}");
        assert!(shaken.ends_with(&format!("read_file shake:{}]\n```\nend", id(""))));
        assert!(!shaken.contains("line 3 of"));
        // The same text gives the same bytes, and a short block is left alone.
        assert_eq!(shake_blocks(&text, 1_000, &id).0, shaken);
        assert_eq!(shake_blocks(&text, 100_000, &id).0, text);
    }

    #[test]
    fn detached_attachments_keep_no_line_of_a_file() {
        let prompt = format!("see\n```log\n{}```", body(100));
        let attached = format!("{prompt}\n\n[attached file @a]\n```\n{}```\n", body(100));
        let (stub, replaced) = detach_attachments(&attached, &prompt, usize::MAX, 0, &id);
        assert_eq!(replaced.len(), 1);
        assert!(stub.starts_with(&prompt), "{stub}");
        assert!(!stub[prompt.len()..].contains("line 0 of"), "{stub}");
        assert_eq!(stored_ids(&stub), [id("")]);
    }

    #[test]
    fn marks_only_grow() {
        let auto = ShakeMark {
            tools: true,
            images: false,
            blocks_over: 4_000,
        };
        let manual = ShakeMark {
            tools: false,
            images: true,
            blocks_over: 1_000,
        };
        let both = auto.union(manual);
        assert!(both.tools && both.images && both.blocks_over == 1_000);
        assert_eq!(both.union(ShakeMark::default()), both);
    }
}
