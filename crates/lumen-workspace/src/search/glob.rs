//! Include/exclude glob patterns a user types.
//!
//! Patterns are compiled to the editor's regular expressions, so no glob crate is needed and the
//! matcher behaves the same on every platform.

use lumen_editor::search::Regex;

/// Most brace alternatives a single pattern may expand to.
const MAX_BRACE_EXPANSIONS: usize = 64;

#[derive(Clone, Debug)]
struct Rule {
    regex: Regex,
    negated: bool,
    /// Pattern without a slash matches a basename at any depth.
    basename: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct GlobSet {
    rules: Vec<Rule>,
    /// Default result before any rule matches.
    default: bool,
}

impl GlobSet {
    /// User include/exclude fields: comma-separated globs, `!` negates, braces and classes work.
    pub(crate) fn from_user(patterns: &str, default: bool) -> Self {
        let mut rules = Vec::new();
        for token in split_patterns(patterns) {
            let (negated, rest) = match token.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, token.as_str()),
            };
            for expanded in expand_user_glob(rest) {
                if let Some(regex) = compile_glob(&expanded) {
                    rules.push(Rule {
                        regex,
                        negated,
                        basename: !expanded.contains('/'),
                    });
                }
            }
        }
        Self { rules, default }
    }

    /// True when `path` is selected (include set) or ignored (exclude set).
    pub(crate) fn matches(&self, path: &str) -> bool {
        let mut result = self.default;
        for rule in &self.rules {
            if rule.matches(path) {
                result = !rule.negated;
            }
        }
        result
    }

    /// True when the set has rules that can change the default.
    pub(crate) fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// True when any of `patterns` selects `path` (a `/`-separated path relative to the repository).
pub(crate) fn matches_any(patterns: &[String], path: &str) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let set = GlobSet::from_user(&patterns.join(","), false);
    !set.is_empty() && set.matches(path)
}

impl Rule {
    fn matches(&self, path: &str) -> bool {
        let text = if self.basename {
            path.rsplit('/').next().unwrap_or(path)
        } else {
            path
        };
        full_match(&self.regex, text)
    }
}

fn full_match(regex: &Regex, text: &str) -> bool {
    matches!(regex.find_at(text, 0), Some(found) if found.start == 0 && found.end == text.len())
}

/// Split a comma-separated pattern list, keeping commas inside braces, classes and escapes.
pub(crate) fn split_patterns(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut brace = 0usize;
    let mut in_class = false;
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            current.push('\\');
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '[' if !in_class => {
                in_class = true;
                current.push(ch);
            }
            ']' if in_class => {
                in_class = false;
                current.push(ch);
            }
            '{' if !in_class => {
                brace += 1;
                current.push(ch);
            }
            '}' if !in_class => {
                brace = brace.saturating_sub(1);
                current.push(ch);
            }
            ',' if !in_class && brace == 0 => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_owned());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if escaped {
        current.push('\\');
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    out
}

/// Expand a user glob: folder names also select their contents; a trailing `/` selects only them.
pub(crate) fn expand_user_glob(raw: &str) -> Vec<String> {
    let negation = if raw.starts_with('!') { "!" } else { "" };
    let rest = raw.strip_prefix('!').unwrap_or(raw);
    let trailing_slash = rest.ends_with('/');
    let trimmed = rest.trim_end_matches('/');
    if trimmed.is_empty() {
        return Vec::new();
    }
    let rooted = if let Some(stripped) = trimmed.strip_prefix("./") {
        format!("/{}", stripped.trim_start_matches('/'))
    } else {
        trimmed.to_owned()
    };
    let pattern = if rooted.contains('/') {
        rooted.trim_start_matches('/').to_owned()
    } else {
        format!("**/{rooted}")
    };
    if trailing_slash {
        vec![format!("{negation}{pattern}/**")]
    } else {
        vec![
            format!("{negation}{pattern}"),
            format!("{negation}{pattern}/**"),
        ]
    }
}

