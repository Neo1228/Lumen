use super::*;

#[test]
fn seeded_registry_discovers_cross_framework_agents() {
    let platform = Platform::seeded();
    let ads = platform.discover(Discovery {
        capability: Some("ad-copy"),
        framework: None,
    });
    assert_eq!(ads.len(), 2);
    assert!(
        ads.iter()
            .any(|c| c.framework == AgentFramework::ClaudeCode)
    );
    assert!(ads.iter().any(|c| c.framework == AgentFramework::Codex));
    let native = platform.discover(Discovery {
        capability: None,
        framework: Some(AgentFramework::Native),
    });
    assert_eq!(native.len(), 1);
}

#[test]
fn scripted_run_waits_for_write_approval_and_then_completes() {
    let mut platform = Platform::scripted();
    assert_eq!(platform.approvals.len(), 1);
    let approval = match platform.approvals.first() {
        Some(a) => a.id,
        None => return,
    };
    let outcome = platform.approve(approval);
    assert!(matches!(outcome, Ok(ToolOutcome::Verified(_))));
    assert!(platform.approvals.is_empty());
    assert!(matches!(
        platform.approve(approval),
        Err(Error::InvalidApproval)
    ));
    let Some(run_id) = platform.runs.first().map(|r| r.id) else {
        return;
    };
    for _ in 0..3 {
        let _ = platform.step_run(run_id);
    }
    let status = platform.run(run_id).map(|r| r.status);
    assert!(matches!(status, Some(RunStatus::Completed)));
    assert!(platform.traces.iter().any(|t| matches!(
        t.kind,
        TraceKind::Tool {
            decision: PolicyDecision::Deny {
                rule: "net.deny",
                ..
            },
            outcome: ToolOutcome::Denied,
            ..
        }
    )));
    assert!(platform.total_cost().0 > 0);
    assert!(platform.workspace_cost(WorkspaceId(1)).0 > 0);
}

#[test]
fn rejecting_an_approval_records_no_write_and_allows_next_step() {
    let mut platform = Platform::scripted();
    let Some(approval) = platform.approvals.first().map(|a| a.id) else {
        return;
    };
    assert!(platform.reject(approval).is_ok());
    assert!(platform.approvals.is_empty());
    assert!(
        platform
            .traces
            .iter()
            .any(|t| matches!(t.kind, TraceKind::Rejected(_)))
    );
    assert!(platform.traces.iter().any(|t| matches!(
        t.kind,
        TraceKind::Tool {
            outcome: ToolOutcome::Rejected,
            ..
        }
    )));
}

#[test]
fn sandbox_blocks_out_of_scope_egress_even_without_policy() {
    let platform = Platform::seeded();
    let Some(agent) = platform.agent(AgentId(1)).cloned() else {
        return;
    };
    let sandbox = SandboxExecutor;
    assert!(matches!(
        sandbox.execute(
            &agent,
            &ToolCall::HttpGet {
                url: "https://evil.invalid/x".into()
            }
        ),
        Err(Error::Scope)
    ));
    assert!(matches!(
        sandbox.execute(
            &agent,
            &ToolCall::ReadFile {
                path: ".env".into()
            }
        ),
        Err(Error::Scope)
    ));
    assert!(matches!(
        sandbox.execute(
            &agent,
            &ToolCall::HttpGet {
                url: "https://docs.internal/x".into()
            }
        ),
        Ok(ToolOutcome::Verified(_))
    ));
}

#[test]
fn cancel_and_emergency_stop_stop_active_runs() {
    let mut platform = Platform::seeded();
    let Ok(run_id) = platform.start_scripted_run(WorkspaceId(1), AgentId(1), "ad-copy") else {
        return;
    };
    assert!(platform.cancel_run(run_id).is_ok());
    assert!(matches!(
        platform.run(run_id).map(|r| r.status),
        Some(RunStatus::Cancelled)
    ));
    let Ok(run_two) = platform.start_scripted_run(WorkspaceId(2), AgentId(3), "commerce-ops")
    else {
        return;
    };
    platform.emergency_stop();
    assert!(matches!(
        platform.run(run_two).map(|r| r.status),
        Some(RunStatus::Stopped)
    ));
    assert!(matches!(
        platform.start_scripted_run(WorkspaceId(1), AgentId(1), "ad-copy"),
        Err(Error::Stopped)
    ));
    platform.resume_after_stop();
    assert!(
        platform
            .start_scripted_run(WorkspaceId(1), AgentId(1), "ad-copy")
            .is_ok()
    );
}

