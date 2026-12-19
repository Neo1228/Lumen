//! Strict field readers shared by the manifest, contribution and UI-tree parsers. Every error names
//! the offending path (`contributes.commands[2].title: ...`) so an author can fix it.

use serde_json::{Map, Value};

pub(super) type Res<T> = Result<T, String>;
pub(super) type Obj = Map<String, Value>;

pub(super) fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

pub(super) fn object<'a>(value: &'a Value, at: &str) -> Res<&'a Obj> {
    value
        .as_object()
        .ok_or_else(|| format!("{at}: expected an object, found {}", kind(value)))
}

/// Refuse any key outside `allowed`: a typo must never silently drop a restriction.
pub(super) fn only_keys(obj: &Obj, allowed: &[&str], at: &str) -> Res<()> {
    if let Some(unknown) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
        let place = if at.is_empty() { String::new() } else { format!("{at}.") };
        return Err(format!(
            "{place}{unknown}: unknown field (expected one of: {})",
            allowed.join(", ")
        ));
    }
    Ok(())
}

fn join(at: &str, key: &str) -> String {
    if at.is_empty() { key.to_owned() } else { format!("{at}.{key}") }
}

/// Bidirectional-control and invisible formatting characters that can disguise text.
fn is_spoofing(ch: char) -> bool {
    matches!(ch, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Single-line display text: bounded, no control or bidi-override characters.
pub(super) fn display(raw: &str, max: usize, at: &str) -> Res<String> {
    let text = raw.trim();
    if text.chars().count() > max {
        return Err(format!("{at}: longer than {max} characters"));
    }
    if text.chars().any(|ch| ch.is_control() || is_spoofing(ch)) {
        return Err(format!("{at}: contains a control or direction-override character (it must be plain text)"));
    }
    Ok(text.to_owned())
}

/// Multi-line text: newlines and tabs allowed, other control characters refused.
pub(super) fn body(raw: &str, max: usize, at: &str) -> Res<String> {
    if raw.chars().count() > max {
        return Err(format!("{at}: longer than {max} characters"));
    }
    if raw
        .chars()
        .any(|ch| (ch.is_control() && !matches!(ch, '\n' | '\t' | '\r')) || is_spoofing(ch))
    {
        return Err(format!("{at}: contains a control or direction-override character"));
    }
    Ok(raw.replace("\r\n", "\n"))
}

pub(super) fn req_str(obj: &Obj, key: &str, at: &str, max: usize) -> Res<String> {
    let path = join(at, key);
    let value = obj.get(key).ok_or_else(|| format!("{path}: required"))?;
    let text = display(
        value
            .as_str()
            .ok_or_else(|| format!("{path}: expected a string, found {}", kind(value)))?,
        max,
        &path,
    )?;
    if text.is_empty() {
        return Err(format!("{path}: must not be empty"));
    }
    Ok(text)
}

pub(super) fn opt_str(obj: &Obj, key: &str, at: &str, max: usize) -> Res<Option<String>> {
    let path = join(at, key);
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(display(text, max, &path)?)),
        Some(other) => Err(format!("{path}: expected a string, found {}", kind(other))),
    }
}

pub(super) fn opt_body(obj: &Obj, key: &str, at: &str, max: usize) -> Res<Option<String>> {
    let path = join(at, key);
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(body(text, max, &path)?)),
        Some(other) => Err(format!("{path}: expected a string, found {}", kind(other))),
    }
}

pub(super) fn opt_bool(obj: &Obj, key: &str, at: &str) -> Res<Option<bool>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(other) => Err(format!("{}: expected a boolean, found {}", join(at, key), kind(other))),
    }
}

pub(super) fn opt_f64(obj: &Obj, key: &str, at: &str) -> Res<Option<f64>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{}: not a finite number", join(at, key))),
        Some(other) => Err(format!("{}: expected a number, found {}", join(at, key), kind(other))),
    }
}

/// A string restricted to `allowed`; `None` when absent.
pub(super) fn opt_enum(obj: &Obj, key: &str, at: &str, allowed: &[&str]) -> Res<Option<String>> {
    let path = join(at, key);
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if allowed.contains(&text.as_str()) => Ok(Some(text.clone())),
        Some(Value::String(text)) => Err(format!("{path}: \"{text}\" is not one of: {}", allowed.join(", "))),
        Some(other) => Err(format!("{path}: expected a string, found {}", kind(other))),
    }
}

/// An optional array with at most `max` entries.
pub(super) fn opt_array<'a>(obj: &'a Obj, key: &str, at: &str, max: usize) -> Res<&'a [Value]> {
    let path = join(at, key);
    match obj.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(array)) if array.len() > max => {
            Err(format!("{path}: {} entries, at most {max} allowed", array.len()))
        }
        Some(Value::Array(array)) => Ok(array),
        Some(other) => Err(format!("{path}: expected an array, found {}", kind(other))),
    }
}

pub(super) fn str_list(obj: &Obj, key: &str, at: &str, max: usize, max_chars: usize) -> Res<Vec<String>> {
    let path = join(at, key);
    let mut out = Vec::new();
    for (index, item) in opt_array(obj, key, at, max)?.iter().enumerate() {
        let item_path = format!("{path}[{index}]");
        let text = item
            .as_str()
            .ok_or_else(|| format!("{item_path}: expected a string, found {}", kind(item)))?;
        out.push(display(text, max_chars, &item_path)?);
    }
    Ok(out)
}

/// Id: lowercase kebab or dotted words, 1-64 characters, no reserved prototype names.
pub(super) fn valid_ident(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && !text.ends_with(['-', '.', '_'])
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_'))
        && !text.contains("..")
        && !matches!(text, "constructor" | "prototype" | "__proto__")
}

pub(super) fn req_ident(obj: &Obj, key: &str, at: &str) -> Res<String> {
    let path = join(at, key);
    let text = req_str(obj, key, at, 64)?;
    if !valid_ident(&text) {
        return Err(format!(
            "{path}: \"{text}\" must be lowercase letters, digits, '-', '_' or '.', start with a letter, and not be a reserved name"
        ));
    }
    Ok(text)
}

/// A relative path inside the plugin: no absolute, `..`, backslash, drive or device names.
pub(super) fn rel_path(raw: &str, at: &str) -> Res<String> {
    let text = raw.trim();
    let bad = text.is_empty()
        || text.len() > 256
        || text.starts_with('/')
        || text.contains('\\')
        || text.contains(':')
        || text.chars().any(char::is_control)
        || text.split('/').any(|part| {
            part.is_empty() || part == "." || part == ".." || is_device_name(part)
        });
    if bad {
        return Err(format!(
            "{at}: \"{raw}\" must be a relative path inside the plugin (no '..', absolute, backslash or device names)"
        ));
    }
    Ok(text.to_owned())
}

fn is_device_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit())
}

pub(super) fn req_path(obj: &Obj, key: &str, at: &str) -> Res<String> {
    let path = join(at, key);
    let value = obj.get(key).ok_or_else(|| format!("{path}: required"))?;
    let text = value
        .as_str()
        .ok_or_else(|| format!("{path}: expected a string, found {}", kind(value)))?;
    rel_path(text, &path)
}

pub(super) fn opt_path(obj: &Obj, key: &str, at: &str) -> Res<Option<String>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => req_path(obj, key, at).map(Some),
    }
}

pub(super) fn index(at: &str, i: usize) -> String {
    format!("{at}[{i}]")
}

pub(super) fn field(at: &str, key: &str) -> String {
    join(at, key)
}
