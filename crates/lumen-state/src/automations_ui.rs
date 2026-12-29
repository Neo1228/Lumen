//! Automations page UI state: list/runs tabs, editor dialog draft with schedule builder
//! (preset, time, weekday, IANA time zone, catch-up policy, fresh worktree per run), delete
//! confirmation and run-history navigation.

use std::path::Path;

use lumen_core::textfield::TextField;
use lumen_input::KeyInput;
use lumen_workspace::automations::{Automation, AutomationRun, CatchUp, RunStatus};

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use crate::workspaces::dialog::{field, multi_field};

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
    opened_zone: String,
    /// `time` holds only the minute (Hourly), and `hour` remembers the hour it left behind.
    minute_only: bool,
    hour: u32,
    /// The cron text this dialog wrote into `custom`; replaced when the preset values change.
    custom_seed: String,
    pub catchup: CatchUp,
    pub fresh_worktree: bool,
    /// Agent CLI id that runs the prompt; empty runs it in a Lumen chat.
    pub agent: String,
    pub field: AutomationField,
    pub error: Option<String>,
}

impl AutomationDraft {
    fn new(cwd: &Path) -> Self {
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
    fn clock(&self) -> Option<(u32, u32)> {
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
    fn show_clock(&mut self, hour: u32, minute: u32, minute_only: bool) {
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

/// Digits only, up to `max`: a cron step, range or list is not a plain number.
fn plain_number(text: &str, max: u32) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|value| *value <= max)
}

fn format_time(hour: u32, minute: u32) -> String {
    format!("{:02}:{:02}", hour.min(23), minute.min(59))
}

/// Parse a saved schedule into the editor draft parts.
fn split_schedule(schedule: &str) -> (String, CatchUp, String) {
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
fn preset_from_cron(cron: &str) -> (AutomationPreset, u32, u32, u8) {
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

/// Page state for Automations.
#[derive(Debug)]
pub(crate) struct AutomationsUi {
    pub tab: AutomationTab,
    pub selected: Option<String>,
    pub editor: Option<AutomationDraft>,
    pub delete_target: Option<String>,
    pub query: String,
}

impl Default for AutomationsUi {
    fn default() -> Self {
        Self {
            tab: AutomationTab::Automations,
            selected: None,
            editor: None,
            delete_target: None,
            query: String::new(),
        }
    }
}

/// One row of the Runs tab, resolved against the current automation definitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomationRunRow {
    pub run: AutomationRun,
    pub name: String,
    pub workspace: String,
    pub status_label: &'static str,
}

impl State {
    /// Open the Automations page.
    pub fn open_automations_page(&mut self) {
        self.note_feature("automations");
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(crate::pages::PageKind::Automations);
        self.set_focus(FocusArea::Chat);
        self.save();
    }

    /// Reload definitions from disk (the page's refresh button).
    pub fn refresh_automations(&mut self) {
        self.automation.automations = lumen_workspace::automations::load(&self.host.data_dir);
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.automations_refreshed"));
    }

    pub fn automation_tab(&self) -> AutomationTab {
        self.pages.automations.tab
    }

    pub fn set_automation_tab(&mut self, tab: AutomationTab) {
        self.pages.automations.tab = tab;
        self.pages.automations.delete_target = None;
    }

    /// Display name of an automation by id (the id itself when it is gone).
    pub fn automation_name(&self, id: &str) -> String {
        self.automation
            .automations
            .items
            .iter()
            .find(|item| item.id == id)
            .map_or_else(|| id.to_owned(), |item| item.name.clone())
    }

    pub fn automation_selected(&self) -> Option<&str> {
        self.pages.automations.selected.as_deref()
    }

    pub fn automation_select(&mut self, id: Option<String>) {
        self.pages.automations.selected = id;
    }

    pub fn automation_query(&self) -> &str {
        &self.pages.automations.query
    }

    /// Saved automations matching the page search query (name, schedule, workspace, prompt).
    pub fn automation_rows(&self) -> Vec<Automation> {
        let query = self.pages.automations.query.trim().to_lowercase();
        self.automation
            .automations
            .items
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.workspace.to_lowercase().contains(&query)
                    || item.schedule.to_lowercase().contains(&query)
                    || item.prompt.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    pub fn automation_editor_open(&self) -> bool {
        self.pages.automations.editor.is_some()
    }

    pub fn automation_editor(&self) -> Option<&AutomationDraft> {
        self.pages.automations.editor.as_ref()
    }

    pub fn automation_editor_open_create(&mut self) {
        self.pages.automations.editor = Some(AutomationDraft::new(&self.ws.cwd));
        self.pages.automations.selected = None;
    }

    pub fn automation_editor_open_edit(&mut self, id: &str) {
        let Some(item) = self
            .automation
            .automations
            .items
            .iter()
            .find(|item| item.id == id)
            .cloned()
        else {
            return;
        };
        let mut draft = AutomationDraft::new(&self.ws.cwd);
        draft.id = Some(item.id.clone());
        draft.name = field(&item.name);
        draft.prompt = multi_field();
        draft.prompt.set_text(&item.prompt);
        draft.prompt.move_doc_end(false);
        draft.workspace = field(&item.workspace);
        draft.precheck = field(&item.precheck);
        let (zone, catchup, cron) = split_schedule(&item.schedule);
        let (preset, hour, minute, weekday) = preset_from_cron(&cron);
        draft.opened_zone = zone.clone();
        draft.timezone = zone;
        draft.catchup = catchup;
        draft.preset = preset;
        draft.weekday = weekday;
        draft.show_clock(hour, minute, preset == AutomationPreset::Hourly);
        if preset == AutomationPreset::Custom {
            draft.custom = field(&cron);
        }
        draft.fresh_worktree = item.fresh_worktree;
        draft.agent = item.agent.clone();
        self.pages.automations.editor = Some(draft);
        self.pages.automations.selected = Some(item.id);
    }

    pub fn automation_editor_close(&mut self) {
        self.pages.automations.editor = None;
    }

    pub fn automation_editor_draft_mut(&mut self) -> Option<&mut AutomationDraft> {
        self.pages.automations.editor.as_mut()
    }

    pub fn automation_editor_set_preset(&mut self, preset: AutomationPreset) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            let previous = draft.preset;
            draft.preset = preset;
            draft.error = None;
            if preset == AutomationPreset::Custom {
                let unedited =
                    draft.custom.is_empty() || draft.custom.text() == draft.custom_seed.as_str();
                if unedited {
                    let (hour, minute) = draft.clock().unwrap_or((draft.hour, 0));
                    let seed = match previous {
                        AutomationPreset::Hourly => format!("{minute} * * * *"),
                        AutomationPreset::Weekdays => format!("{minute} {hour} * * 1-5"),
                        AutomationPreset::Weekly => {
                            format!("{minute} {hour} * * {}", draft.weekday)
                        }
                        _ => format!("{minute} {hour} * * *"),
                    };
                    draft.custom.set_text(&seed);
                    draft.custom.move_doc_end(false);
                    draft.custom_seed = seed;
                }
                return;
            }
            let minute_only = preset == AutomationPreset::Hourly;
            if minute_only != draft.minute_only
                && let Some((hour, minute)) = draft.clock()
            {
                draft.show_clock(hour, minute, minute_only);
            } else {
                draft.minute_only = minute_only;
            }
        }
    }

    pub fn automation_editor_set_timezone(&mut self, zone: &str) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.timezone = zone.to_owned();
            draft.error = None;
        }
    }

