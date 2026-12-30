//! The one secret scanner. Pattern based and linear, no regular-expression dependency.
//!
//! [`find`] reports rule, line and byte range in two tiers. [`Tier::Certain`] is a shape that is a
//! credential by itself (a provider key prefix, a private key block, a webhook address holding its
//! secret). [`Tier::Possible`] is a guess from context (`name = value`, `Bearer`, URL password).
//!
//! Callers that must hide credentials use [`redact_certain`]. Gates that stop code from leaving use
//! [`scan_patch`] and [`scan_text`], which also let placeholders and `gitleaks:allow` lines pass.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

mod loose;
mod possible;

pub use loose::redact_loose;

/// Rule id of a private key block; redactors replace the whole block for it.
pub const PRIVATE_KEY: &str = "private-key";
/// Rule id of an `http(s)://user:password@host` address.
pub const URL_PASSWORD: &str = "url-password";
/// Rule id of `Bearer <token>` and `Basic <token>`.
pub const AUTH_SCHEME: &str = "authorization";
/// Rule id of a secret-named assignment.
pub const ASSIGNMENT: &str = "secret-assignment";

/// The comment that lets one line through the gates.
const ALLOW_MARK: &str = "gitleaks:allow";

/// How sure a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// A credential by its shape: gates stop on it.
    Certain,
    /// A credential by its surroundings: gates only warn.
    Possible,
}

/// One secret in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static str,
    pub tier: Tier,
    /// 1-based line of the first byte.
    pub line: usize,
    /// Byte range of the secret itself, not of its name or prefix context. A private key block
    /// spans from its `BEGIN` line through the end of its `END` line.
    pub range: Range<usize>,
}

/// Every finding of `text`, ordered by position. A possible finding may overlap a certain one.
#[must_use]
pub fn find(text: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut lines = Lines {
        text,
        at: 0,
        line: 0,
    };
    while let Some((start, line)) = lines.next() {
        let content = line.trim_end_matches(['\n', '\r']);
        if let Some(end) = private_key_block(text, start, content) {
            found.push(Finding {
                rule: PRIVATE_KEY,
                tier: Tier::Certain,
                line: lines.line,
                range: start..end,
            });
            lines.skip_to(end);
            continue;
        }
        let first = found.len();
        certain_in_line(content, |rule, range| {
            found.push(Finding {
                rule,
                tier: Tier::Certain,
                line: lines.line,
                range: start + range.start..start + range.end,
            });
        });
        possible::in_line(content, |rule, range| {
            found.push(Finding {
                rule,
                tier: Tier::Possible,
                line: lines.line,
                range: start + range.start..start + range.end,
            });
        });
        found[first..].sort_by_key(|f| (f.range.start, f.range.end));
    }
    found
}

/// `text` with every certain finding replaced by `mask` (a private key block by `mask` and its line
/// ending). Possible findings stay.
#[must_use]
pub fn redact_certain<'a>(text: &'a str, mask: &str) -> Cow<'a, str> {
    let mut spans = find(text)
        .into_iter()
        .filter(|f| f.tier == Tier::Certain)
        .peekable();
    if spans.peek().is_none() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for finding in spans {
        if finding.range.end <= done {
            continue;
        }
        out.push_str(&text[done..finding.range.start.max(done)]);
        out.push_str(mask);
        if finding.rule == PRIVATE_KEY && text[..finding.range.end].ends_with('\n') {
            out.push('\n');
        }
        done = finding.range.end;
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// A value that stands for a secret and is none: documentation and templates.
#[must_use]
pub fn is_placeholder(secret: &str) -> bool {
    let value = secret.trim_matches(['"', '\'', ' ']);
    if value.starts_with(['<', '$', '{', '%', '[', '…', '*']) {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    const MARKS: [&str; 10] = [
        // The marker AWS puts in its documentation keys.
        concat!("exam", "ple"),
        "xxxx",
        "changeme",
        "change_me",
        "placeholder",
        "your_",
        "your-",
        "dummy",
        "redacted",
        "****",
    ];
    if MARKS.iter().any(|mark| lower.contains(mark))
        || value.ends_with('…')
        || value.ends_with("...")
    {
        return true;
    }
    // `00000000…`, `aaaaaaaa…` after whatever prefix.
    let tail = lower.rsplit(['_', '-']).next().unwrap_or(&lower);
    tail.len() >= 8 && tail.bytes().all(|b| Some(b) == tail.bytes().next())
}

/// A finding a gate reports. It never holds the secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leak {
    /// Repository path, or what the text is (a commit message, a title).
    pub path: String,
    /// 1-based line in the new file, or in the text.
    pub line: usize,
    pub rule: &'static str,
    pub tier: Tier,
    /// Hash of the secret, to tell an accepted finding from a new one.
    fingerprint: u64,
}

impl Leak {
    /// The same secret in the same file, whatever line it moved to.
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        self.fingerprint == other.fingerprint && self.path == other.path && self.rule == other.rule
    }

    /// `path:line (rule)`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{}:{} ({})", self.path, self.line, self.rule)
    }
}

