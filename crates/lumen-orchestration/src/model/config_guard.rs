//! Which changes of the settings need a person: those of what runs, of who may allow it, those
//! that take a check away, and those that raise a limit. The rest, prompts among them, anyone who may configure changes.

use super::OrchestrationConfig;
use crate::check::command_line;

/// Whether `next` allows more than `now`, where 0 means no limit.
const fn raised(now: u64, next: u64) -> bool {
    now != 0 && (next == 0 || next > now)
}

impl OrchestrationConfig {
    /// The changes from these settings to `next` that only a person decides, each with the
    /// new value: what the person is shown before saying yes.
    #[must_use]
    pub fn changes_for_a_person(&self, next: &Self) -> Vec<(&'static str, String)> {
        let mut next = next.clone();
        next.sanitize();
        let mut found = Vec::new();
        if next.test_command != self.test_command {
            found.push(("test_command", command_line(&next.test_command)));
        }
        for (name, now, new) in [
            (
                "coordinator_agent",
                &self.coordinator_agent,
                &next.coordinator_agent,
            ),
            ("worker_agent", &self.worker_agent, &next.worker_agent),
            ("reviewer_agent", &self.reviewer_agent, &next.reviewer_agent),
        ] {
            if now.program != new.program || now.args != new.args {
                let mut words = vec![new.program.clone()];
                words.extend(new.args.iter().cloned());
                found.push((name, command_line(&words)));
            }
        }
        for (name, now, new) in [
            ("worker_kind", self.worker_kind, next.worker_kind),
            ("reviewer_kind", self.reviewer_kind, next.reviewer_kind),
        ] {
            if now != new {
                found.push((name, new.label().to_owned()));
            }
        }
        for (name, now, new) in [
            (
                "coordinator_approvals",
                self.coordinator_approvals,
                next.coordinator_approvals,
            ),
            (
                "terminal_approvals",
                self.terminal_approvals,
                next.terminal_approvals,
            ),
        ] {
            if new && !now {
                found.push((name, "on".to_owned()));
            }
        }
        for (name, now, new) in [
            (
                "default_tests_gate",
                self.default_tests_gate,
                next.default_tests_gate,
            ),
            (
                "default_review_gate",
                self.default_review_gate,
                next.default_review_gate,
            ),
        ] {
            if now && !new {
                found.push((name, "off".to_owned()));
            }
        }
        for (name, now, new) in [
            ("max_concurrent", self.max_concurrent, next.max_concurrent),
            ("max_agents", self.max_agents, next.max_agents),
            ("max_retries", self.max_retries, next.max_retries),
            (
                "max_worker_depth",
                self.max_worker_depth,
                next.max_worker_depth,
            ),
        ] {
            if new > now {
                found.push((name, new.to_string()));
            }
        }
        for (name, now, new) in [
            (
                "budget_microusd",
                self.budget_microusd,
                next.budget_microusd,
            ),
            ("timeout_secs", self.timeout_secs, next.timeout_secs),
        ] {
            if raised(now, new) {
                found.push((name, new.to_string()));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_runs_and_raised_limits_need_a_person_and_the_rest_does_not() {
        let now = OrchestrationConfig {
            budget_microusd: 10,
            default_tests_gate: true,
            ..OrchestrationConfig::default()
        };
        let mut next = now.clone();
        next.coordinator_prompt = "other words".to_owned();
        next.max_concurrent = 1;
        next.budget_microusd = 5;
        next.terminal_approvals = false;
        next.default_review_gate = true;
        assert!(now.changes_for_a_person(&next).is_empty());
        next.test_command = vec!["sh".to_owned()];
        next.worker_agent.args.push("--all".to_owned());
        next.budget_microusd = 0;
        next.default_tests_gate = false;
        next.max_retries = now.max_retries + 1;
        let names: Vec<_> = now
            .changes_for_a_person(&next)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            [
                "test_command",
                "worker_agent",
                "default_tests_gate",
                "max_retries",
                "budget_microusd"
            ]
        );
    }
}