    /// The time zones the editor offers: the host's, [`AUTOMATION_ZONES`] and the one the
    /// schedule was opened with.
    #[must_use]
    pub fn automation_zone_options(&self) -> Vec<String> {
        let mut zones: Vec<String> = lumen_workspace::automations::local_zone_name()
            .into_iter()
            .filter(|zone| !AUTOMATION_ZONES.contains(&zone.as_str()))
            .collect();
        zones.extend(AUTOMATION_ZONES.iter().map(|zone| (*zone).to_owned()));
        if let Some(draft) = self.pages.automations.editor.as_ref()
            && !zones.contains(&draft.opened_zone)
        {
            zones.push(draft.opened_zone.clone());
        }
        zones
    }

    /// The draft's time zone (empty without an open editor).
    #[must_use]
    pub fn automation_editor_timezone(&self) -> String {
        self.pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.timezone.clone())
            .unwrap_or_default()
    }

    /// The draft's agent id (empty: Lumen chat).
    #[must_use]
    pub fn automation_editor_agent(&self) -> String {
        self.pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.agent.clone())
            .unwrap_or_default()
    }

    pub fn automation_editor_set_agent(&mut self, agent: &str) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.agent = agent.to_owned();
            draft.error = None;
        }
    }

    /// Step the time zone through [`Self::automation_zone_options`].
    pub fn automation_editor_cycle_timezone(&mut self, delta: i32) {
        let zones = self.automation_zone_options();
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            let current = zones
                .iter()
                .position(|zone| *zone == draft.timezone)
                .unwrap_or(0) as i32;
            let next = (current + delta).rem_euclid(zones.len() as i32) as usize;
            if let Some(zone) = zones.get(next) {
                draft.timezone.clone_from(zone);
            }
            draft.error = None;
        }
    }

    pub fn automation_editor_set_catchup(&mut self, catchup: CatchUp) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.catchup = catchup;
            draft.error = None;
        }
    }

    /// Agent choices for the editor: Lumen chat (empty id) first, then every installed agent CLI
    /// (and the draft's current agent, so a CLI that went missing is still shown).
    pub fn automation_agent_options(&self) -> Vec<(String, String)> {
        let current = self
            .pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.agent.clone())
            .unwrap_or_default();
        let mut out = vec![(
            String::new(),
            crate::i18n::tr("chat_agents.automations.agent_chat"),
        )];
        for cli in self.agent_clis() {
            if cli.status.path().is_some() || cli.id == current {
                out.push((cli.id.to_owned(), cli.name.to_owned()));
            }
        }
        out
    }

    /// Label of the draft's agent.
    pub fn automation_editor_agent_label(&self) -> String {
        let agent = self
            .pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.agent.as_str())
            .unwrap_or_default();
        self.automation_agent_options()
            .into_iter()
            .find(|(id, _)| id == agent)
            .map_or_else(|| agent.to_owned(), |(_, label)| label)
    }

    pub fn automation_editor_cycle_agent(&mut self, delta: i32) {
        let options = self.automation_agent_options();
        let Some(draft) = self.pages.automations.editor.as_mut() else {
            return;
        };
        let at = options
            .iter()
            .position(|(id, _)| *id == draft.agent)
            .unwrap_or(0);
        let len = options.len().max(1) as i32;
        let next = (at as i32 + delta).rem_euclid(len) as usize;
        if let Some((id, _)) = options.get(next) {
            draft.agent = id.clone();
        }
        draft.error = None;
    }

    pub fn automation_editor_set_fresh_worktree(&mut self, fresh: bool) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.fresh_worktree = fresh;
        }
    }

    pub fn automation_editor_toggle_fresh_worktree(&mut self) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.fresh_worktree = !draft.fresh_worktree;
        }
    }

    pub fn automation_editor_set_weekday(&mut self, weekday: u8) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.weekday = weekday.min(6);
        }
    }

    /// Adjust the editor's time by `delta` minutes: the minute alone for Hourly, else the
    /// clock time. Both wrap.
    pub fn automation_editor_step_time(&mut self, delta_minutes: i32) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            let (hour, minute) = draft.clock().unwrap_or((draft.hour, 0));
            if draft.minute_only {
                let minute = (minute as i32 + delta_minutes).rem_euclid(60) as u32;
                draft.show_clock(hour, minute, true);
            } else {
                let total = (hour as i32 * 60 + minute as i32 + delta_minutes).rem_euclid(24 * 60);
                draft.show_clock((total / 60) as u32, (total % 60) as u32, false);
            }
            draft.error = None;
        }
    }

    /// Save the open editor draft (create or update), closing the dialog on success.
    pub fn automation_editor_save(&mut self) {
        let Some(draft) = self.pages.automations.editor.as_mut() else {
            return;
        };
        if draft.preset != AutomationPreset::Custom && draft.clock().is_none() {
            draft.error = Some(crate::i18n::tr(if draft.minute_only {
                "fixup.depth.automation.bad_minute"
            } else {
                "fixup.depth.automation.bad_time"
            }));
            draft.field = AutomationField::Time;
            return;
        }
        let name = draft.name.text().to_owned();
        let prompt = draft.prompt.text().to_owned();
        let workspace = draft.workspace.text().to_owned();
        let precheck = draft.precheck.text().to_owned();
        let schedule = draft.schedule_text();
        let fresh = draft.fresh_worktree;
        let agent = draft.agent.clone();
        let editing = draft.id.clone();
        let result = match &editing {
            Some(id) => lumen_workspace::automations::update(
                &mut self.automation.automations,
                id,
                &name,
                &schedule,
                &workspace,
                &prompt,
                &precheck,
                fresh,
            ),
            None => lumen_workspace::automations::add_with_options(
                &mut self.automation.automations,
                &name,
                &schedule,
                &workspace,
                &prompt,
                &precheck,
                fresh,
            ),
        }
        .and_then(|mut item| {
            lumen_workspace::automations::set_agent(
                &mut self.automation.automations,
                &item.id,
                &agent,
            )?;
            item.agent = agent.clone();
            lumen_workspace::automations::save(&self.automation.automations)?;
            Ok(item)
        });
        match result {
            Ok(item) => {
                self.pages.automations.editor = None;
                self.pages.automations.delete_target = None;
                self.pages.automations.tab = AutomationTab::Automations;
                self.pages.automations.selected = Some(item.id.clone());
                // A new automation is saved off; say so, or it looks scheduled.
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    if item.enabled {
                        "state.msg.automation_saved_name"
                    } else {
                        "fixup.depth.automation.saved_off"
                    },
                    &[("name", crate::i18n::Arg::Str(&item.name))],
                ));
                self.save();
            }
            Err(err) => {
                if let Some(draft) = self.pages.automations.editor.as_mut() {
                    draft.error = Some(crate::error_text::localize(&err.to_string()));
                }
            }
        }
    }

    /// Ask for confirmation before deleting `id`; the page draws the confirmation dialog.
    pub fn automation_request_delete(&mut self, id: &str) {
        self.pages.automations.delete_target = Some(id.to_owned());
        if !self.settings_ui().prefs().confirm_delete_automation {
            self.automation_confirm_delete();
        }
    }

    pub fn automation_delete_target(&self) -> Option<&str> {
        self.pages.automations.delete_target.as_deref()
    }

    pub fn automation_cancel_delete(&mut self) {
        self.pages.automations.delete_target = None;
    }

    pub fn automation_confirm_delete(&mut self) {
        let Some(id) = self.pages.automations.delete_target.take() else {
            return;
        };
        match lumen_workspace::automations::remove(&mut self.automation.automations, &id)
            .and_then(|()| lumen_workspace::automations::save(&self.automation.automations))
        {
            Ok(()) => {
                if self.pages.automations.selected.as_deref() == Some(id.as_str()) {
                    self.pages.automations.selected = None;
                }
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.automation_deleted_id",
                    &[("id", crate::i18n::Arg::Str(&id))],
                ));
                self.save();
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[("err", crate::i18n::Arg::Str(&err.to_string()))],
                ))
            }
        }
    }

    /// Run history newest first, resolved with automation names and launch workspaces.
    pub fn automation_runs(&self) -> Vec<AutomationRunRow> {
        lumen_workspace::automations::history(&self.host.data_dir, 100)
            .into_iter()
            .rev()
            .map(|run| {
                let status_label = status_label(&run.status);
                let item = self
                    .automation
                    .automations
                    .items
                    .iter()
                    .find(|item| item.id == run.automation_id);
                let name = item.map_or_else(|| run.automation_id.clone(), |item| item.name.clone());
                let workspace = match item {
                    Some(item) => {
                        lumen_workspace::automations::workspace_for_run(item, &run.detail)
                    }
                    None => String::new(),
                };
                AutomationRunRow {
                    run,
                    name,
                    workspace,
                    status_label,
                }
            })
            .collect()
    }

    /// True while an automation precheck/run job is in flight (the Rerun action waits).
    pub fn automation_rerunning(&self) -> bool {
        self.automation.automation_job.is_some()
    }

    /// Rerun a recorded automation from its run row. Missing automations or workspaces surface
    /// the same inline error as Run now instead of failing silently.
    pub fn automation_run_rerun(&mut self, index: usize) -> bool {
        if self.automation_rerunning() {
            return false;
        }
        let runs = self.automation_runs();
        let Some(row) = runs.get(index) else {
            return false;
        };
        let id = row.run.automation_id.clone();
        if !self
            .automation
            .automations
            .items
            .iter()
            .any(|item| item.id == id)
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.automation_error_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&crate::i18n::tr(
                        "fixup.automations.run.automation_missing",
                    ))),
                )],
            ));
            return false;
        }
        self.run_automation_now(&id);
        true
    }

    /// Open the workspace a recorded run launched in (or its configured workspace).
    pub fn automation_run_open(&mut self, index: usize) -> bool {
        let runs = self.automation_runs();
        let Some(row) = runs.get(index) else {
            return false;
        };
        if row.workspace.is_empty() || !Path::new(&row.workspace).is_dir() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.that_run_workspace_is_no_longer_available",
            ));
            return false;
        }
        self.close_page();
        self.open_workspace_row(&row.workspace);
        true
    }

    /// Editing keys for the open Automations page; true when consumed.
    pub(crate) fn automation_page_key(&mut self, key: &KeyInput) -> bool {
        if self.pages.automations.editor.is_none() && self.pages.automations.delete_target.is_none()
        {
            return false;
        }
        if matches!(key, KeyInput::Escape) {
            if self.pages.automations.editor.is_some() {
                self.pages.automations.editor = None;
            } else {
                self.pages.automations.delete_target = None;
            }
            return true;
        }
        let Some(draft) = self.pages.automations.editor.as_mut() else {
            return true;
        };
        let focused = draft.field;
        crate::composer_field::field::edit_field_key(draft.field_mut(focused), key)
    }

    /// Resolve a view key like `automation.field.name` to the open draft's field.
    pub(crate) fn automation_field_key(key: &str) -> Option<AutomationField> {
        let slug = key.strip_prefix("automation.field.")?;
        AutomationField::from_slug(slug)
    }

    pub fn automation_editor_field(&self, field: AutomationField) -> Option<&TextField> {
        self.pages
            .automations
            .editor
            .as_ref()
            .map(|draft| draft.field(field))
    }

    pub fn automation_editor_field_mut(
        &mut self,
        field: AutomationField,
    ) -> Option<&mut TextField> {
        self.pages
            .automations
            .editor
            .as_mut()
            .map(|draft| draft.field_mut(field))
    }

    pub fn automation_editor_focus_field(&mut self, field: AutomationField) {
        if let Some(draft) = self.pages.automations.editor.as_mut() {
            draft.field = field;
        }
    }
}

