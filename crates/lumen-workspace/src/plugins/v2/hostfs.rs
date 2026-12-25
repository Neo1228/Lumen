//! `fs.*` host methods: scoped to the roots the user granted, confined by canonical-path checks
//! (no `..`, no symlink escapes), bounded in size, and never into `.git`.

use super::caps::{CapabilityKind, FsRoot};
use super::fields::rel_path;
use super::host::{HostContext, HostError, HostResult, obj, opt_str_param, str_param};
use serde_json::{Value, json};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

const MAX_READ: u64 = 4 * 1024 * 1024;
const DEFAULT_READ: u64 = 1024 * 1024;
const MAX_WRITE: usize = 4 * 1024 * 1024;
const MAX_LIST: usize = 1000;

pub(super) fn handle(ctx: &HostContext, method: &str, params: &Value) -> HostResult {
    let write = matches!(method, "fs.write" | "fs.mkdir" | "fs.remove");
    let kind = if write {
        CapabilityKind::FsWrite
    } else {
        CapabilityKind::FsRead
    };
    let root_name = str_param(params, "root", 16)?;
    let root = FsRoot::parse(&root_name)
        .ok_or_else(|| HostError::invalid("root: workspace, plugin-data or plugin-dir"))?;
    if !ctx.scope_allows(kind, root.name()) {
        return Err(HostError::new(
            super::host::code::DENIED,
            format!(
                "{method}: the user has not granted \"{}\" access to \"{}\"",
                kind.name(),
                root.name()
            ),
        )
        .with_data(json!({"capability": kind.name(), "root": root.name()})));
    }
    let base = base_dir(ctx, root, write)?;
    let raw = obj(params)?
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or(".");
    let target = resolve(&base, raw, write)?;
    match method {
        "fs.read" => read(&target, params),
        "fs.list" => list(&target),
        "fs.stat" => stat(&target),
        "fs.write" => write_file(&target, params),
        "fs.mkdir" => fs::create_dir_all(&target)
            .map(|()| json!({}))
            .map_err(|err| HostError::failed(format!("mkdir: {err}"))),
        "fs.remove" => remove(&base, &target, params),
        _ => Err(HostError::new(
            super::host::code::METHOD_NOT_FOUND,
            "unknown fs method",
        )),
    }
}

fn base_dir(ctx: &HostContext, root: FsRoot, write: bool) -> Result<PathBuf, HostError> {
    let dir = match root {
        FsRoot::Workspace => ctx
            .workspace
            .clone()
            .ok_or_else(|| HostError::failed("no workspace is open"))?,
        FsRoot::PluginData => {
            if write {
                fs::create_dir_all(ctx.store.dir())
                    .map_err(|err| HostError::failed(format!("plugin data folder: {err}")))?;
            }
            ctx.store.dir().to_path_buf()
        }
        FsRoot::PluginDir => ctx.plugin_dir.clone(),
    };
    lumen_common::paths::canonicalize(&dir)
        .map_err(|err| HostError::failed(format!("{} is not available: {err}", root.name())))
}

/// `.git` as a case-insensitive disk (macOS, Windows) would find it; Windows also drops trailing
/// dots and spaces.
fn is_git_dir(name: &str) -> bool {
    name.trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(".git")
}

fn inside_git() -> HostError {
    HostError::new(
        super::host::code::DENIED,
        "writing inside .git is never allowed",
    )
}

/// Join `raw` (relative, no `..`) onto `base` and prove the result stays inside it. For a path
/// that does not exist yet, the nearest existing ancestor is what must stay inside.
fn resolve(base: &Path, raw: &str, write: bool) -> Result<PathBuf, HostError> {
    let rel = if raw.is_empty() || raw == "." {
        String::new()
    } else {
        rel_path(raw, "path").map_err(HostError::invalid)?
    };
    if write && rel.split('/').any(is_git_dir) {
        return Err(inside_git());
    }
    let joined = if rel.is_empty() {
        base.to_path_buf()
    } else {
        base.join(&rel)
    };
    let mut probe = joined.clone();
    loop {
        match lumen_common::paths::canonicalize(&probe) {
            Ok(real) => {
                if !real.starts_with(base) {
                    return Err(HostError::new(
                        super::host::code::DENIED,
                        "that path leaves the granted folder (a link points outside)",
                    ));
                }
                // A link may lead into `.git` under another name.
                if write
                    && real.strip_prefix(base).is_ok_and(|inside| {
                        inside
                            .components()
                            .any(|part| is_git_dir(&part.as_os_str().to_string_lossy()))
                    })
                {
                    return Err(inside_git());
                }
                break;
            }
            Err(_) => {
                if !probe.pop() || !probe.starts_with(base) {
                    return Err(HostError::failed("path is not inside the granted folder"));
                }
            }
        }
    }
    if write && fs::symlink_metadata(&joined).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(HostError::new(
            super::host::code::DENIED,
            "refusing to write through a symbolic link",
        ));
    }
    Ok(joined)
}

