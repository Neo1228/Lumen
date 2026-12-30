//! Seeded automations and snapshot scenes.

use super::*;

/// Deterministic scenes for captures (`lumen --scene automations`).
impl State {
    pub(super) const AUTOMATION_SCENE_NOW: u64 = 1_797_781_320;

    pub(super) fn seed_automations(&mut self) {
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