fn status_label(status: &RunStatus) -> &'static str {
    match status {
        RunStatus::Ready => "Ready",
        RunStatus::SkippedPrecheck => "Skipped · precheck",
        RunStatus::SkippedSleeping => "Skipped · sleeping",
        RunStatus::SkippedArchived => "Skipped · archived",
        RunStatus::Failed => "Failed",
        RunStatus::Dispatching => "Launching",
        RunStatus::Dispatched => "Launched",
        RunStatus::DispatchFailed => "Launch failed",
        RunStatus::Completed => "Completed",
        RunStatus::Other(_) => "Other",
    }
}

/// Seeded run-log lines of the automations scene.
fn scene_run_lines(workspace: &str, now: u64) -> [String; 6] {
    let run = |id: &str, started: u64, status: &str, detail: &str| {
        serde_json::json!({
            "automation_id": id,
            "started_unix": started,
            "status": status,
            "detail": detail,
        })
        .to_string()
    };
    use crate::scenes::{
        RUN_AUDIT_PROMPT as AUDIT, RUN_RELEASE_PROMPT as RELEASE, RUN_TRIAGE_PROMPT as TRIAGE,
    };
    [
        run(
            "nightly-audit",
            now - 30 * 3600,
            "ready",
            &format!("workspace={workspace} prompt={AUDIT}"),
        ),
        run(
            "triage-issues",
            now - 18 * 3600,
            "skipped_precheck",
            "precheck failed (exit code 1): no package.json",
        ),
        run(
            "weekly-release-notes",
            now - 3 * 86_400,
            "ready",
            &format!("workspace={workspace} prompt={RELEASE}"),
        ),
        run(
            "nightly-audit",
            now - 7 * 3600,
            "ready",
            &format!("workspace={workspace} prompt={AUDIT}"),
        ),
        run(
            "triage-issues",
            now - 3 * 3600,
            "failed",
            "fresh worktree failed: fatal: not a git repository",
        ),
        run(
            "triage-issues",
            now - 42 * 60,
            "ready",
            &format!("workspace={workspace} prompt={TRIAGE}"),
        ),
    ]
}