/// Translate a glob (gitignore style, no negation) into a regex string; `None` when empty.
fn glob_to_regex(pattern: &str) -> String {
    let mut out = String::from("^");
    let chars: Vec<char> = pattern.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        match ch {
            '*' => {
                if index + 1 < chars.len() && chars[index + 1] == '*' {
                    index += 2;
                    if index < chars.len() && chars[index] == '/' {
                        out.push_str("(?:.*/)?");
                        index += 1;
                    } else {
                        out.push_str(".*");
                    }
                    continue;
                }
                out.push_str("[^/]*");
            }
            '?' => out.push_str("[^/]"),
            '[' => {
                let start = index;
                index += 1;
                let mut class = String::from("[");
                if index < chars.len() && (chars[index] == '!' || chars[index] == '^') {
                    class.push('^');
                    index += 1;
                }
                if index < chars.len() && chars[index] == ']' {
                    class.push_str("\\]");
                    index += 1;
                }
                let mut closed = false;
                while index < chars.len() {
                    let c = chars[index];
                    if c == ']' {
                        closed = true;
                        break;
                    }
                    if c == '\\' {
                        class.push_str("\\\\");
                    } else {
                        class.push(c);
                    }
                    index += 1;
                }
                if closed {
                    class.push(']');
                    out.push_str(&class);
                } else {
                    out.push_str("\\[");
                    index = start + 1;
                }
            }
            '\\' => {
                index += 1;
                if index < chars.len() {
                    out.push_str(&regex_escape_char(chars[index]));
                } else {
                    out.push_str("\\\\");
                }
            }
            '{' => {
                if let Some((end, inner)) = brace_group(&chars, index) {
                    out.push_str("(?:");
                    let alts = split_alternatives(&inner);
                    for (i, alt) in alts.iter().enumerate() {
                        if i > 0 {
                            out.push('|');
                        }
                        let rendered = glob_to_regex(alt);
                        out.push_str(rendered.trim_start_matches('^').trim_end_matches('$'));
                    }
                    out.push(')');
                    index = end + 1;
                    continue;
                }
                out.push_str("\\{");
            }
            other => out.push_str(&regex_escape_char(other)),
        }
        index += 1;
    }
    out.push('$');
    out
}

fn brace_group(chars: &[char], open: usize) -> Option<(usize, String)> {
    let mut depth = 0usize;
    let mut inner = String::new();
    for (offset, &ch) in chars.iter().enumerate().skip(open) {
        match ch {
            '{' => {
                depth += 1;
                if depth > 1 {
                    inner.push(ch);
                }
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((offset, inner));
                }
                inner.push(ch);
            }
            _ => inner.push(ch),
        }
    }
    None
}

fn split_alternatives(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for ch in inner.chars() {
        match ch {
            '{' => {
                depth += 1;
                current.push(ch);
            }
            '}' => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    out.push(current);
    if out.len() > MAX_BRACE_EXPANSIONS {
        out.truncate(MAX_BRACE_EXPANSIONS);
    }
    out
}

fn compile_glob(pattern: &str) -> Option<Regex> {
    if pattern.is_empty() {
        return None;
    }
    Regex::new(&glob_to_regex(pattern), false).ok()
}

fn regex_escape_char(ch: char) -> String {
    if "\\.^$|?*+()[]{}".contains(ch) {
        format!("\\{ch}")
    } else {
        ch.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_globs_split_braces_and_classes() {
        assert_eq!(
            split_patterns("*.ts, src/{a,b}.rs, [x,y].md"),
            vec!["*.ts", "src/{a,b}.rs", "[x,y].md"]
        );
        let include = GlobSet::from_user("*.{rs,md}, !target/**", false);
        assert!(include.matches("src/lib.rs"));
        assert!(include.matches("docs/readme.md"));
        assert!(!include.matches("src/lib.txt"));
    }

    #[test]
    fn folder_globs_include_children_and_negation_releases_files() {
        let include = GlobSet::from_user("src, !src/gen/**", false);
        assert!(include.matches("src/main.rs"));
        assert!(!include.matches("src/gen/out.rs"));
        assert!(!include.matches("tests/a.rs"));
    }

    #[test]
    fn exclude_globs_match_basenames_and_directories() {
        let exclude = GlobSet::from_user("*.min.js, dist/", false);
        assert!(exclude.matches("web/app.min.js"));
        assert!(exclude.matches("dist/bundle.js"));
        assert!(!exclude.matches("src/app.js"));
    }
}
