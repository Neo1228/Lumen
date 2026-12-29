//! Turning preset times into cron schedules and back.

use super::*;

/// Digits only, up to `max`: a cron step, range or list is not a plain number.
pub(super) fn plain_number(text: &str, max: u32) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|value| *value <= max)
}

pub(super) fn format_time(hour: u32, minute: u32) -> String {
    format!("{:02}:{:02}", hour.min(23), minute.min(59))
}

/// Parse a saved schedule into the editor draft parts.
pub(super) fn split_schedule(schedule: &str) -> (String, CatchUp, String) {
    let mut zone = "UTC".to_owned();
    let mut catchup = CatchUp::Skip;
    let mut cron = Vec::new();
    for word in schedule.split_whitespace() {
        if let Some(value) = word.strip_prefix("TZ=") {
            zone = value.to_owned();
        } else if let Some(value) = word.strip_prefix("CATCHUP=") {
            catchup = match value.to_ascii_lowercase().as_str() {
                "once" => CatchUp::Once,
                "all" => CatchUp::All,
                _ => CatchUp::Skip,
            };
        } else if !word.contains('=') {
            cron.push(word);
        }
    }
    (zone, catchup, cron.join(" "))
}

/// The preset that writes `cron` back unchanged in meaning, with its hour, minute and weekday.
/// Anything a preset cannot express stays Custom, so editing never rewrites a schedule.
pub(super) fn preset_from_cron(cron: &str) -> (AutomationPreset, u32, u32, u8) {
    const CUSTOM: (AutomationPreset, u32, u32, u8) = (AutomationPreset::Custom, 9, 0, 1);
    let parts: Vec<&str> = cron.split_whitespace().collect();
    let [minute, hour, "*", "*", day] = parts.as_slice() else {
        return CUSTOM;
    };
    let Some(minute) = plain_number(minute, 59) else {
        return CUSTOM;
    };
    if *hour == "*" && *day == "*" {
        return (AutomationPreset::Hourly, 9, minute, 1);
    }
    let Some(hour) = plain_number(hour, 23) else {
        return CUSTOM;
    };
    match *day {
        "*" => (AutomationPreset::Daily, hour, minute, 1),
        "1-5" => (AutomationPreset::Weekdays, hour, minute, 1),
        other => match plain_number(other, 6) {
            Some(weekday) => (AutomationPreset::Weekly, hour, minute, weekday as u8),
            None => CUSTOM,
        },
    }
}
