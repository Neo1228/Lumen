//! ripgrep backend: `rg --json` streamed line by line, stopped on cancel or the result cap.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::glob::split_patterns;
use super::{
    MAX_FILE_BYTES, Prepared, RawMatch, SearchDone, SearchEngineKind, SearchEvent, build_match,
    is_secret_path, normalize_relative,
};

/// Longest ripgrep stderr kept for an error message, in bytes.
const MAX_STDERR_BYTES: usize = 16 * 1024;
/// Output lines read ahead of the consumer.
const LINE_QUEUE: usize = 256;
/// How often a quiet scan looks at its cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(20);

pub(crate) fn spawn(
    root: &Path,
    options: &super::SearchOptions,
    prepared: &Prepared,
) -> std::io::Result<Child> {
    let mut command = lumen_common::proc::command("rg");
    command
        .arg("--no-config")
        .arg("--json")
        .arg("--no-require-git")
        .arg("--hidden")
        // `$` ends a line before `\r\n` too, as the walker's lines do.
        .arg("--crlf")
        .arg("--max-filesize")
        .arg(format!("{}M", MAX_FILE_BYTES / 1024 / 1024))
        .arg(if options.case_sensitive {
            "--case-sensitive"
        } else {
            "--ignore-case"
        });
    if options.whole_word {
        command.arg("--word-regexp");
    }
    let pattern = if options.use_regex {
        prepared.finder.source()
    } else {
        command.arg("--fixed-strings");
        &options.query
    };
    for glob in include_globs(&options.include_pattern) {
        command.arg("--glob").arg(glob);
    }
    for glob in exclude_globs(&options.exclude_pattern) {
        command.arg("--glob").arg(glob);
    }
    command
        .arg("--glob")
        .arg("!{.git,.jj}")
        .arg("--")
        .arg(pattern)
        .arg(".")
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.spawn()
}

fn root_dot_slash(glob: &str) -> String {
    let (negation, rest) = match glob.strip_prefix('!') {
        Some(rest) => ("!", rest),
        None => ("", glob),
    };
    let mut rooted = rest;
    while let Some(stripped) = rooted.strip_prefix("./") {
        rooted = stripped;
    }
    if rooted != rest && !rooted.is_empty() {
        format!("{negation}/{rooted}")
    } else {
        glob.to_owned()
    }
}

fn include_globs(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut has_positive = false;
    for pat in split_patterns(raw) {
        let normalized = root_dot_slash(&pat);
        if normalized.starts_with('!') {
            out.push(normalized);
            continue;
        }
        has_positive = true;
        let trailing_slash = normalized.ends_with('/');
        let trimmed = normalized.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let pattern = if trimmed.contains('/') {
            trimmed.to_owned()
        } else {
            format!("**/{trimmed}")
        };
        if trailing_slash {
            out.push(format!("{pattern}/**"));
        } else {
            out.push(pattern.clone());
            out.push(format!("{pattern}/**"));
        }
    }
    if has_positive && out.iter().all(|glob| glob.starts_with('!')) {
        out.push("!*".to_owned());
    }
    out.into_iter()
        .map(|glob| {
            if glob.starts_with('#') {
                format!("\\{glob}")
            } else {
                glob
            }
        })
        .collect()
}

fn exclude_globs(raw: &str) -> Vec<String> {
    split_patterns(raw)
        .into_iter()
        .map(|pat| format!("!{}", root_dot_slash(&pat)))
        .collect()
}

pub(crate) fn stream(
    child: &mut Child,
    root: &Path,
    prepared: &Prepared,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(SearchEvent),
) -> SearchDone {
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return SearchDone {
            engine: SearchEngineKind::Ripgrep,
            truncated: false,
            error: Some("ripgrep produced no output stream".to_owned()),
        };
    };
    let stderr = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe
                .by_ref()
                .take(MAX_STDERR_BYTES as u64)
                .read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    // Lines come over a channel so a scan that prints nothing for a while can still be stopped.
    let (tx, lines) = mpsc::sync_channel::<String>(LINE_QUEUE);
    let reader = std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) if tx.send(line).is_err() => break,
                Ok(_) => {}
            }
        }
    });
    let mut total = 0usize;
    let mut truncated = false;
    let mut cancelled = false;
    loop {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let line = match lines.recv_timeout(CANCEL_POLL) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if !trimmed.is_empty()
            && let Some((path, matches)) = parse_match_line(trimmed, root, prepared)
        {
            let mut chunk = Vec::new();
            for item in matches {
                if total >= prepared.cap {
                    truncated = true;
                    break;
                }
                chunk.push(item);
                total += 1;
            }
            if !chunk.is_empty() {
                (emit)(SearchEvent::Matches {
                    path,
                    matches: chunk,
                });
            }
            if truncated {
                break;
            }
        }
    }
    drop(lines);
    let _ = child.kill();
    let status = child.wait();
    let _ = reader.join();
    let stderr_text = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let error = if !cancelled
        && !truncated
        && total == 0
        && !status.as_ref().is_ok_and(|status| status.success())
    {
        let text = stderr_text.trim();
        (!text.is_empty()).then(|| text.lines().last().unwrap_or(text).to_owned())
    } else {
        None
    };
    SearchDone {
        engine: SearchEngineKind::Ripgrep,
        truncated,
        error,
    }
}

fn parse_match_line(
    line: &str,
    root: &Path,
    prepared: &Prepared,
) -> Option<(String, Vec<super::SearchMatch>)> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    if value.get("type").and_then(serde_json::Value::as_str) != Some("match") {
        return None;
    }
    let data = value.get("data")?;
    let raw_path = data.get("path")?.get("text")?.as_str().or_else(|| {
        data.get("path")?
            .get("bytes")
            .and_then(serde_json::Value::as_str)
    })?;
    let path = normalize_relative(raw_path, root);
    if path.is_empty() || is_secret_path(&path) || !prepared.allows(&path) {
        return None;
    }
    let raw_line = data.get("lines")?.get("text")?.as_str()?;
    let text = raw_line.strip_suffix('\n').unwrap_or(raw_line);
    let text = text.strip_suffix('\r').unwrap_or(text);
    let line_number = data
        .get("line_number")
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())?;
    let mut matches = Vec::new();
    if let Some(submatches) = data.get("submatches").and_then(serde_json::Value::as_array) {
        for sub in submatches {
            let start = sub
                .get("start")
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())?;
            let end = sub
                .get("end")
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())?;
            if end <= start {
                continue;
            }
            if let Some(built) = build_match(RawMatch {
                line: line_number,
                text,
                start,
                end,
            }) {
                matches.push(built);
            }
        }
    }
    (!matches.is_empty()).then_some((path, matches))
}
