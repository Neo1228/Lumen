//! File reads, writes and search over IPC, confined to the workspace.

use super::*;

/// At most `max` bytes (and one more, to show there is more) from the start of a file.
pub(super) fn read_head(path: &Path, max: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    std::io::Read::read_to_end(
        &mut std::io::Read::take(std::fs::File::open(path)?, limit),
        &mut bytes,
    )?;
    Ok(bytes)
}

impl State {
    pub(super) fn workspace_root(&self) -> Result<PathBuf, RpcError> {
        lumen_common::paths::canonicalize(&self.ws.cwd).map_err(|err| {
            RpcError::new("io", format!("workspace directory is unavailable: {err}"))
        })
    }

    pub(super) fn confined_path(
        &self,
        params: &Value,
        name: &str,
        required: bool,
    ) -> Result<PathBuf, RpcError> {
        let raw = match params.get(name).and_then(Value::as_str) {
            Some(text) if !text.trim().is_empty() => text,
            _ if !required => return Ok(self.workspace_root()?.join(".")),
            _ => return Err(RpcError::invalid(format!("{name} is required"))),
        };
        if raw.contains('\0') {
            return Err(RpcError::invalid("path contains a NUL byte"));
        }
        let root = self.workspace_root()?;
        let candidate = Path::new(raw);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        let normalized = if joined.exists() {
            lumen_common::paths::canonicalize(&joined)
                .map_err(|err| RpcError::new("io", err.to_string()))?
        } else {
            let parent = joined
                .parent()
                .and_then(|parent| lumen_common::paths::canonicalize(parent).ok())
                .ok_or_else(|| RpcError::invalid("parent directory does not exist"))?;
            let name = joined
                .file_name()
                .ok_or_else(|| RpcError::invalid("path needs a file name"))?;
            parent.join(name)
        };
        if !normalized.starts_with(&root) {
            return Err(RpcError::new(
                "permission_denied",
                "path is outside the current workspace",
            ));
        }
        Ok(normalized)
    }

    pub(super) fn ipc_fs_read(&self, params: &Value) -> Reply {
        let path = self.confined_path(params, "path", true)?;
        let meta = std::fs::metadata(&path)
            .map_err(|err| RpcError::new("not_found", format!("no such file: {err}")))?;
        if !meta.is_file() {
            return Err(RpcError::invalid("path is not a regular file"));
        }
        let max = params
            .get("max_bytes")
            .and_then(Value::as_u64)
            .map_or(MAX_READ_BYTES, |value| (value as usize).min(MAX_READ_BYTES));
        let bytes = read_head(&path, max).map_err(|err| RpcError::new("io", err.to_string()))?;
        let total = usize::try_from(meta.len())
            .unwrap_or(usize::MAX)
            .max(bytes.len());
        let truncated = total > max;
        let slice = &bytes[..bytes.len().min(max)];
        Ok(json!({
            "path": path.display().to_string(),
            "text": String::from_utf8_lossy(slice),
            "bytes": total,
            "truncated": truncated,
        }))
    }

    pub(super) fn ipc_fs_list(&self, params: &Value) -> Reply {
        let path = self.confined_path(params, "path", false)?;
        let meta = std::fs::metadata(&path)
            .map_err(|err| RpcError::new("not_found", format!("no such directory: {err}")))?;
        if !meta.is_dir() {
            return Err(RpcError::invalid("path is not a directory"));
        }
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&path)
            .map_err(|err| RpcError::new("io", err.to_string()))?
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == "node_modules" || name == "target" {
                continue;
            }
            let file_type = entry.file_type().ok();
            entries.push(json!({
                "name": name,
                "path": entry.path().display().to_string(),
                "dir": file_type.is_some_and(|kind| kind.is_dir()),
                "symlink": file_type.is_some_and(|kind| kind.is_symlink()),
            }));
            if entries.len() >= 1000 {
                break;
            }
        }
        entries.sort_by(|left, right| {
            left["name"]
                .as_str()
                .unwrap_or("")
                .cmp(right["name"].as_str().unwrap_or(""))
        });
        Ok(json!({ "path": path.display().to_string(), "entries": entries }))
    }

    pub(super) fn ipc_fs_write(&self, params: &Value) -> Reply {
        let path = self.confined_path(params, "path", true)?;
        let text = params
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::invalid("text is required"))?;
        if text.len() > MAX_READ_BYTES * 2 {
            return Err(RpcError::invalid("text is too large"));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| RpcError::new("io", err.to_string()))?;
        }
        lumen_core::fsutil::write_atomic(&path, text)
            .map_err(|err| RpcError::new("io", err.to_string()))?;
        Ok(json!({ "path": path.display().to_string(), "bytes": text.len() }))
    }

    pub(super) fn ipc_fs_search(&self, params: &Value) -> Reply {
        let query = str_param(params, "query")?.to_owned();
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .clamp(1, 200) as usize;
        let root = self.workspace_root()?;
        let mut results = Vec::new();
        let mut scanned = 0usize;
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            if scanned > 4000 || results.len() >= limit {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if scanned > 4000 || results.len() >= limit {
                    break;
                }
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name == ".git" || name == "node_modules" || name == "target" || name == "dist" {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    stack.push(entry.path());
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.len() > 1024 * 1024 {
                    continue;
                }
                scanned += 1;
                let Ok(text) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                for (number, line) in text.lines().enumerate() {
                    if line.contains(&query) {
                        let path = entry.path();
                        let relative =
                            crate::util::relative_text(path.strip_prefix(&root).unwrap_or(&path));
                        results.push(json!({
                            "path": relative,
                            "line": number + 1,
                            "text": line.chars().take(240).collect::<String>(),
                        }));
                        if results.len() >= limit {
                            break;
                        }
                    }
                }
            }
        }
        Ok(json!({ "query": query, "results": results, "scanned": scanned }))
    }
}
