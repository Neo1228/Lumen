//! The window a Claude Code `rate_limit_event` reports.

use serde_json::Value;

use crate::types::{ChatEvent, ResponseHeaders};

/// Keep what a `rate_limit_event` states about the window; an event that states nothing says
/// nothing. `utilization` is a fraction and `resetsAt` is in Unix seconds.
pub(super) fn event(info: &Value, emit: &mut dyn FnMut(ChatEvent)) {
    let used = info["utilization"]
        .as_f64()
        .map(|used| (used.clamp(0.0, 1.0) * 100.0).round() as u64);
    let headers = ResponseHeaders {
        rate_limit_remaining: used.map(|used| 100 - used),
        rate_limit_limit: used.map(|_| 100),
        rate_limit_reset: info["resetsAt"].as_u64(),
        ..ResponseHeaders::default()
    };
    if !headers.is_empty() {
        emit(ChatEvent::ResponseHeaders(headers));
    }
    if let Some(status) = info["status"].as_str() {
        emit(ChatEvent::Status(format!("Rate limit: {status}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_kept_when_stated_and_nothing_is_said_without_data() {
        let mut events = Vec::new();
        event(&Value::Null, &mut |event| events.push(event));
        assert_eq!(events, []);
        let info =
            serde_json::json!({"status": "allowed_warning", "utilization": 0.8, "resetsAt": 5});
        event(&info, &mut |event| events.push(event));
        assert!(matches!(
            &events[..],
            [ChatEvent::ResponseHeaders(headers), ChatEvent::Status(_)]
                if headers.rate_limit_remaining == Some(20) && headers.rate_limit_reset == Some(5)
        ));
    }
}