#[test]
fn scope_checks_reject_wrong_workspace_and_unknown_skill() {
    let mut platform = Platform::seeded();
    assert!(matches!(
        platform.start_scripted_run(WorkspaceId(2), AgentId(1), "ad-copy"),
        Err(Error::Scope)
    ));
    assert!(matches!(
        platform.start_scripted_run(WorkspaceId(1), AgentId(1), "nope"),
        Err(Error::Scope)
    ));
}

#[test]
fn approval_that_the_sandbox_refuses_does_not_strand_the_run() {
    let mut platform = Platform::scripted();
    let approval = platform.approvals[0].id;
    let run_id = platform.approvals[0].run_id;
    // Scope shrinks between the policy decision and the approval.
    for agent in &mut platform.agents {
        agent.sandbox.fs_write.clear();
    }
    let outcome = platform.approve(approval);
    assert_eq!(outcome, Ok(ToolOutcome::Denied));
    assert!(platform.pending.is_empty() && platform.approvals.is_empty());
    let run = platform.run(run_id).map(|r| r.status);
    assert_ne!(run, Some(RunStatus::AwaitingApproval));
    assert!(platform.traces.iter().any(|t| matches!(
        t.kind,
        TraceKind::Tool {
            outcome: ToolOutcome::Denied,
            ..
        }
    )));
}

#[test]
fn sandbox_and_policy_agree_on_url_and_path_tricks() {
    let platform = Platform::seeded();
    let agent = &platform.agents[0];
    for url in [
        "http://evil.invalid\\@docs.internal/",
        "https://docs.internal /x",
    ] {
        let call = ToolCall::HttpGet { url: url.into() };
        assert_eq!(
            SandboxExecutor.execute(agent, &call),
            Err(Error::Scope),
            "{url}"
        );
    }
    let blocked = ToolCall::ReadFile {
        path: ".ENV".into(),
    };
    assert_eq!(SandboxExecutor.execute(agent, &blocked), Err(Error::Scope));
}

#[test]
fn long_run_history_traces_and_cost_records_stay_bounded_with_exact_totals() {
    let mut platform = Platform::seeded();
    for workspace in &mut platform.workspaces {
        workspace.max_cost_usd = Usd(1_000_000_000);
    }
    for agent in &mut platform.agents {
        agent.sandbox.max_cost_usd = Usd(1_000_000_000);
    }
    const RUNS: usize = 1100;
    let mut completed = 0usize;
    for _ in 0..RUNS {
        let Ok(run_id) = platform.start_scripted_run(WorkspaceId(1), AgentId(1), "ad-copy") else {
            panic!("run start failed");
        };
        for _ in 0..20 {
            if matches!(
                platform.run(run_id).map(|run| run.status),
                Some(RunStatus::Completed)
            ) {
                completed += 1;
                break;
            }
            match platform.step_run(run_id) {
                Ok(StepOutcome::Completed) => {
                    completed += 1;
                    break;
                }
                Ok(StepOutcome::Waiting(approval)) => {
                    assert!(platform.approve(approval).is_ok());
                }
                Ok(StepOutcome::Executed(_)) | Ok(StepOutcome::Denied) | Ok(StepOutcome::Noop) => {}
                other => panic!("unexpected step outcome: {other:?}"),
            }
        }
    }
    assert_eq!(completed, RUNS);
    assert!(
        platform.runs.len() <= 1024,
        "{} runs retained",
        platform.runs.len()
    );
    assert!(
        platform.sessions.len() <= 1024,
        "{} sessions retained",
        platform.sessions.len()
    );
    assert!(
        platform.traces.len() <= 4096,
        "{} trace events retained",
        platform.traces.len()
    );
    assert!(
        platform.costs.len() <= 4096,
        "{} cost records retained",
        platform.costs.len()
    );
    // Five charged turns per run: 1800 + 2000 + 2200 + 2400 + 2600 = 11000.
    let expected = Usd(RUNS as u64 * 11_000);
    assert_eq!(platform.total_cost(), expected);
    assert_eq!(platform.workspace_cost(WorkspaceId(1)), expected);
    assert_eq!(platform.agent_cost(AgentId(1)), expected);
}
