use super::*;

pub(super) fn segment_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut retry = 0usize;
    while ni < name.len() {
        if pi < pattern.len() && (pattern[pi] == '?' || pattern[pi] == name[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < pattern.len() && pattern[pi] == '*' {
            star = Some(pi);
            pi += 1;
            retry = ni;
        } else if let Some(star_at) = star {
            retry += 1;
            ni = retry;
            pi = star_at + 1;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == '*' {
        pi += 1;
    }
    pi == pattern.len()
}

pub(super) fn glob_match(segments: &[&str], path: &[&str]) -> bool {
    fn go(
        pattern: &[&str],
        path: &[&str],
        pi: usize,
        si: usize,
        memo: &mut HashMap<(usize, usize), bool>,
    ) -> bool {
        if let Some(known) = memo.get(&(pi, si)) {
            return *known;
        }
        let matched = if pi == pattern.len() {
            si == path.len()
        } else if pattern[pi] == "**" {
            go(pattern, path, pi + 1, si, memo)
                || (si < path.len() && go(pattern, path, pi, si + 1, memo))
        } else {
            si < path.len()
                && segment_matches(pattern[pi], path[si])
                && go(pattern, path, pi + 1, si + 1, memo)
        };
        memo.insert((pi, si), matched);
        matched
    }
    go(segments, path, 0, 0, &mut HashMap::new())
}

pub(super) fn glob_skips_dir(name: &str, pattern: &str) -> bool {
    name.starts_with('.') || (SKIPPED_DIRS.contains(&name) && !pattern.contains(name))
}

pub(super) struct GlobWalk<'a> {
    pub(super) base: &'a Path,
    pub(super) root: &'a Path,
    pub(super) pattern: &'a [&'a str],
    pub(super) pattern_text: &'a str,
    pub(super) allow_hidden: bool,
    pub(super) cap: usize,
    pub(super) out: Vec<String>,
}

impl GlobWalk<'_> {
    pub(super) fn visit(&mut self, dir: &Path, relative: &mut Vec<String>) {
        if self.out.len() >= self.cap {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        children.sort();
        for child in children {
            if self.out.len() >= self.cap {
                return;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if meta.is_dir() {
                if glob_skips_dir(name, self.pattern_text) {
                    continue;
                }
                relative.push(name.to_string());
                self.visit(&child, relative);
                relative.pop();
            } else if meta.is_file() {
                if name.starts_with('.') && !self.allow_hidden {
                    continue;
                }
                let mut candidate: Vec<&str> = relative.iter().map(String::as_str).collect();
                candidate.push(name);
                if glob_match(self.pattern, &candidate) {
                    let display = child
                        .strip_prefix(self.root)
                        .or_else(|_| child.strip_prefix(self.base))
                        .unwrap_or(&child)
                        .to_string_lossy()
                        .replace('\\', "/");
                    self.out.push(display);
                }
            }
        }
    }
}

pub(in crate::native) fn tool_glob(root: &Path, args: &Value, allow_outside: bool) -> ToolOutcome {
    let Some(pattern_text) = arg_str(args, "pattern").filter(|pattern| !pattern.trim().is_empty())
    else {
        return ToolOutcome::Error("glob requires a non-empty pattern".to_string());
    };
    if pattern_text.contains('\0') {
        return ToolOutcome::Error("glob pattern contains NUL byte".to_string());
    }
    let normalized = pattern_text.trim().replace('\\', "/");
    let pattern_segments: Vec<&str> = normalized
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    if pattern_segments.is_empty() {
        return ToolOutcome::Error("glob pattern is empty".to_string());
    }
    let base_arg = arg_str(args, "path")
        .filter(|path| !path.trim().is_empty())
        .unwrap_or(".");
    let base = match resolve_tool_path(root, base_arg, allow_outside) {
        Ok(path) => path,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    match fs::metadata(&base) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return ToolOutcome::Error("glob path is not a directory".to_string()),
        Err(err) => return ToolOutcome::Error(format!("glob failed: {err}")),
    }
    let max_results =
        args.get("max_results")
            .and_then(Value::as_u64)
            .map_or(GLOB_DEFAULT_RESULTS, |value| {
                usize::try_from(value)
                    .unwrap_or(GLOB_MAX_LIMIT)
                    .clamp(1, GLOB_MAX_LIMIT)
            });
    let allow_hidden = pattern_segments
        .iter()
        .any(|segment| segment.starts_with('.'));
    let mut walk = GlobWalk {
        base: &base,
        root,
        pattern: &pattern_segments,
        pattern_text: &normalized,
        allow_hidden,
        cap: max_results.saturating_add(1),
        out: Vec::new(),
    };
    walk.visit(&base, &mut Vec::new());
    if walk.out.is_empty() {
        return ToolOutcome::Done("(no matches)".to_string());
    }
    let mut text = walk
        .out
        .iter()
        .take(max_results)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    if walk.out.len() > max_results {
        text.push_str("\n… [more matches truncated]");
    }
    ToolOutcome::Done(truncate_bytes(&text, LIST_LIMIT))
}
