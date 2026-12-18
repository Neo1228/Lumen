//! Cron field grammar: the 5-field expression and the `HH:MM` / two-digit helpers shared with the presets.

use crate::error::WorkspaceError;
pub(super) fn parse_two_digits(value: &str, max: u32, label: &str) -> Result<u32, WorkspaceError> {
    let bytes = value.as_bytes();
    if bytes.len() != 2 || !bytes.iter().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid {label}: expected two digits, got '{value}'").into());
    }
    let number = u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0');
    if number > max {
        return Err(format!("{label} {number} out of range 0-{max}").into());
    }
    Ok(number)
}

pub(super) fn parse_hh_mm(value: &str) -> Result<(u32, u32), WorkspaceError> {
    let bytes = value.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[..2].iter().all(|byte| byte.is_ascii_digit())
        || !bytes[3..].iter().all(|byte| byte.is_ascii_digit())
    {
        return Err(format!("invalid time '{value}': expected HH:MM with two digits").into());
    }
    let hour = parse_two_digits(&value[..2], 23, "hour")?;
    let minute = parse_two_digits(&value[3..], 59, "minute")?;
    Ok((hour, minute))
}

const CRON_RANGES: [(u32, u32, &str); 5] = [
    (0, 59, "minute"),
    (0, 23, "hour"),
    (1, 31, "day-of-month"),
    (1, 12, "month"),
    (0, 7, "day-of-week"),
];

pub(super) fn validate_cron(raw: &str) -> Result<String, WorkspaceError> {
    let fields: Vec<&str> = raw.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(format!("invalid schedule '{raw}': expected a preset or 5 cron fields").into());
    }
    for (index, field) in fields.iter().enumerate() {
        let Some((min, max, name)) = CRON_RANGES.get(index) else {
            return Err(format!("invalid cron field position {index}").into());
        };
        expand_field(field, *min, *max)
            .map_err(|err| format!("invalid {name} field '{field}': {err}"))?;
    }
    Ok(fields.join(" "))
}

pub(super) fn expand_field(field: &str, min: u32, max: u32) -> Result<Vec<u32>, WorkspaceError> {
    if field.is_empty() {
        return Err(WorkspaceError::Message("field is empty".to_string()));
    }
    let mut values: Vec<u32> = Vec::new();
    for part in field.split(',') {
        if part.is_empty() {
            return Err(WorkspaceError::Message("empty comma list item".to_string()));
        }
        let (base, step, has_step) = match part.split_once('/') {
            Some((base, step_text)) => {
                if step_text.contains('/') {
                    return Err(format!("invalid step in '{part}'").into());
                }
                if step_text.is_empty() || !step_text.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(format!("invalid step '{step_text}'").into());
                }
                let step = step_text
                    .parse::<u32>()
                    .map_err(|_invalid| format!("invalid step '{step_text}'"))?;
                if step == 0 {
                    return Err(WorkspaceError::Message(
                        "step must be at least 1".to_string(),
                    ));
                }
                (base, step, true)
            }
            None => (part, 1, false),
        };
        let (start, end) = if base == "*" {
            (min, max)
        } else if let Some((start_text, end_text)) = base.split_once('-') {
            if end_text.contains('-') {
                return Err(format!("invalid range '{base}'").into());
            }
            let start = parse_bound(start_text, min, max)?;
            let end = parse_bound(end_text, min, max)?;
            if start > end {
                return Err(format!("range start {start} is greater than end {end}").into());
            }
            (start, end)
        } else {
            let value = parse_bound(base, min, max)?;
            if has_step {
                return Err(WorkspaceError::Message(
                    "step requires '*' or a range".to_string(),
                ));
            }
            (value, value)
        };
        let mut current = start;
        loop {
            values.push(current);
            if current >= end {
                break;
            }
            match current.checked_add(step) {
                Some(next) if next <= end => current = next,
                _ => break,
            }
        }
    }
    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        return Err(WorkspaceError::Message(
            "field matches no values".to_string(),
        ));
    }
    Ok(values)
}

fn parse_bound(raw: &str, min: u32, max: u32) -> Result<u32, WorkspaceError> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid value '{raw}'").into());
    }
    let value = raw
        .parse::<u32>()
        .map_err(|_invalid| format!("invalid value '{raw}'"))?;
    if value < min || value > max {
        return Err(format!("value {value} out of range {min}-{max}").into());
    }
    Ok(value)
}