/// Findings of `text` that a gate reports, under the name `path`, counting lines from `first_line`.
pub fn scan_text(path: &str, first_line: usize, text: &str, out: &mut Vec<Leak>) {
    let findings = find(text);
    // Certain ranges in order, to drop the guesses that overlap one.
    let certain: Vec<&Range<usize>> = findings
        .iter()
        .filter(|f| f.tier == Tier::Certain)
        .map(|f| &f.range)
        .collect();
    // The line of the last finding and whether it is allowed: one line can hold thousands.
    let mut line = (0, false);
    for finding in &findings {
        if finding.line != line.0 {
            let start = text[..finding.range.start]
                .rfind('\n')
                .map_or(0, |at| at + 1);
            let end = text[finding.range.start..]
                .find('\n')
                .map_or(text.len(), |at| finding.range.start + at);
            line = (finding.line, text[start..end].contains(ALLOW_MARK));
        }
        let shadowed = finding.tier == Tier::Possible && {
            let before = certain.partition_point(|range| range.start < finding.range.end);
            before > 0 && certain[before - 1].end > finding.range.start
        };
        let secret = &text[finding.range.clone()];
        if line.1 || shadowed || (finding.rule != PRIVATE_KEY && is_placeholder(secret)) {
            continue;
        }
        let mut hasher = DefaultHasher::new();
        secret.hash(&mut hasher);
        out.push(Leak {
            path: path.to_owned(),
            line: first_line + finding.line - 1,
            rule: finding.rule,
            tier: finding.tier,
            fingerprint: hasher.finish(),
        });
    }
}

/// Findings in the added lines of a unified diff (`git diff`, `git log -p`), whatever its context.
///
/// Consecutive added lines are scanned as one text, so a private key block is one finding.
#[must_use]
pub fn scan_patch(patch: &str) -> Vec<Leak> {
    let mut out = Vec::new();
    let mut path = String::new();
    let mut next_line = 1;
    let mut block = String::new();
    let mut block_line = 1;
    // Lines of the current hunk still to come, old and new: inside it `+++` is content.
    let mut left = (0usize, 0usize);
    let flush = |path: &str, line: usize, block: &mut String, out: &mut Vec<Leak>| {
        if !block.is_empty() {
            scan_text(path, line, block, out);
            block.clear();
        }
    };
    for line in patch.split_inclusive('\n') {
        if left != (0, 0) {
            match line.as_bytes().first() {
                Some(b'+') => {
                    if block.is_empty() {
                        block_line = next_line;
                    }
                    block.push_str(&line[1..]);
                    next_line += 1;
                    left.1 = left.1.saturating_sub(1);
                    continue;
                }
                Some(b'-') => {
                    left.0 = left.0.saturating_sub(1);
                    continue;
                }
                Some(b'\\') => continue,
                Some(b' ' | b'\n' | b'\r') => {
                    flush(&path, block_line, &mut block, &mut out);
                    next_line += 1;
                    left = (left.0.saturating_sub(1), left.1.saturating_sub(1));
                    continue;
                }
                _ => left = (0, 0),
            }
        }
        flush(&path, block_line, &mut block, &mut out);
        if let Some(name) = line.strip_prefix("+++ ") {
            let name = name.trim_end().trim_matches('"');
            path = name.strip_prefix("b/").unwrap_or(name).to_owned();
        } else if let Some((old, new_start, new)) = hunk_header(line) {
            left = (old, new);
            next_line = new_start;
        }
    }
    flush(&path, block_line, &mut block, &mut out);
    out
}

