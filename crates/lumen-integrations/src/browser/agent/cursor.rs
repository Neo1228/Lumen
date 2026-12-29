//! The agent cursor overlay.

use super::*;

/// Latest agent cursor position shown by the live browser pane.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentCursor {
    /// Page CSS pixels from the left edge.
    pub x: f32,
    /// Page CSS pixels from the top edge.
    pub y: f32,
    pub label: String,
    /// Increments on each click so the pane can show a ripple pulse.
    pub pulse: u64,
    /// Monotonic change counter.
    pub seq: u64,
}

pub(super) static AGENT_CURSOR: std::sync::Mutex<Option<AgentCursor>> = std::sync::Mutex::new(None);

pub(super) static AGENT_CURSOR_SEQ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Record a new agent cursor position for the browser pane; `pulse` marks a click.
pub fn update_agent_cursor(x: f32, y: f32, label: &str, pulse: bool) {
    let seq = AGENT_CURSOR_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let mut guard = AGENT_CURSOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous_pulse = guard.as_ref().map_or(0, |cursor| cursor.pulse);
    *guard = Some(AgentCursor {
        x,
        y,
        label: label.to_owned(),
        pulse: if pulse {
            previous_pulse + 1
        } else {
            previous_pulse
        },
        seq,
    });
}

/// Read the latest agent cursor position, if an agent has moved it.
pub fn current_agent_cursor() -> Option<AgentCursor> {
    AGENT_CURSOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// In-page agent cursor overlay: an arrow rect, label pill, CSS transition and a click ripple.
pub const AGENT_CURSOR_INSTALL_JS: &str = r#"(() => {
  if (window.__lumenAgentCursor) return true;
  const ID = '__lumen_agent_cursor__';
  let host = document.getElementById(ID);
  if (!host) {
    host = document.createElement('div');
    host.id = ID;
    host.style.cssText = 'position:fixed;left:0;top:0;width:0;height:0;z-index:2147483647;pointer-events:none;';
    const arrow = document.createElement('div');
    arrow.id = '__lumen_agent_cursor_arrow__';
    arrow.style.cssText = 'position:fixed;left:0;top:0;width:14px;height:20px;border-radius:3px;background:#5b8cff;border:2px solid #ffffff;box-shadow:0 2px 6px rgba(0,0,0,0.35);transform:translate(-2px,-2px);transition:left 120ms cubic-bezier(.2,.8,.2,1),top 120ms cubic-bezier(.2,.8,.2,1);';
    const label = document.createElement('div');
    label.id = '__lumen_agent_cursor_label__';
    label.style.cssText = 'position:fixed;left:0;top:0;padding:2px 6px;border-radius:4px;background:#1f2937;color:#ffffff;font:11px/1.4 system-ui,sans-serif;white-space:nowrap;transition:left 120ms cubic-bezier(.2,.8,.2,1),top 120ms cubic-bezier(.2,.8,.2,1);';
    host.appendChild(arrow);
    host.appendChild(label);
    (document.documentElement || document.body).appendChild(host);
  }
  const arrow = document.getElementById('__lumen_agent_cursor_arrow__');
  const label = document.getElementById('__lumen_agent_cursor_label__');
  const state = { x: 0, y: 0, visible: false };
  const ripple = (x, y) => {
    const ring = document.createElement('div');
    ring.style.cssText = 'position:fixed;width:12px;height:12px;margin-left:-6px;margin-top:-6px;border-radius:50%;border:2px solid #5b8cff;opacity:0.9;transform:scale(1);transition:transform 380ms ease-out,opacity 380ms ease-out;';
    ring.style.left = x + 'px';
    ring.style.top = y + 'px';
    (document.documentElement || document.body).appendChild(ring);
    requestAnimationFrame(() => { ring.style.transform = 'scale(5)'; ring.style.opacity = '0'; });
    setTimeout(() => { try { ring.remove(); } catch (e) {} }, 420);
  };
  window.__lumenAgentCursor = {
    move(x, y, text) {
      state.x = x; state.y = y; state.visible = true;
      host.style.display = 'block';
      if (arrow) { arrow.style.left = x + 'px'; arrow.style.top = y + 'px'; }
      if (label) {
        label.textContent = text || 'Agent';
        label.style.left = (x + 16) + 'px';
        label.style.top = (y + 14) + 'px';
      }
    },
    click(x, y, text) { this.move(x, y, text); ripple(x, y); },
    hide() { state.visible = false; host.style.display = 'none'; }
  };
  return true;
})()"#;

/// Style/i18n-free cursor expression that installs the overlay if needed, then moves it.
pub(super) fn cursor_move_expr(x: f64, y: f64, label: &str) -> Result<String, IntegrationsError> {
    let label = serde_json::to_string(label).map_err(|err| err.to_string())?;
    Ok(format!(
        "({AGENT_CURSOR_INSTALL_JS}) && window.__lumenAgentCursor.move({x:.1}, {y:.1}, {label})"
    ))
}

pub(super) fn cursor_click_expr(x: f64, y: f64, label: &str) -> Result<String, IntegrationsError> {
    let label = serde_json::to_string(label).map_err(|err| err.to_string())?;
    Ok(format!(
        "({AGENT_CURSOR_INSTALL_JS}) && window.__lumenAgentCursor.click({x:.1}, {y:.1}, {label})"
    ))
}
