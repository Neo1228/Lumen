use super::*;

/// Search a directory with the workspace search engine (`.gitignore` aware, ripgrep when
/// installed), the same one the Search panel uses. The bool says matches were left out.
pub(super) fn search_tree(
    root: &Path,
    dir: &Path,
    options: &SearchOptions,
) -> Result<(Vec<String>, bool), String> {
    let prefix = dir.strip_prefix(root).unwrap_or(dir);
    let cancel = super::super::cancel::current().unwrap_or_default();
    let mut found = Vec::new();
    let done = run_search(dir, options, SearchBackend::Auto, &cancel, &mut |event| {
        if let SearchEvent::Matches { path, matches } = event {
            let shown = prefix.join(&path).to_string_lossy().replace('\\', "/");
            found.extend(matches.into_iter().map(|hit| {
                let text = truncate_chars(hit.line_content.trim(), MAX_SEARCH_LINE_CHARS);
                (shown.clone(), hit.line, text)
            }));
        }
    });
    if let Some(error) = done.error {
        return Err(error);
    }
    found.sort();
    // One output line per file line, however often the query occurs in it.
    found.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let lines = found
        .into_iter()
        .map(|(path, line, text)| format!("{path}:{line}: {text}"))
        .collect();
    Ok((lines, done.truncated))
}

/// Search one file; the bool says matches were left out.
pub(super) fn search_file_contents(
    root: &Path,
    path: &Path,
    pattern: &LinePattern,
    max_results: usize,
    allow_outside: bool,
) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    // `symlink_metadata`: a link inside the workspace may point anywhere (`~/.ssh`, `/etc`); never follow it.
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (out, false);
    };
    if meta.file_type().is_symlink() {
        return (out, false);
    }
    if !meta.is_file()
        || meta.len() > MAX_SEARCH_FILE_BYTES
        || (!allow_outside && is_secret_path(path))
    {
        return (out, false);
    }
    let Ok(bytes) = fs::read(path) else {
        return (out, false);
    };
    let Some((text, _)) = marked_text(&bytes) else {
        return (out, false);
    };
    let relative = path
        .strip_prefix(root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned());
    for (line_index, line) in text.lines().enumerate() {
        if !pattern.is_match(line) {
            continue;
        }
        if out.len() >= max_results {
            return (out, true);
        }
        out.push(format!(
            "{relative}:{}: {}",
            line_index + 1,
            truncate_chars(line.trim(), MAX_SEARCH_LINE_CHARS)
        ));
    }
    (out, false)
}

pub(in crate::native) fn tool_search_files(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> ToolOutcome {
    let Some(query) = arg_str(args, "query").filter(|q| !q.trim().is_empty()) else {
        return ToolOutcome::Error("search_files requires a non-empty query".to_string());
    };
    let target_arg = arg_str(args, "path")
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(".");
    let target = match resolve_tool_path(root, target_arg, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let ignore_case = args
        .get("ignore_case")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if args.get("ranked").and_then(Value::as_bool) == Some(true) {
        return ranked_files(root, &target, query, args);
    }
    let max_results = args
        .get("max_results")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, MAX_SEARCH_RESULTS as u64) as usize;
    let literal = args
        .get("literal")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut options = SearchOptions::new(query);
    options.use_regex = !literal;
    options.case_sensitive = !ignore_case;
    options.max_results = max_results;
    options.exclude_pattern = SKIPPED_DIRS.join(",");
    let invalid = |error: String| {
        ToolOutcome::Error(if literal {
            error
        } else {
            format!("invalid regex: {error} (literal=true searches the text as written)")
        })
    };
    let pattern = match LinePattern::new(&options) {
        Ok(pattern) => pattern,
        Err(error) => return invalid(error),
    };
    let (matches, truncated) = if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir()) {
        match search_tree(root, &target, &options) {
            Ok(found) => found,
            Err(error) => return invalid(error),
        }
    } else {
        search_file_contents(root, &target, &pattern, max_results, allow_outside)
    };
    if matches.is_empty() {
        return ToolOutcome::Done("(no matches)".to_string());
    }
    let mut text = matches.join("\n");
    if truncated {
        text.push_str("\n… [more matches truncated]");
    }
    ToolOutcome::Done(truncate_bytes(&text, LIST_LIMIT))
}

/// Files under `target` by how well they match the words of `query`, each with its best line.
fn ranked_files(root: &Path, target: &Path, query: &str, args: &Value) -> ToolOutcome {
    if !fs::symlink_metadata(target).is_ok_and(|meta| meta.is_dir()) {
        return ToolOutcome::Error("ranked search takes a directory".to_string());
    }
    let limit = args
        .get("max_results")
        .and_then(Value::as_u64)
        .unwrap_or(RANKED_RESULTS)
        .clamp(1, MAX_SEARCH_RESULTS as u64) as usize;
    let cancel = super::super::cancel::current().unwrap_or_default();
    let found = rank_files(target, query, limit, &cancel);
    if cancel.load(Ordering::Relaxed) {
        return ToolOutcome::Error("search_files stopped before it finished".to_string());
    }
    if found.is_empty() {
        return ToolOutcome::Done("(no matches)".to_string());
    }
    let prefix = target.strip_prefix(root).unwrap_or(target);
    let lines: Vec<String> = found
        .into_iter()
        .map(|file| {
            let path = prefix.join(file.path).to_string_lossy().replace('\\', "/");
            match file.line {
                Some((number, text)) => format!(
                    "{path}:{number}: {}",
                    truncate_chars(&text, MAX_SEARCH_LINE_CHARS)
                ),
                None => path,
            }
        })
        .collect();
    ToolOutcome::Done(truncate_bytes(&lines.join("\n"), LIST_LIMIT))
}