/// Deterministic scenes for captures (`lumen --scene automations`).
impl State {
    const AUTOMATION_SCENE_NOW: u64 = 1_797_781_320;

    fn seed_automations(&mut self) {
        use lumen_workspace::automations::{Automation, AutomationStore};
        let now = Self::AUTOMATION_SCENE_NOW;
        self.pin_scene_clock(now);
        let workspace = self.ws.cwd.display().to_string();
        let mut items = vec![
            Automation {
                id: "nightly-audit".to_owned(),
                name: "Nightly dependency audit".to_owned(),
                schedule: "TZ=America/New_York CATCHUP=once 0 9 * * 1-5".to_owned(),
                workspace: workspace.clone(),
                prompt: "Audit dependency advisories and open a PR for safe updates.".to_owned(),
                precheck: "test -f package.json".to_owned(),
                enabled: true,
                last_run_unix: Some(now - 7 * 3600),
                fresh_worktree: true,
                agent: String::new(),
            },
            Automation {
                id: "triage-issues".to_owned(),
                name: "Triage new issues".to_owned(),
                schedule: "TZ=UTC CATCHUP=skip 30 * * * *".to_owned(),
                workspace: workspace.clone(),
                prompt: "Label new issues and route them to the right owner.".to_owned(),
                precheck: String::new(),
                enabled: true,
                last_run_unix: Some(now - 42 * 60),
                fresh_worktree: false,
                agent: String::new(),
            },
            Automation {
                id: "weekly-release-notes".to_owned(),
                name: "Weekly release notes draft".to_owned(),
                schedule: "TZ=Europe/London CATCHUP=all 0 16 * * 5".to_owned(),
                workspace: workspace.clone(),
                prompt: "Draft release notes from merged pull requests.".to_owned(),
                precheck: String::new(),
                enabled: false,
                last_run_unix: Some(now - 3 * 86_400),
                fresh_worktree: false,
                agent: String::new(),
            },
        ];
        if items.iter().all(|item| item.id != "flaky-test-sweep") {
            items.push(Automation {
                id: "flaky-test-sweep".to_owned(),
                name: "Flaky test sweep".to_owned(),
                schedule: "TZ=Asia/Seoul 15 2 * * *".to_owned(),
                workspace: workspace.clone(),
                prompt: "Re-run flaky tests and file a summary.".to_owned(),
                precheck: String::new(),
                enabled: false,
                last_run_unix: None,
                fresh_worktree: true,
                agent: String::new(),
            });
        }
        let _ = std::fs::create_dir_all(&self.host.data_dir);
        self.automation.automations = AutomationStore {
            data_dir: self.host.data_dir.clone(),
            items,
        };
        let _ = lumen_workspace::automations::save(&self.automation.automations);
        let lines = scene_run_lines(&workspace, now);
        let _ = std::fs::write(
            self.host.data_dir.join("automations.runs.jsonl"),
            format!("{}\n", lines.join("\n")),
        );
    }