/// `@@ -a[,b] +c[,d] @@`: old line count, first new line, new line count.
fn hunk_header(line: &str) -> Option<(usize, usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let pair = |text: &str| match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1usize)),
    };
    let (_, old_count): (usize, usize) = pair(old)?;
    let (new_start, new_count) = pair(new)?;
    Some((old_count, new_start, new_count))
}

struct Lines<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn next(&mut self) -> Option<(usize, &'a str)> {
        let rest = self.text.get(self.at..).filter(|rest| !rest.is_empty())?;
        let len = rest.find('\n').map_or(rest.len(), |at| at + 1);
        let start = self.at;
        self.at += len;
        self.line += 1;
        Some((start, &rest[..len]))
    }

    /// Continue at byte `end`, keeping the line count.
    fn skip_to(&mut self, end: usize) {
        if let Some(skipped) = self.text.get(self.at..end) {
            self.line += skipped.matches('\n').count();
            self.at = end;
        }
    }
}

fn is_base64_run(text: &str, min: usize) -> bool {
    text.bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        .count()
        >= min
}

/// End of the private key block that starts on the line at `start`, when one does.
fn private_key_block(text: &str, start: usize, line: &str) -> Option<usize> {
    let at = line.find("-----BEGIN ")?;
    let marker = &line[at + 11..];
    let header_end = marker.find("PRIVATE KEY")?;
    let after = marker[header_end..].find("-----")? + header_end + 5;
    // At the start of a line (also behind a diff or quote mark) this is a key file. Inside a line
    // (a JSON value, a string literal) it is one only when key material follows, so code that
    // names the marker is not a finding.
    let whole_line = line[..at]
        .trim_matches([' ', '\t', '+', '-', '>'])
        .is_empty();
    if !whole_line
        && !is_base64_run(
            marker[after..].trim_start_matches(['\\', 'n', 'r', ' ']),
            32,
        )
    {
        return None;
    }
    let body = &text[start..];
    let end = body[at + 11 + after..]
        .find("-----END ")
        .map(|found| at + 11 + after + found);
    Some(match end {
        Some(end) => start + body[end..].find('\n').map_or(body.len(), |nl| end + nl + 1),
        // A whole-line key without its end runs to the end of the text.
        None if whole_line => text.len(),
        None => start + line.len(),
    })
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

fn run_len(text: &str, keep: impl Fn(u8) -> bool) -> usize {
    text.bytes().take_while(|b| keep(*b)).count()
}

/// Prefix, shortest tail and rule of a provider key.
const PREFIXES: [(&str, usize, &str); 20] = [
    ("sk-ant-", 16, "anthropic-key"),
    ("sk-proj-", 16, "openai-key"),
    ("sk-", 16, "api-secret-key"),
    ("sk_live_", 16, "stripe-key"),
    ("rk_live_", 16, "stripe-key"),
    ("ghp_", 20, "github-token"),
    ("gho_", 20, "github-token"),
    ("ghu_", 20, "github-token"),
    ("ghs_", 20, "github-token"),
    ("ghr_", 20, "github-token"),
    ("github_pat_", 20, "github-token"),
    ("glpat-", 20, "gitlab-token"),
    ("npm_", 30, "npm-token"),
    ("hf_", 30, "huggingface-token"),
    ("xoxb-", 10, "slack-token"),
    ("xoxa-", 10, "slack-token"),
    ("xoxp-", 10, "slack-token"),
    ("xoxr-", 10, "slack-token"),
    ("xapp-", 10, "slack-token"),
    ("AIza", 30, "google-api-key"),
];

/// The provider key starting at byte `i`: its end and rule, or with no rule the end of a run
/// that holds none, so that one long line is read once.
fn prefixed_key(line: &str, i: usize) -> Option<(usize, Option<&'static str>)> {
    let rest = &line[i..];
    if rest.starts_with("AKIA") || rest.starts_with("ASIA") {
        let n = run_len(rest, |b| b.is_ascii_uppercase() || b.is_ascii_digit());
        return (n == 20).then_some((i + n, Some("aws-access-key")));
    }
    if rest.starts_with("eyJ") {
        return Some(match jwt(rest) {
            Some(n) => (i + n, Some("jwt")),
            // A later `eyJ` in the same header run would fail the same way.
            None => (i + run_len(rest, is_key_char), None),
        });
    }
    for (prefix, min_tail, rule) in PREFIXES {
        let Some(tail) = rest.strip_prefix(prefix) else {
            continue;
        };
        let n = run_len(tail, is_key_char);
        // A bare `sk-` run of lowercase words is a CSS class or a slug, not a key.
        let worded = prefix == "sk-"
            && !tail.as_bytes()[..n]
                .iter()
                .any(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
        let end = i + prefix.len() + n;
        return (n >= min_tail).then_some((end, (!worded).then_some(rule)));
    }
    None
}

/// Length of a three-part JSON web token.
fn jwt(text: &str) -> Option<usize> {
    let head = run_len(text, is_key_char);
    let claims_at = head + usize::from(text.as_bytes().get(head) == Some(&b'.'));
    if claims_at == head || head < 10 || !text[claims_at..].starts_with("eyJ") {
        return None;
    }
    let claims = run_len(&text[claims_at..], is_key_char);
    let sig_at = claims_at + claims + 1;
    if claims < 10 || text.as_bytes().get(sig_at - 1) != Some(&b'.') {
        return None;
    }
    let sig = run_len(&text[sig_at..], is_key_char);
    (sig >= 10).then_some(sig_at + sig)
}

/// Webhook hosts and paths: what follows the marker is the secret.
const WEBHOOKS: [&str; 6] = [
    "hooks.slack.com/services/",
    "discord.com/api/webhooks/",
    "discordapp.com/api/webhooks/",
    "open.feishu.cn/open-apis/bot/v2/hook/",
    "open.larksuite.com/open-apis/bot/v2/hook/",
    ".webhook.office.com/webhookb2/",
];

fn certain_in_line(line: &str, mut report: impl FnMut(&'static str, Range<usize>)) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // A key starts a word; `task-…` holds no `sk-` key. `\n` and `%3D` also start one.
        let boundary = i == 0
            || !bytes[i - 1].is_ascii_alphanumeric()
            || (i >= 2 && bytes[i - 2] == b'\\' && matches!(bytes[i - 1], b'n' | b't' | b'r'))
            || (i >= 3 && bytes[i - 3] == b'%');
        if boundary
            && matches!(
                bytes[i],
                b's' | b'r' | b'g' | b'n' | b'h' | b'x' | b'A' | b'e'
            )
            && let Some((end, rule)) = prefixed_key(line, i)
        {
            if let Some(rule) = rule {
                report(rule, i..end);
            }
            i = end;
            continue;
        }
        i += 1;
    }
    if line.contains("hook") {
        for marker in WEBHOOKS {
            for (at, _) in line.match_indices(marker) {
                let start = at + marker.len();
                let n = run_len(&line[start..], |b| {
                    is_key_char(b) || matches!(b, b'/' | b'@' | b'.' | b'%')
                });
                if n >= 20 {
                    report("webhook-url", start..start + n);
                }
            }
        }
    }
    // Telegram bot tokens: `<bot id>:<35 characters>`.
    for (colon, _) in line.match_indices(':') {
        let digits = bytes[..colon]
            .iter()
            .rev()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if (8..=10).contains(&digits)
            && line[colon + 1..].starts_with("AA")
            && run_len(&line[colon + 1..], is_key_char) == 35
        {
            report("telegram-bot-token", colon - digits..colon + 36);
        }
    }
}

#[cfg(test)]
mod tests;
