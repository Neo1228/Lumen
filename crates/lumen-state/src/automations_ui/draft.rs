//! The automation editor draft: tabs, presets and fields.

use super::*;

/// Page tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AutomationTab {
    #[default]
    Automations,
    Runs,
}

impl AutomationTab {
    pub const ALL: [Self; 2] = [Self::Automations, Self::Runs];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Automations => "automations",
            Self::Runs => "runs",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Automations => "Automations",
            Self::Runs => "Runs",
        }
    }
}

/// Schedule presets offered by the editor's schedule builder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AutomationPreset {
    Hourly,
    #[default]
    Daily,
    Weekdays,
    Weekly,
    Custom,
}

impl AutomationPreset {
    pub const ALL: [Self; 5] = [
        Self::Hourly,
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Custom,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Hourly => "hourly",
            Self::Daily => "daily",
            Self::Weekdays => "weekdays",
            Self::Weekly => "weekly",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hourly => "Hourly",
            Self::Daily => "Daily",
            Self::Weekdays => "Weekdays",
            Self::Weekly => "Weekly",
            Self::Custom => "Custom cron",
        }
    }
}

/// Common IANA time zones offered by the schedule builder. The schedule grammar also accepts
/// any other IANA region in a custom schedule.
pub const AUTOMATION_ZONES: [&str; 12] = [
    "UTC",
    "America/Los_Angeles",
    "America/Denver",
    "America/Chicago",
    "America/New_York",
    "Europe/London",
    "Europe/Berlin",
    "Europe/Paris",
    "Asia/Seoul",
    "Asia/Tokyo",
    "Asia/Singapore",
    "Australia/Sydney",
];

/// Editable fields of the editor that can take typed keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AutomationField {
    #[default]
    Name,
    Prompt,
    Workspace,
    Precheck,
    Time,
    Custom,
    #[cfg(test)]
    None,
}

impl AutomationField {
    pub const ALL: [Self; 6] = [
        Self::Name,
        Self::Prompt,
        Self::Workspace,
        Self::Precheck,
        Self::Time,
        Self::Custom,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Prompt => "prompt",
            Self::Workspace => "workspace",
            Self::Precheck => "precheck",
            Self::Time => "time",
            Self::Custom => "custom",
            #[cfg(test)]
            Self::None => "none",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.slug() == slug)
    }

    pub const fn multi(self) -> bool {
        matches!(self, Self::Prompt)
    }
}

/// Draft inside the open editor dialog.
#[derive(Debug)]
pub struct AutomationDraft {
    /// Edited automation id; `None` while creating.
    pub id: Option<String>,
    pub name: TextField,
    pub prompt: TextField,
    pub workspace: TextField,
    pub precheck: TextField,
    pub preset: AutomationPreset,
    pub time: TextField,
    pub weekday: u8,
    pub custom: TextField,
    pub timezone: String,
    /// The zone the schedule was opened with, so cycling can come back to it.
    pub(super) opened_zone: String,
    /// `time` holds only the minute (Hourly), and `hour` remembers the hour it left behind.
    pub(super) minute_only: bool,
    pub(super) hour: u32,
    /// The cron text this dialog wrote into `custom`; replaced when the preset values change.
    pub(super) custom_seed: String,
    pub catchup: CatchUp,
    pub fresh_worktree: bool,
    /// Agent CLI id that runs the prompt; empty runs it in a Lumen chat.
    pub agent: String,
    pub field: AutomationField,
    pub error: Option<String>,
}

impl AutomationDraft {
    pub(super) fn new(cwd: &Path) -> Self {
        let mut time = field("09:00");
        time.move_doc_end(false);
        // "09:00" means the user's own morning; UTC only when the host does not name its zone.
        let zone =
            lumen_workspace::automations::local_zone_name().unwrap_or_else(|| "UTC".to_owned());
        Self {
            id: None,
            name: field(""),
            prompt: multi_field(),
            workspace: field(&cwd.to_string_lossy()),
            precheck: field(""),
            preset: AutomationPreset::Daily,
            weekday: 1,
            custom: field(""),
            time,
            timezone: zone.clone(),
            opened_zone: zone,
            minute_only: false,
            hour: 9,
            custom_seed: String::new(),
            catchup: CatchUp::Skip,
            fresh_worktree: false,
            agent: String::new(),
            field: AutomationField::Name,
            error: None,
        }
    }

    pub fn field(&self, field: AutomationField) -> &TextField {
        match field {
            AutomationField::Name => &self.name,
            AutomationField::Prompt => &self.prompt,
            AutomationField::Workspace => &self.workspace,
            AutomationField::Precheck => &self.precheck,
            AutomationField::Time => &self.time,
            AutomationField::Custom => &self.custom,
            #[cfg(test)]
            AutomationField::None => &self.name,
        }
    }

    pub fn field_mut(&mut self, field: AutomationField) -> &mut TextField {
        match field {
            AutomationField::Name => &mut self.name,
            AutomationField::Prompt => &mut self.prompt,
            AutomationField::Workspace => &mut self.workspace,
            AutomationField::Precheck => &mut self.precheck,
            AutomationField::Time => &mut self.time,
            AutomationField::Custom => &mut self.custom,
            #[cfg(test)]
            AutomationField::None => &mut self.name,
        }
    }

    /// Schedule text sent to the engine: `[TZ=zone] [CATCHUP=policy] <preset|cron>`.
    pub fn schedule_text(&self) -> String {
        let mut out = String::new();
        if !self.timezone.trim().eq_ignore_ascii_case("UTC") && !self.timezone.trim().is_empty() {
            out.push_str("TZ=");
            out.push_str(self.timezone.trim());
            out.push(' ');
        }
        if self.catchup != CatchUp::Skip {
            out.push_str("CATCHUP=");
            out.push_str(self.catchup.as_str());
            out.push(' ');
        }
        let (hour, minute) = self.clock().unwrap_or((self.hour, 0));
        match self.preset {
            AutomationPreset::Hourly => out.push_str(&format!("{minute} * * * *")),
            AutomationPreset::Daily => out.push_str(&format!("{minute} {hour} * * *")),
            AutomationPreset::Weekdays => out.push_str(&format!("{minute} {hour} * * 1-5")),
            AutomationPreset::Weekly => {
                out.push_str(&format!("{minute} {hour} * * {}", self.weekday.min(6)));
            }
            AutomationPreset::Custom => out.push_str(self.custom.text().trim()),
        }
        out
    }

    /// Hour and minute of the time field; `None` when the text is not one.
    pub(super) fn clock(&self) -> Option<(u32, u32)> {
        let text = self.time.text().trim();
        if self.minute_only {
            return plain_number(text, 59).map(|minute| (self.hour, minute));
        }
        let (hour, minute) = text.split_once(':')?;
        if minute.len() != 2 {
            return None;
        }
        Some((plain_number(hour, 23)?, plain_number(minute, 59)?))
    }

    /// Show `hour:minute` in the field, in the form `preset` edits.
    pub(super) fn show_clock(&mut self, hour: u32, minute: u32, minute_only: bool) {
        self.hour = hour;
        self.minute_only = minute_only;
        let text = if minute_only {
            format!("{minute:02}")
        } else {
            format_time(hour, minute)
        };
        self.time.set_text(&text);
        self.time.move_doc_end(false);
    }
}