fn read(target: &Path, params: &Value) -> HostResult {
    let max = obj(params)?
        .get("maxBytes")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_READ)
        .min(MAX_READ);
    let file = fs::File::open(target).map_err(|err| HostError::failed(format!("read: {err}")))?;
    let size = file.metadata().map_or(0, |meta| meta.len());
    let mut bytes = Vec::new();
    file.take(max)
        .read_to_end(&mut bytes)
        .map_err(|err| HostError::failed(format!("read: {err}")))?;
    let truncated = size > bytes.len() as u64;
    match opt_str_param(params, "encoding", 8)?.as_deref() {
        None | Some("utf8") => {
            let text = String::from_utf8(bytes).map_err(|_invalid| {
                HostError::failed("the file is not UTF-8 text; ask for encoding \"hex\"")
            })?;
            Ok(json!({"text": text, "size": size, "truncated": truncated}))
        }
        Some("hex") => Ok(
            json!({"hex": lumen_core::hash::hex_encode(&bytes), "size": size, "truncated": truncated}),
        ),
        Some(_) => Err(HostError::invalid("encoding: utf8 or hex")),
    }
}

fn list(target: &Path) -> HostResult {
    let entries = fs::read_dir(target).map_err(|err| HostError::failed(format!("list: {err}")))?;
    let mut out: Vec<Value> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        if out.len() >= MAX_LIST {
            break;
        }
        let meta = entry.metadata().ok();
        let kind = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => "symlink",
            Ok(kind) if kind.is_dir() => "dir",
            _ => "file",
        };
        out.push(json!({"name": entry.file_name().to_string_lossy(), "kind": kind, "size": meta.map_or(0, |m| m.len())}));
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"entries": out}))
}

fn stat(target: &Path) -> HostResult {
    let meta =
        fs::symlink_metadata(target).map_err(|err| HostError::failed(format!("stat: {err}")))?;
    let kind = if meta.file_type().is_symlink() {
        "symlink"
    } else if meta.is_dir() {
        "dir"
    } else {
        "file"
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    Ok(json!({"kind": kind, "size": meta.len(), "modified": modified}))
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

fn write_file(target: &Path, params: &Value) -> HostResult {
    let object = obj(params)?;
    let bytes = match (object.get("text"), object.get("hex")) {
        (Some(Value::String(text)), None) => text.clone().into_bytes(),
        (None, Some(Value::String(hex))) => {
            decode_hex(hex).ok_or_else(|| HostError::invalid("hex: not valid hexadecimal"))?
        }
        _ => return Err(HostError::invalid("give exactly one of text or hex")),
    };
    if bytes.len() > MAX_WRITE {
        return Err(HostError::invalid("a write is limited to 4 MiB"));
    }
    if let Some(parent) = target.parent()
        && object
            .get("createDirs")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        fs::create_dir_all(parent).map_err(|err| HostError::failed(format!("mkdir: {err}")))?;
    }
    lumen_core::fsutil::write_atomic(target, &bytes)
        .map_err(|err| HostError::failed(format!("write: {err}")))?;
    Ok(json!({"bytes": bytes.len()}))
}

fn remove(base: &Path, target: &Path, params: &Value) -> HostResult {
    let canonical = lumen_common::paths::canonicalize(target)
        .map_err(|err| HostError::failed(format!("remove: {err}")))?;
    if canonical == base {
        return Err(HostError::new(
            super::host::code::DENIED,
            "the root folder itself cannot be removed",
        ));
    }
    let meta =
        fs::symlink_metadata(target).map_err(|err| HostError::failed(format!("remove: {err}")))?;
    let recursive = obj(params)?
        .get("recursive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let result = if meta.is_dir() && !meta.file_type().is_symlink() {
        if recursive {
            fs::remove_dir_all(target)
        } else {
            fs::remove_dir(target)
        }
    } else {
        fs::remove_file(target)
    };
    result
        .map(|()| json!({}))
        .map_err(|err| HostError::failed(format!("remove: {err}")))
}
