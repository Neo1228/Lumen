use super::*;

/// Files the symbol map lists unless the call asks for more.
pub(super) const MAP_FILES: u64 = 40;

/// Most files one symbol map lists.
pub(super) const MAX_MAP_FILES: u64 = 400;

/// Room left under `LIST_LIMIT` for the truncation note.
pub(super) const MAP_NOTE_BYTES: usize = 128;

pub(in crate::native) fn tool_symbol_map(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> ToolOutcome {
    let target_arg = arg_str(args, "path")
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(".");
    let target = match resolve_tool_path(root, target_arg, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let max_files = args
        .get("max_files")
        .and_then(Value::as_u64)
        .unwrap_or(MAP_FILES)
        .clamp(1, MAX_MAP_FILES) as usize;
    // Inside the workspace the map keeps workspace paths and the root's ignore files.
    let canonical = lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let inside = target
        .strip_prefix(&canonical)
        .or_else(|_| target.strip_prefix(root))
        .ok();
    let (base, scope) = match inside {
        Some(relative) => (
            canonical.as_path(),
            relative.to_string_lossy().replace('\\', "/"),
        ),
        None if target.is_dir() => (target.as_path(), String::new()),
        None => (
            target.parent().unwrap_or(&target),
            target
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
    };
    // Stop ends the first index of a large repository.
    let cancel = crate::native::cancel_current().unwrap_or_default();
    let map = repo_map(
        base,
        &scope,
        &SKIPPED_DIRS,
        max_files,
        LIST_LIMIT - MAP_NOTE_BYTES,
        &cancel,
    );
    if cancel.load(Ordering::Relaxed) {
        return ToolOutcome::Error("symbol_map stopped before it finished".to_string());
    }
    if map.files == 0 && !map.truncated {
        return ToolOutcome::Done("(no symbols)".to_string());
    }
    let mut text = map.text;
    if map.truncated {
        text.push_str("… [more files truncated; pass a narrower path]");
    }
    ToolOutcome::Done(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_ends_the_symbol_map() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-symbols", "stop");
        let _ = fs::write(dir.join("a.rs"), "fn a() {}\n");
        // Tools take the canonical workspace root (a temp folder can sit behind a link).
        let root = lumen_common::paths::canonicalize(&dir).unwrap_or_else(|_| dir.to_path_buf());
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let outcome = crate::native::cancel_scope(&stopped, || {
            tool_symbol_map(&root, &serde_json::json!({}), false)
        });
        match outcome {
            ToolOutcome::Error(text) => assert!(text.contains("stopped"), "{text}"),
            ToolOutcome::Done(text) => panic!("finished: {text}"),
            _ => panic!("another outcome"),
        }
    }
}
