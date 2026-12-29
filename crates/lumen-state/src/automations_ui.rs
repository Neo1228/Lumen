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

mod draft;
mod scenes;
mod schedule;
mod state;
pub use draft::{
    AUTOMATION_ZONES, AutomationDraft, AutomationField, AutomationPreset, AutomationTab,
};
use schedule::{format_time, plain_number, preset_from_cron, split_schedule};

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
