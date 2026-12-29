use super::*;

pub(in crate::native) fn tool_list_dir(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> ToolOutcome {
    let path = arg_str(args, "path")
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(".");
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let entries = match fs::read_dir(&target) {
        Ok(iter) => iter,
        Err(err) => return ToolOutcome::Error(format!("list_dir failed: {err}")),
    };
    let mut names: Vec<String> = Vec::new();
    let mut truncated = false;
    for entry in entries {
        if names.len() >= MAX_LIST_ENTRIES {
            truncated = true;
            break;
        }
        match entry {
            Ok(entry) => {
                let name = entry.file_name().to_string_lossy().to_string();
                match entry.file_type() {
                    Ok(ft) if ft.is_dir() => names.push(format!("{name}/")),
                    _ => names.push(name),
                }
            }
            Err(err) => return ToolOutcome::Error(format!("list_dir failed: {err}")),
        }
    }
    names.sort();
    if truncated {
        names.push("… [more entries truncated]".to_string());
    }
    if names.is_empty() {
        return ToolOutcome::Done("(empty directory)".to_string());
    }
    ToolOutcome::Done(truncate_bytes(&names.join("\n"), LIST_LIMIT))
}

pub(super) fn optional_line_arg(args: &Value, key: &str) -> Result<Option<usize>, ToolError> {
    let Some(value) = args.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let Some(number) = value.as_u64() else {
        return Err(format!("read_file {key} must be a positive integer").into());
    };
    if number == 0 {
        return Err(format!("read_file {key} must be at least 1").into());
    }
    Ok(Some(usize::try_from(number).unwrap_or(usize::MAX)))
}

/// Read at most one row into `line` without letting an unterminated giant line grow the buffer.
/// With `split` the rest of an over-long line is the next row, cut between characters;
/// otherwise it is dropped and a note says how much.
pub(super) fn read_bounded_line(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    split: bool,
) -> std::io::Result<usize> {
    line.clear();
    let mut limited = reader.take(READ_LINE_BYTES as u64);
    let read = limited.read_until(b'\n', line)?;
    if read == 0 {
        return Ok(0);
    }
    if line.last() != Some(&b'\n') && line.len() >= READ_LINE_BYTES {
        if split {
            while let Some(&byte) = reader.fill_buf()?.first()
                && byte & 0xC0 == 0x80
            {
                line.push(byte);
                reader.consume(1);
            }
        } else {
            // Do not show half a character where the cap fell inside one.
            let partial = match std::str::from_utf8(line) {
                Err(err) if err.error_len().is_none() => line.len() - err.valid_up_to(),
                _ => 0,
            };
            line.truncate(line.len() - partial);
            let left = drain_line_rest(reader)? + partial;
            if left > 0 {
                line.extend_from_slice(format!(" … [line cut: {left} bytes left]\n").as_bytes());
            }
        }
    }
    Ok(read)
}

/// Skip to the next line. Returns how many bytes of this one were dropped.
pub(super) fn drain_line_rest(reader: &mut impl BufRead) -> std::io::Result<usize> {
    let mut dropped = 0;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(dropped);
        }
        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            reader.consume(position + 1);
            return Ok(dropped + position);
        }
        let consume = available.len();
        dropped += consume;
        reader.consume(consume);
    }
}

/// The text of `bytes` and its encoding; `None` when they are not text. UTF-16 holding NUL
/// characters counts as binary, as a UTF-8 file with them does in previews.
pub(super) fn marked_text(bytes: &[u8]) -> Option<(String, Encoding)> {
    text_encoding::decode(bytes)
        .ok()
        .filter(|(text, _)| !text.contains('\0'))
}

/// The file at `target` as `read_file` shows it: UTF-8 without a byte order mark. UTF-8 files
/// are streamed; UTF-16 text is decoded whole.
pub(super) fn open_text(target: &Path) -> std::io::Result<Box<dyn BufRead>> {
    let mut file = fs::File::open(target)?;
    let mut head = Vec::new();
    (&mut file).take(3).read_to_end(&mut head)?;
    let encoding = text_encoding::detect(&head);
    file.seek(std::io::SeekFrom::Start(0))?;
    if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) {
        let mut bytes = Vec::new();
        (&mut file)
            .take(PREVIEW_TEXT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > PREVIEW_TEXT_LIMIT {
            return Err(std::io::Error::other(format!(
                "UTF-16 file is larger than {PREVIEW_TEXT_LIMIT} bytes"
            )));
        }
        // Broken UTF-16 is shown as any other binary file is.
        let shown = marked_text(&bytes).map_or(bytes, |(text, _)| text.into_bytes());
        return Ok(Box::new(Cursor::new(shown)));
    }
    file.seek(std::io::SeekFrom::Start(encoding.bom().len() as u64))?;
    Ok(Box::new(BufReader::new(file)))
}

