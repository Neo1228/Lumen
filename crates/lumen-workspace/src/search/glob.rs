//! Include/exclude glob patterns and `.gitignore` rules for the in-tree walker.
//!
//! Patterns are compiled to the workspace's own regex engine, so no glob crate is needed and the
//! matcher behaves the same on every platform.

use lumen_editor::search::Regex;

/// Most brace alternatives a single pattern may expand to.
const MAX_BRACE_EXPANSIONS: usize = 64;

#[derive(Clone, Debug)]
struct Rule {
    regex: Regex,
    negated: bool,
    /// Matches only directory paths (`.gitignore` trailing slash).
    dir_only: bool,
    /// Path relative to the rule's base directory (`/` separated, no leading slash) for gitignore.
    base: String,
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
                if let Some(regex) = compile_glob(&expanded, true) {
                    rules.push(Rule {
                        regex,
                        negated,
                        dir_only: false,
                        base: String::new(),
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
            if rule.matches_root(path) {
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
    fn matches_root(&self, path: &str) -> bool {
        if self.base.is_empty() {
            if self.basename {
                let name = path.rsplit('/').next().unwrap_or(path);
                return full_match(&self.regex, name);
            }
            return full_match(&self.regex, path);
        }
        let Some(relative) = path.strip_prefix(&self.base) else {
            return false;
        };
        let relative = relative.strip_prefix('/').unwrap_or(relative);
        if relative.is_empty() {
            return false;
        }
        if self.basename {
            let name = relative.rsplit('/').next().unwrap_or(relative);
            return full_match(&self.regex, name);
        }
        full_match(&self.regex, relative)
    }
}

fn full_match(regex: &Regex, text: &str) -> bool {
    matches!(regex.find_at(text, 0), Ok(Some(found)) if found.start == 0 && found.end == text.len())
}

/// One gitignore file with its directory (empty for the workspace root).
#[derive(Clone, Debug, Default)]
pub(crate) struct IgnoreRules {
    rules: Vec<Rule>,
}

impl IgnoreRules {
    pub(crate) fn parse(content: &str, base: &str) -> Self {
        let mut rules = Vec::new();
        for raw in content.lines() {
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let mut pat = line.trim_end().to_owned();
            if pat.is_empty() {
                continue;
            }
            let negated = pat.starts_with('!');
            if negated {
                pat.remove(0);
            }
            let dir_only = pat.ends_with('/');
            if dir_only {
                pat.pop();
            }
            let anchored = pat.starts_with('/');
            if anchored {
                pat.remove(0);
            }
            if pat.is_empty() {
                continue;
            }
            let basename = !pat.contains('/');
            let normalized = normalize_glob(&pat);
            let Some(regex) = compile_glob(&normalized, anchored || !basename) else {
                continue;
            };
            rules.push(Rule {
                regex,
                negated,
                dir_only,
                base: base.to_owned(),
                basename: basename && !anchored,
            });
        }
        Self { rules }
    }

    pub(crate) fn extend(&mut self, other: Self) {
        self.rules.extend(other.rules);
    }

    /// Whether `path` (relative to the root) is ignored; `is_dir` matters for trailing-slash rules.
    pub(crate) fn ignored(&self, path: &str, is_dir: bool) -> bool {
        let mut ignored = false;
        for rule in &self.rules {
            if rule.dir_only && !is_dir {
                // A trailing-slash rule also hides everything under the directory, which the
                // walker prunes when it visits the directory itself.
                continue;
            }
            if rule.matches_root(path) {
                ignored = !rule.negated;
            }
        }
        ignored
    }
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

fn normalize_glob(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut prev_slash = false;
    for ch in pattern.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
            }
            prev_slash = true;
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    out
}

fn compile_glob(pattern: &str, anchored: bool) -> Option<Regex> {
    if pattern.is_empty() {
        return None;
    }
    let body = glob_to_regex(pattern);
    let rendered = if anchored || pattern.contains('/') {
        body
    } else {
        body.replacen('^', "^(?:.*/)?", 1)
    };
    Regex::new(&rendered, false).ok()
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

    #[test]
    fn gitignore_rules_respect_base_negation_and_dir_only() {
        let root = IgnoreRules::parse("*.log\n!keep.log\nbuild/\n", "");
        assert!(root.ignored("a.log", false));
        assert!(!root.ignored("keep.log", false));
        assert!(root.ignored("build", true));
        assert!(
            !root.ignored("build", false),
            "dir-only rule skips files directly"
        );
        let nested = IgnoreRules::parse("/local.txt\n*.tmp\n", "src");
        assert!(nested.ignored("src/local.txt", false));
        assert!(!nested.ignored("local.txt", false));
        assert!(nested.ignored("src/x.tmp", false));
    }
}
