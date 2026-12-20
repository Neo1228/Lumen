use super::*;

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