/// `read_file` with optional 1-based `offset` and `limit`. A ranged read streams the file so a
/// large file can be inspected without loading it whole; lines are returned numbered.
pub(super) fn tool_read_file_range(
    target: &Path,
    path: &str,
    offset: Option<usize>,
    limit: Option<usize>,
    split: bool,
) -> ToolOutcome {
    let offset = offset.unwrap_or(1);
    let limit = limit.unwrap_or(READ_MAX_LINES).clamp(1, READ_MAX_LINES);
    let mut reader = match open_text(target) {
        Ok(reader) => reader,
        Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
    };
    let mut line = Vec::new();
    let mut out = String::new();
    let mut number = 0usize;
    let mut kept = 0usize;
    let mut truncated = false;
    loop {
        match read_bounded_line(&mut reader, &mut line, split) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
        }
        number = number.saturating_add(1);
        if number < offset {
            continue;
        }
        if truncated || kept >= limit {
            // Keep counting, so the footer can name the file's length.
            truncated = true;
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\n', '\r']);
        let row = format!("{number:>5}| {text}\n");
        if out.len().saturating_add(row.len()) > FILE_READ_LIMIT {
            truncated = true;
            continue;
        }
        out.push_str(&row);
        kept = kept.saturating_add(1);
    }
    if kept == 0 {
        return ToolOutcome::Done(format!("(no content from line {offset} in {path})"));
    }
    if truncated {
        out.push_str(&page_footer(offset, kept, number));
        out.push('\n');
    }
    ToolOutcome::Done(out)
}

pub(in crate::native) fn tool_read_file(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> ToolOutcome {
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return ToolOutcome::Error("read_file requires a non-empty path".to_string());
    };
    let offset = match optional_line_arg(args, "offset") {
        Ok(value) => value,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    let limit = match optional_line_arg(args, "limit") {
        Ok(value) => value,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    // Text cut from an earlier request: its store sits outside the workspace and may itself be
    // under a secret-looking folder, and all of it has been in this conversation already.
    let shaken = path.starts_with(crate::spill::SCHEME);
    let target = if shaken {
        match crate::spill::resolve(path) {
            Some(stored) => stored,
            None => return ToolOutcome::Error(format!("read_file: nothing is stored at {path}")),
        }
    } else {
        match resolve_tool_path(root, path, allow_outside) {
            Ok(p) => p,
            // The full output of a command this process ran may always be read back.
            Err(err) => match super::super::shell::saved_output(path) {
                Some(saved) => saved,
                None => return ToolOutcome::Error(err.to_string()),
            },
        }
    };
    if !shaken && !allow_outside && is_secret_path(&target) {
        return ToolOutcome::Denied(secret_refusal("read_file", path));
    }
    if offset.is_some() || limit.is_some() {
        return tool_read_file_range(&target, path, offset, limit, shaken);
    }
    let reader = match open_text(&target) {
        Ok(reader) => reader,
        Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
    };
    let mut limited = reader.take((READ_PAGE_BYTES as u64) + 1);
    let mut bytes = Vec::new();
    if let Err(err) = limited.read_to_end(&mut bytes) {
        return ToolOutcome::Error(format!("read_file failed: {err}"));
    }
    let fits = bytes.len() <= READ_PAGE_BYTES
        && bytes.iter().filter(|byte| **byte == b'\n').count() <= READ_PAGE_LINES;
    if fits {
        return ToolOutcome::Done(String::from_utf8_lossy(&bytes).into_owned());
    }
    read_first_page(&target, path, shaken)
}

pub(super) fn page_footer(first: usize, kept: usize, total: usize) -> String {
    let last = first + kept.saturating_sub(1);
    format!(
        "… [truncated] lines {first}-{last} of {total}; continue with offset={}",
        last + 1
    )
}

/// The start of a file too long for one reply: whole lines, then the file's length and where
/// to continue.
pub(super) fn read_first_page(target: &Path, path: &str, split: bool) -> ToolOutcome {
    let mut reader = match open_text(target) {
        Ok(reader) => reader,
        Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
    };
    let mut line = Vec::new();
    let mut out = String::new();
    let (mut total, mut kept) = (0usize, 0usize);
    loop {
        match read_bounded_line(&mut reader, &mut line, split) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => return ToolOutcome::Error(format!("read_file failed: {err}")),
        }
        total += 1;
        if kept + 1 < total || kept >= READ_PAGE_LINES {
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        if out.len() + text.len() <= READ_PAGE_BYTES {
            out.push_str(&text);
            kept += 1;
        }
    }
    if kept == 0 {
        return ToolOutcome::Done(format!(
            "(line 1 of {path} is longer than {READ_PAGE_BYTES} bytes; read it with offset=1)"
        ));
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&page_footer(1, kept, total));
    ToolOutcome::Done(out)
}

pub(in crate::native) fn tool_file_hash(
    root: &Path,
    args: &Value,
    allow_outside: bool,
) -> ToolOutcome {
    let Some(path) = arg_str(args, "path").filter(|p| !p.trim().is_empty()) else {
        return ToolOutcome::Error("file_hash requires a non-empty path".to_string());
    };
    let target = match resolve_tool_path(root, path, allow_outside) {
        Ok(p) => p,
        Err(err) => return ToolOutcome::Error(err.to_string()),
    };
    if !allow_outside && is_secret_path(&target) {
        return ToolOutcome::Denied(secret_refusal("file_hash", path));
    }
    let metadata = match fs::metadata(&target) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return ToolOutcome::Error("file_hash target is not a file".to_string()),
        Err(err) => return ToolOutcome::Error(format!("file_hash failed: {err}")),
    };
    if metadata.len() > MAX_FILE_CONTENT_BYTES as u64 {
        return ToolOutcome::Error("file_hash refuses files over 1 MB".to_string());
    }
    let bytes = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(err) => return ToolOutcome::Error(format!("file_hash read failed: {err}")),
    };
    ToolOutcome::Done(format!(
        "hash={} size={} path={}",
        content_hash(&bytes),
        bytes.len(),
        target.display()
    ))
}
