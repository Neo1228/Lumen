//! The start form with a plan to read, for renders and tests.

use super::*;

impl State {
    /// The same plan for a test to read.
    #[cfg(any(test, feature = "test-support"))]
    pub fn orchestration_seed_plan(&mut self) {
        self.scene_orchestration_start();
    }

    /// The form with a plan to read, painted for renders.
    pub(crate) fn scene_orchestration_start(&mut self) {
        self.fleet.orchestration.run = None;
        self.fleet.orchestration.runs.clear();
        self.route_to_page(crate::PageKind::Orchestration);
        let task = |id: &str, title: &str, prompt: &str, deps: &[&str]| TaskSpec {
            id: id.to_owned(),
            title: title.to_owned(),
            prompt: prompt.to_owned(),
            deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let tests = |line: &str| GateSpec::Tests {
            command: line.split(' ').map(str::to_owned).collect(),
        };
        let mut tasks = vec![
            task(
                "retry",
                "Retry failed uploads",
                "Retry with backoff in src/upload/retry.rs",
                &[],
            ),
            task(
                "resume",
                "Resume after restart",
                "Store the offset and continue",
                &["retry"],
            ),
        ];
        tasks[0].gates = vec![tests("cargo test --offline upload")];
        tasks[1].agent = "codex".to_owned();
        // Shown as `rm -rf 'target/uploads‹U+202E›gol.tmp'`: the reversing character is spelled out.
        tasks[1].gates = vec![tests("rm -rf target/uploads\u{202e}gol.tmp")];
        let mut goal = TextField::default();
        goal.set_text(
            "Make uploads survive a dropped connection\nKeep the progress bar where it stopped",
        );
        self.fleet.orchestration.start = StartForm {
            open: true,
            goal,
            prompts: prompt_fields(&tasks),
            reviews: review(&tasks, &OrchestrationConfig::default()),
            gated: true,
            budget_microusd: 5_000_000,
            agents: 3,
            phase: Phase::Review((tasks, None)),
            ..StartForm::default()
        };
    }
}
