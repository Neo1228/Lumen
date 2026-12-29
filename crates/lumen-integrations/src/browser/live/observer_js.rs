//! Page scripts and the events they report.

use super::*;

pub(super) const CURSOR_BINDING: &str = "__lumenCursorBinding";

pub(super) const TITLE_BINDING: &str = "__lumenTitleBinding";

/// Script installed on every document to report cursor shape and title changes
/// through CDP runtime bindings.
pub(super) const OBSERVER_JS: &str = r#"(() => {
  if (window.__lumenObserved) return true;
  window.__lumenObserved = true;
  // Memory Saver keeps a tab the user typed into.
  window.addEventListener('input', (event) => {
    if (event.isTrusted) window.__lumenTyped = true;
  }, true);
  let lastCursor = '';
  window.addEventListener('mousemove', (event) => {
    let el = null;
    try { el = document.elementFromPoint(event.clientX, event.clientY); } catch (e) {}
    if (!el) return;
    let cursor = '';
    try { cursor = getComputedStyle(el).cursor || 'default'; } catch (e) {}
    if (cursor && cursor !== lastCursor) {
      lastCursor = cursor;
      try { if (window.__lumenCursorBinding) window.__lumenCursorBinding(cursor); } catch (e) {}
    }
  }, true);
  let lastTitle = document.title;
  const reportTitle = () => {
    if (document.title !== lastTitle) {
      lastTitle = document.title;
      try { if (window.__lumenTitleBinding) window.__lumenTitleBinding(document.title); } catch (e) {}
    }
  };
  const attachTitleObserver = () => {
    const root = document.querySelector('head') || document.documentElement;
    if (!root) return false;
    try {
      new MutationObserver(reportTitle).observe(root, {
        childList: true, characterData: true, subtree: true
      });
      reportTitle();
      return true;
    } catch (e) { return false; }
  };
  if (!attachTitleObserver()) {
    try {
      window.addEventListener('DOMContentLoaded', attachTitleObserver, { once: true });
    } catch (e) {}
  }
  return true;
})()"#;

/// What a page point holds: the target of a right click. `seq` grows with every answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageProbe {
    pub seq: u64,
    /// Absolute `href` of the link under the point.
    pub link: Option<String>,
    /// Source of the image under the point.
    pub image: Option<String>,
    /// Text selected in the page.
    pub selection: String,
    /// The point is in a text field or editable region.
    pub editable: bool,
}

/// Page-side probe: runs in the page and returns a JSON string.
pub(super) const PROBE_JS: &str = r#"(x, y) => {
  const el = document.elementFromPoint(x, y);
  const closest = (sel) => (el && el.closest ? el.closest(sel) : null);
  const link = closest('a[href]');
  const image = closest('img');
  const editable = !!closest('input, textarea, [contenteditable=""], [contenteditable="true"]');
  const selection = String(window.getSelection ? window.getSelection() : '').slice(0, 100000);
  return JSON.stringify({
    link: link ? link.href : null,
    image: image ? (image.currentSrc || image.src || null) : null,
    selection,
    editable,
  });
}"#;

/// The editing command a Cmd/Ctrl chord stands for in a page.
pub(super) fn editing_command(key: &LiveKey) -> Option<&'static str> {
    let primary_bit = if cfg!(target_os = "macos") { 4 } else { 2 };
    let primary = key.modifiers & primary_bit != 0 && key.modifiers & 1 == 0;
    if !primary {
        return None;
    }
    let shift = key.modifiers & 8 != 0;
    match key.key.to_ascii_lowercase().as_str() {
        "a" => Some("selectAll"),
        "c" => Some("copy"),
        "x" => Some("cut"),
        "v" if shift => Some("pasteAndMatchStyle"),
        "v" => Some("paste"),
        "z" if shift => Some("redo"),
        "z" => Some("undo"),
        _ => None,
    }
}

/// A window the page asked for. `seq` grows with every popup so the UI reacts to each once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupOpened {
    pub seq: u64,
    pub url: String,
    pub user_gesture: bool,
}

/// The popup a `Page.windowOpen` event describes, numbered after `previous`.
#[must_use]
pub fn popup_from_event(params: &Value, previous: Option<&PopupOpened>) -> PopupOpened {
    PopupOpened {
        seq: previous.map_or(1, |popup| popup.seq.saturating_add(1)),
        url: params
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(2048)
            .collect(),
        user_gesture: params
            .get("userGesture")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}