    pub(crate) fn scene_automations(&mut self) {
        self.seed_automations();
        self.open_automations_page();
    }

    pub(crate) fn scene_automations_empty(&mut self) {
        use lumen_workspace::automations::AutomationStore;
        self.pin_scene_clock(Self::AUTOMATION_SCENE_NOW);
        self.automation.automations = AutomationStore {
            data_dir: self.host.data_dir.clone(),
            items: Vec::new(),
        };
        let _ = lumen_workspace::automations::save(&self.automation.automations);
        let _ = std::fs::write(self.host.data_dir.join("automations.runs.jsonl"), "");
        self.open_automations_page();
    }

    pub(crate) fn scene_automations_runs(&mut self) {
        self.seed_automations();
        self.open_automations_page();
        self.set_automation_tab(AutomationTab::Runs);
    }

    pub(crate) fn scene_automations_editor(&mut self) {
        self.seed_automations();
        self.open_automations_page();
        self.automation_editor_open_edit("nightly-audit");
        self.automation_editor_set_timezone("America/New_York");
        self.automation_editor_set_catchup(CatchUp::Once);
        self.automation_editor_set_fresh_worktree(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_text_composes_zone_catchup_and_cron() {
        let mut draft = AutomationDraft::new(Path::new("/work"));
        draft.preset = AutomationPreset::Daily;
        draft.time.set_text("09:30");
        draft.timezone = "America/New_York".to_owned();
        draft.catchup = CatchUp::Once;
        assert_eq!(
            draft.schedule_text(),
            "TZ=America/New_York CATCHUP=once 30 9 * * *"
        );
        draft.preset = AutomationPreset::Hourly;
        draft.catchup = CatchUp::Skip;
        draft.timezone = "UTC".to_owned();
        assert_eq!(draft.schedule_text(), "30 * * * *");
        draft.preset = AutomationPreset::Weekly;
        draft.weekday = 5;
        assert_eq!(draft.schedule_text(), "30 9 * * 5");
        draft.preset = AutomationPreset::Custom;
        draft.custom.set_text("0 12 * * 1-5");
        assert_eq!(draft.schedule_text(), "0 12 * * 1-5");
    }
}
