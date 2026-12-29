//! Page snapshots: scripts, element entries and the accessibility text.

use super::*;

/// Base64-encode PNG bytes for image tool results.
pub fn base64_png(bytes: &[u8]) -> String {
    base64_encode(bytes)
}

/// Where a snapshot element's centre is.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ElementTarget {
    /// CDP backend node id, resolved through `DOM.getBoxModel`.
    Backend(u32),
    /// Page CSS pixels already known (DOM fallback).
    Point { x: f64, y: f64 },
}

#[derive(Clone, Debug)]
pub(super) struct ElementEntry {
    pub(super) index: usize,
    pub(super) role: String,
    pub(super) target: ElementTarget,
}

/// Cached snapshot used to resolve `click(index)` and `type(index)` on later tool calls.
#[derive(Clone, Debug, Default)]
pub struct SnapshotCache {
    pub(super) text: String,
    pub(super) elements: Vec<ElementEntry>,
}

impl SnapshotCache {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.elements.len()
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }
}

/// One element from the DOM fallback script.
pub(super) const DOM_SNAPSHOT_JS: &str = r#"(() => {
  const nodes = Array.from(document.querySelectorAll('a[href],button,input,textarea,select,[role],[onclick],[tabindex]'));
  const out = [];
  for (const el of nodes) {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    const tag = el.tagName.toLowerCase();
    let role = el.getAttribute('role') || (tag === 'a' ? 'link' : tag === 'button' ? 'button' : tag === 'select' ? 'combobox' : tag === 'textarea' ? 'textbox' : tag === 'input' ? (el.type === 'checkbox' ? 'checkbox' : el.type === 'radio' ? 'radio' : 'textbox') : 'generic');
    const name = (el.getAttribute('aria-label') || el.innerText || el.getAttribute('placeholder') || el.getAttribute('name') || el.id || '').trim().slice(0, 120);
    let value = '';
    if ('value' in el && el.type !== 'password' && el.type !== 'checkbox' && el.type !== 'radio') value = String(el.value || '').slice(0, 120);
    out.push({ role, name, value, x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
    if (out.length >= 200) break;
  }
  return out;
})()"#;

pub(super) fn ax_text(node: &Value, key: &str) -> String {
    node.get(key)
        .and_then(|v| v.get("value"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

pub(super) fn is_interactive_role(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "link"
            | "textbox"
            | "searchbox"
            | "checkbox"
            | "radio"
            | "combobox"
            | "listbox"
            | "menuitem"
            | "tab"
            | "switch"
            | "slider"
            | "spinbutton"
            | "option"
            | "menuitemcheckbox"
            | "menuitemradio"
    )
}

pub(super) fn role_is_password(node: &Value, role: &str) -> bool {
    if role.contains("password") {
        return true;
    }
    node.get("properties")
        .and_then(Value::as_array)
        .is_some_and(|props| {
            props.iter().any(|prop| {
                prop.get("name").and_then(Value::as_str) == Some("protected")
                    && prop
                        .get("value")
                        .and_then(|v| v.get("value"))
                        .and_then(Value::as_bool)
                        == Some(true)
            })
        })
}

/// The document and subresources the current page has loaded, oldest first.
pub(super) const RESOURCE_TIMING_JS: &str = "[...performance.getEntriesByType('navigation'), \
...performance.getEntriesByType('resource')].slice(-200).map(e => ({url: e.name, \
type: e.initiatorType, status: e.responseStatus || 0, ms: Math.round(e.duration), \
bytes: e.transferSize || 0}))";

/// One [`RESOURCE_TIMING_JS`] entry in the layout of the event lines.
pub(super) fn timing_line(entry: &Value) -> String {
    let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
    let number = |key: &str| entry.get(key).and_then(Value::as_u64).unwrap_or(0);
    let status = match number("status") {
        0 => "-".to_owned(),
        code => code.to_string(),
    };
    format!(
        "- {status} {} [{}] {}ms {}B",
        truncate_text(text("url"), 300),
        text("type"),
        number("ms"),
        number("bytes")
    )
}

pub(super) fn truncate_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}
