use super::*;

/// Mention tokens in composer text: byte ranges of `@path` (an `@` at start or after whitespace,
/// followed by at least one path character up to whitespace or wrapping punctuation).
#[must_use]
pub fn mention_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut token: Option<usize> = None;
    for (at, ch) in text.char_indices() {
        if let Some(start) = token
            && (ch.is_whitespace() || matches!(ch, '`' | ')' | ']' | '}' | ',' | ';' | '"' | '\''))
        {
            spans.push((start, at));
            token = None;
        }
        if token.is_none() && ch == '@' {
            let preceded_ok = at == 0
                || text[..at].chars().next_back().is_some_and(|prev| {
                    prev.is_whitespace() || matches!(prev, '`' | '(' | '[' | '{')
                });
            if preceded_ok {
                token = Some(at);
            }
        }
    }
    if let Some(start) = token {
        spans.push((start, text.len()));
    }
    // A bare `@` (or `@` before wrapping punctuation) is text, not a chip, unless it has a body.
    spans.retain(|&(start, end)| {
        let body = &text[start + 1..end];
        !body.is_empty()
            && body
                .chars()
                .next()
                .is_some_and(|ch| !matches!(ch, ')' | ']' | '}' | ',' | ';' | ':' | '"' | '\''))
    });
    spans
}

pub(super) fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn fold_into(ch: char, out: &mut Vec<char>) {
    if matches!(ch, 'ß' | 'ẞ') {
        out.push('s');
        out.push('s');
    } else {
        out.extend(ch.to_lowercase());
    }
}

pub(super) fn percent_decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(value)) => {
                out.push(value);
                index += 3;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl State {
    /// Open a link from chat markdown: web URLs go to the browser; `file://`, plain paths and
    /// `path:line` / `path#Lline` open in the viewer at that line. Other schemes are refused.
    pub fn open_chat_link(&mut self, raw: &str) {
        let target = raw.trim();
        if target.is_empty() {
            return;
        }
        let lower = target.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            // In a remote chat `localhost` is the host the agent runs on.
            let origin = self.active_remote_chat().map(|chat| chat.host.clone());
            self.set_remote_link_origin(origin);
            let opened = self.open_web_link(target, self.transcript.chat_extras.link_opener, false);
            if self.preview.browser_ui.link_ask.is_some() {
                // The "Ask each time" dialog is open; its answer reports the result.
                return;
            }
            self.status = StatusMessage::from(if opened {
                lumen_i18n::tr_args(
                    "state.msg.opened_target",
                    &[(
                        "target",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&target)),
                    )],
                )
            } else {
                lumen_i18n::tr_args(
                    "state.msg.could_not_open_target",
                    &[(
                        "target",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&target)),
                    )],
                )
            });
            return;
        }
        if let Some(path) = target.strip_prefix("file://") {
            let path = path.strip_prefix("localhost").unwrap_or(path);
            if path.starts_with('/') {
                self.open_file(crate::util::local_url_path(&percent_decode(path)));
            } else {
                self.status = StatusMessage::error(lumen_i18n::tr(
                    "state.msg.not_opening_a_file_link_to_another_host",
                ));
            }
            return;
        }
        if self.looks_like_link_path(target) {
            self.open_file(target);
            return;
        }
        let scheme = target.split(':').next().unwrap_or("");
        self.status = StatusMessage::error(lumen_i18n::tr_args(
            "state.msg.not_opening_scheme_links_from_chat_open_web_pages_and_wo_94a38b0",
            &[(
                "scheme",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&scheme)),
            )],
        ));
    }

    pub(super) fn looks_like_link_path(&self, target: &str) -> bool {
        if target.contains("://") {
            return false;
        }
        if Path::new(target).is_absolute() {
            return true;
        }
        // `src/lib.rs:12`, `src/lib.rs#L12`, `src/lib.rs:12:4` or any existing relative path.
        let base = target
            .split_once('#')
            .map_or(target, |(path, _)| path)
            .split(':')
            .next()
            .unwrap_or(target);
        if base.is_empty() {
            return false;
        }
        let candidate = self.ws.cwd.join(base);
        candidate.exists()
            || base.contains('/')
            || base.rsplit_once('.').is_some_and(|(_, ext)| {
                !ext.is_empty() && ext.chars().all(|ch| ch.is_ascii_alphanumeric())
            })
    }
}
